import { E, type Exports, type FromWorker, type ToWorker } from "./protocol.ts";
import { lines } from "./records.ts";
import { check, errorName, instantiate, observe, outText, put, takeRecords } from "./webemu.ts";

interface Scope {
  postMessage(m: FromWorker, transfer?: Transferable[]): void;
  onmessage: ((e: MessageEvent<ToWorker>) => void) | null;
}

const scope = self as unknown as Scope;
const yieldPort = new MessageChannel();

let x: Exports | null = null;
let speed = 1;
let paused = false;
let running = false;
let simBase = 0;
let wallBase = 0;
let lastPost = 0;
let rateSim = 0;
let busy = 0;
let windowStart = 0;
let rate = 0;
let capacity = 0;
let log = "";
let dropped = 0;

function drain(): void {
  if (!x) return;
  const b = takeRecords(x);
  if (b.dropped > dropped) {
    log += `(${b.dropped - dropped} records lost: the page fell behind)\n`;
    dropped = b.dropped;
  }
  for (const l of lines(b, true)) log += `${l.text}\n`;
}

function rebase(): void {
  if (!x) return;
  simBase = x.sim_now();
  wallBase = performance.now();
}

function post(): void {
  if (!x) return;
  const obs = observe(x);
  drain();
  scope.postMessage({ type: "state", obs, log, rate, capacity, paused }, [obs.buffer]);
  log = "";
}

function tick(): void {
  if (!x || !running) return;
  const start = performance.now();
  let behind = false;
  if (!paused) {
    const sim0 = x.sim_now();
    while (performance.now() - start < 12) {
      const now = x.sim_now();
      const target = speed === 0 ? Infinity : simBase + (performance.now() - wallBase) * speed;
      if (now >= target) break;
      const code = x.sim_run(Math.min(speed === 0 ? 1000 / 60 : 5, target - now));
      if (code !== E.ok) {
        running = false;
        const text = outText(x);
        post();
        scope.postMessage({ type: "error", text: `the emulation stopped (${errorName(code)}): ${text}` });
        return;
      }
    }
    const now = x.sim_now();
    const lag = speed === 0 ? 1 : simBase + (performance.now() - wallBase) * speed - now;
    if (lag > 500) rebase();
    behind = lag > 0;
    rateSim += now - sim0;
  }
  const end = performance.now();
  busy += end - start;
  if (end - windowStart >= 500) {
    rate = rateSim / (end - windowStart);
    capacity = busy > 0 ? rateSim / busy : 0;
    rateSim = 0;
    busy = 0;
    windowStart = end;
  }
  if (end - lastPost >= 1000 / 60) {
    lastPost = end;
    post();
  }
  if (behind) yieldPort.port1.postMessage(null);
  else setTimeout(tick, 4);
}

yieldPort.port2.onmessage = tick;

async function load(m: Extract<ToWorker, { type: "load" }>): Promise<void> {
  running = false;
  x = null;
  const bytes = await (await fetch(m.wasmUrl)).arrayBuffer();
  const ex = await instantiate(bytes);
  put(ex, ex.image_buf, new Uint8Array(m.image));
  if (m.elf) put(ex, ex.elf_buf, new Uint8Array(m.elf));
  check(ex, ex.sim_new(m.cpi, 11, m.coordinator ? 1 : 0, 0, m.shift, m.idle?.[0] ?? 0, m.idle?.[1] ?? 0), "sim_new");
  x = ex;
  dropped = 0;
  running = true;
  paused = false;
  rebase();
  lastPost = 0;
  windowStart = performance.now();
  tick();
}

scope.onmessage = (e) => {
  const m = e.data;
  if (m.type === "load") {
    load(m).catch((err: unknown) => scope.postMessage({ type: "error", text: err instanceof Error ? err.message : String(err) }));
    return;
  }
  if (!x) return;
  if (m.type === "speed") {
    speed = m.value;
    rebase();
  } else if (m.type === "pause") {
    paused = m.paused;
    rebase();
  } else if (m.type === "coordinator") {
    x.sim_coordinator(m.present ? 1 : 0);
  } else if (m.type === "permit") {
    x.sim_permit(m.seconds);
  } else if (m.type === "zcl") {
    put(x, x.arg_buf, new Uint8Array(m.payload));
    const code = x.sim_zcl(m.cluster, m.cmd);
    if (code !== E.ok) log += `${outText(x)}\n`;
  }
};
