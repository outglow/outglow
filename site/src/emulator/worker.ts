import { type FromWorker, type ToWorker } from "./protocol.ts";
import { Runner } from "./runner.ts";
import { check, instantiate, put } from "./webemu.ts";

interface Scope {
  postMessage(m: FromWorker, transfer?: Transferable[]): void;
  onmessage: ((e: MessageEvent<ToWorker>) => void) | null;
}

const scope = self as unknown as Scope;
const yieldPort = new MessageChannel();
let runner: Runner | null = null;
let hidden = false;
// The speed asked for while the module still loads (the page sends it right
// after the load), given to the runner once there is one.
let speed = 1;

function tick(): void {
  const r = runner;
  if (!r) return;
  const s = r.step();
  if (s === "stopped") return;
  if (s === "behind") yieldPort.port1.postMessage(null);
  else setTimeout(tick, r.running ? 4 : 50);
}

yieldPort.port2.onmessage = tick;

async function load(m: Extract<ToWorker, { type: "load" }>): Promise<void> {
  runner = null;
  const bytes = await (await fetch(m.wasmUrl)).arrayBuffer();
  const x = await instantiate(bytes);
  put(x, x.image_buf, new Uint8Array(m.image));
  if (m.elf) put(x, x.elf_buf, new Uint8Array(m.elf));
  check(x, x.sim_new(m.cpi, 11, m.coordinator ? 1 : 0, 0, m.shift, m.idle?.[0] ?? 0, m.idle?.[1] ?? 0), "sim_new");
  check(x, x.sim_counter_at(m.counterAt), "sim_counter_at");
  if (m.fwlog !== null) check(x, x.sim_fwlog(m.fwlog), "sim_fwlog");
  runner = new Runner(x, (msg, transfer) => scope.postMessage(msg, transfer));
  runner.hidden = hidden;
  runner.speed = speed;
  tick();
}

scope.onmessage = (e) => {
  const m = e.data;
  if (m.type === "load") {
    load(m).catch((err: unknown) => scope.postMessage({ type: "error", text: err instanceof Error ? err.message : String(err) }));
    return;
  }
  if (m.type === "hidden") hidden = m.hidden;
  if (m.type === "speed") speed = m.value;
  runner?.handle(m);
};
