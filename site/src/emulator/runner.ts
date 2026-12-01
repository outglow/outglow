// The worker's loop, apart from the worker so that a test can drive it with a
// fake module and a fake clock: it runs the emulation in slices of at most
// 12 ms, keeps emulated time in step with the wall clock times the speed,
// measures the speed reached and the capacity, and posts the state at most
// 60 times a second. Paused or hidden, the emulation stands still and resumes
// from where it is, without catching up.
import { replyOf, type Reply } from "./controls/zcl.ts";
import { ADDR, E, KIND, O, type Exports, type FromWorker, type LogLine, type ToWorker } from "./protocol.ts";
import { batchHead, parseBatch } from "./records.ts";
import { activity, ble, bleAdverts, bleGatt, errorName, links, nodes, observe, outText, pcapBytes, pins, put, takeRecordBytes } from "./webemu.ts";
import { addNode } from "./net/add.ts";

export interface Clock {
  now(): number;
}

export type Post = (m: FromWorker, transfer?: Transferable[]) => void;

export const SLICE_MS = 12;
export const POST_MS = 1000 / 60;
export const MAX_LAG_MS = 500;
export const MAX_BATCHES = 64;
export const MAX_REPLIES = 400;

export type Step = "behind" | "idle" | "stopped";

export class Runner {
  speed = 1;
  paused = false;
  hidden = false;
  stopped = false;
  rate = 0;
  capacity = 0;
  private simBase = 0;
  private wallBase = 0;
  private lastPost = -Infinity;
  private rateSim = 0;
  private busy = 0;
  private windowStart: number;
  private pending: LogLine[] = [];
  private replies: Reply[] = [];
  private batches: Uint8Array[] = [];
  private dropped = 0;
  /** The chip the page shows: its observation, and the ZCL replies of it alone. */
  selected = 0;

  constructor(
    private readonly x: Exports,
    private readonly post: Post,
    private readonly clock: Clock = performance,
  ) {
    this.windowStart = clock.now();
    this.rebase();
  }

  get running(): boolean {
    return !this.paused && !this.hidden && !this.stopped;
  }

  private rebase(): void {
    this.simBase = this.x.sim_now();
    this.wallBase = this.clock.now();
  }

  private target(): number {
    return this.speed === 0 ? Infinity : this.simBase + (this.clock.now() - this.wallBase) * this.speed;
  }

  private drain(): void {
    const bytes = takeRecordBytes(this.x);
    const b = batchHead(bytes);
    if (b.dropped > this.dropped) {
      this.pending.push({ t: this.x.sim_now(), kind: 0, text: `(${b.dropped - this.dropped} records lost: the page fell behind)` });
      this.dropped = b.dropped;
    }
    if (b.count) this.batches.push(bytes);
    if (this.batches.length > MAX_BATCHES) this.batches.splice(0, this.batches.length - MAX_BATCHES);
    for (const r of parseBatch(bytes).records) if (r.kind === KIND.zcl && r.node === this.selected) this.replies.push(replyOf(r.t, r.body));
    if (this.replies.length > MAX_REPLIES) this.replies.splice(0, this.replies.length - MAX_REPLIES);
  }

  postState(): void {
    const obs = observe(this.x);
    const p = pins(this.x);
    const act = activity(this.x);
    const n = nodes(this.x);
    const l = links(this.x);
    const b = ble(this.x);
    const adverts = bleAdverts(this.x);
    const gatt = bleGatt(this.x);
    this.drain();
    const notes = this.pending;
    const records = this.batches;
    const replies = this.replies;
    this.pending = [];
    this.batches = [];
    this.replies = [];
    this.post(
      { type: "state", obs, pins: p, act, nodes: n, links: l, ble: b, adverts, gatt, records, notes, replies, rate: this.rate, capacity: this.capacity, paused: this.paused, hidden: this.hidden },
      [obs.buffer, p.buffer, act.buffer, n.buffer, l.buffer, b.buffer, adverts.buffer, gatt.buffer, ...records.map((r) => r.buffer)],
    );
  }

  step(): Step {
    if (this.stopped) return "stopped";
    const start = this.clock.now();
    let behind = false;
    if (this.running) {
      const sim0 = this.x.sim_now();
      while (this.clock.now() - start < SLICE_MS) {
        const now = this.x.sim_now();
        const target = this.target();
        if (now >= target) break;
        const code = this.x.sim_run(Math.min(this.speed === 0 ? POST_MS : 5, target - now));
        if (code !== E.ok) {
          this.stopped = true;
          const text = outText(this.x);
          this.postState();
          this.post({ type: "error", text: `the emulation stopped (${errorName(code)}): ${text}` });
          return "stopped";
        }
      }
      const now = this.x.sim_now();
      const lag = this.speed === 0 ? 1 : this.target() - now;
      if (lag > MAX_LAG_MS) this.rebase();
      behind = lag > 0;
      this.rateSim += now - sim0;
    }
    const end = this.clock.now();
    this.busy += end - start;
    if (end - this.windowStart >= 500) {
      this.rate = this.rateSim / (end - this.windowStart);
      this.capacity = this.busy > 0 ? this.rateSim / this.busy : 0;
      this.rateSim = 0;
      this.busy = 0;
      this.windowStart = end;
    }
    if (end - this.lastPost >= POST_MS) {
      this.lastPost = end;
      this.postState();
    }
    return behind ? "behind" : "idle";
  }

  private checked(code: number): void {
    if (code !== E.ok) this.pending.push({ t: this.x.sim_now(), kind: 0, text: outText(this.x) });
  }

  handle(m: Exclude<ToWorker, { type: "load" }>): void {
    switch (m.type) {
      case "add": {
        const r = addNode(this.x, m.node);
        if (typeof r === "string") this.pending.push({ t: this.x.sim_now(), kind: 0, text: r });
        else this.post({ type: "added", node: r, name: m.node.name });
        this.x.sim_select(this.selected);
        this.postState();
        break;
      }
      case "remove":
        this.checked(this.x.sim_remove(m.node));
        this.postState();
        break;
      case "place":
        this.checked(this.x.sim_place(m.node, m.x, m.y));
        break;
      case "walls":
        this.checked(this.x.sim_walls(m.db));
        break;
      case "select":
        {
          const code = this.x.sim_select(m.node);
          if (code === E.ok) this.selected = m.node;
          else this.checked(code);
        }
        this.replies = [];
        this.postState();
        break;
      case "speed":
        this.speed = m.value;
        this.rebase();
        break;
      case "pause":
        this.paused = m.paused;
        this.rebase();
        this.postState();
        break;
      case "hidden":
        this.hidden = m.hidden;
        this.rebase();
        break;
      case "coordinator":
        this.x.sim_coordinator(m.present ? 1 : 0);
        break;
      case "permit":
        this.x.sim_permit(m.seconds);
        break;
      case "hold":
        this.checked(this.x.sim_pin_hold(m.pin, m.level));
        break;
      case "power":
        this.checked(this.x.sim_power(m.on ? 1 : 0));
        this.postState();
        break;
      case "reset":
        this.checked(this.x.sim_reset());
        this.postState();
        break;
      case "factoryReset":
        this.checked(this.x.sim_factory_reset());
        this.postState();
        break;
      case "eraseNv":
        this.checked(this.x.sim_erase_nv());
        this.postState();
        break;
      case "pcap": {
        const bytes = pcapBytes(this.x);
        this.post({ type: "pcap", bytes, frames: observe(this.x)[O.pcapFrames] ?? 0 }, [bytes.buffer]);
        break;
      }
      case "zcl": {
        put(this.x, this.x.arg_buf, new Uint8Array(m.payload));
        const group = m.group ?? null;
        const code = this.x.sim_zcl_ex(m.ep ?? 1, group === null ? ADDR.device : ADDR.group, group ?? 0, m.cluster, m.cmd, m.mfg ?? -1, m.general ? 1 : 0);
        if (code !== E.ok) this.pending.push({ t: this.x.sim_now(), kind: 0, text: outText(this.x) });
        else this.x.out_clear();
        break;
      }
      case "bleConnect":
        this.checked(this.x.sim_ble_connect(m.node));
        this.postState();
        break;
      case "bleDisconnect":
        this.checked(this.x.sim_ble_disconnect());
        break;
      case "bleCommand":
        this.checked(this.x.sim_ble_command(m.op, m.a ?? 0, m.b ?? 0));
        break;
      case "bleRead":
        this.checked(this.x.sim_ble_read(m.handle));
        break;
      case "bleWrite":
        put(this.x, this.x.arg_buf, new Uint8Array(m.data));
        this.checked(this.x.sim_ble_write(m.handle));
        break;
      case "zdo": {
        put(this.x, this.x.arg_buf, new Uint8Array(m.payload));
        const code = this.x.sim_zdo(m.cluster);
        if (code !== E.ok) this.pending.push({ t: this.x.sim_now(), kind: 0, text: outText(this.x) });
        else this.x.out_clear();
        break;
      }
    }
  }
}
