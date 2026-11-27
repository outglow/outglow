// The estimated current of images in WebAssembly, as the page computes it from
// sim_activity: the LILYGO image after its join listens all the time, so its
// mean lies between the receiver's 5.3 mA and that with the CPU's 7 mA on top,
// TX at its +10.46 dBm left out and named; the sleeper of sleepy_node, which
// suspends 10 s by its 32 k timer between windows of 10 ms, draws less than a
// tenth of it, with every state it spends time in known.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { test } from "node:test";

import { A, O, type Exports } from "../src/emulator/protocol.ts";
import { batteryHours, currentOf, delta, estimate, highOf, lowOf, meanMa } from "../src/emulator/power/estimate.ts";
import { activity, check, instantiate, observe, put } from "../src/emulator/webemu.ts";

const root = resolve(import.meta.dirname, "../..");
const wasmPath = process.env.WEBEMU_WASM ?? resolve(root, "emulator/rs/web/pkg/webemu.wasm");
const imageDir = process.env.WEBEMU_IMAGE_DIR ?? resolve(root, "target/tc32-lilygo_t_zigbee-1.00");
const sleeperPath = resolve(import.meta.dirname, "fixtures/sleeper.bin");
const missing = [wasmPath, resolve(imageDir, "bulb-tc32.bin"), resolve(imageDir, "bulb-tc32.elf")].filter((p) => !existsSync(p));
const skip = missing.length ? `missing ${missing.join(", ")} (cargo xtask web, cargo xtask build --board LILYGO_T_ZigBee-1.00)` : false;

function run(x: Exports, ms: number): void {
  const end = x.sim_now() + ms;
  while (x.sim_now() < end) check(x, x.sim_run(Math.min(50, end - x.sim_now())), "sim_run");
}

async function lilygo(): Promise<Exports> {
  const x = await instantiate(readFileSync(wasmPath));
  put(x, x.image_buf, readFileSync(resolve(imageDir, "bulb-tc32.bin")));
  put(x, x.elf_buf, readFileSync(resolve(imageDir, "bulb-tc32.elf")));
  check(x, x.sim_new(3, 11, 1, 0, -1, 0, 0), "sim_new");
  return x;
}

async function sleeper(): Promise<Exports> {
  const x = await instantiate(readFileSync(wasmPath));
  put(x, x.image_buf, readFileSync(sleeperPath));
  check(x, x.sim_new(3, 11, 1, 0, 0, 0, 0), "sim_new");
  return x;
}

async function bulbMean(): Promise<{ mean: [number, number]; rx: number; span: number; missing: string[] }> {
  const x = await lilygo();
  while (observe(x)[O.joined] !== 1 && x.sim_now() < 10_000) run(x, 100);
  assert.equal(observe(x)[O.joined], 1, "joined");
  const a0 = activity(x);
  run(x, 60_000);
  const d = delta(activity(x), a0);
  const e = estimate(d);
  return { mean: meanMa(e)!, rx: d[A.rxOnMs]!, span: d[A.t]!, missing: e.missing.map((m) => m.id) };
}

test("the LILYGO image joined, 60 s: the receiver on 99 % of the time, the mean between RX and RX with the CPU on top, TX left out", { skip }, async () => {
  const b = await bulbMean();
  assert.ok(b.rx / b.span >= 0.99, `receiver on ${b.rx} ms of ${b.span}`);
  const rx = lowOf(currentOf("rx")!)!;
  const cpu = highOf(currentOf("mcu")!)!;
  const [lo, hi] = b.mean;
  assert.ok(lo >= 0.99 * rx && lo <= rx, `low ${lo} mA against RX ${rx} mA`);
  assert.ok(hi >= 0.99 * (rx + cpu) && hi <= rx + cpu, `high ${hi} mA against RX and CPU ${rx + cpu} mA`);
  assert.deepEqual(b.missing, ["tx"], "TX at +10.46 dBm has no current in any source");
});

test("the sleeper of sleepy_node draws less than a tenth of the bulb, and its battery time is known", { skip }, async () => {
  const x = await sleeper();
  run(x, 60_000);
  const e = estimate(delta(activity(x), null));
  assert.deepEqual(e.missing, []);
  const [lo, hi] = meanMa(e)!;
  const b = await bulbMean();
  assert.ok(hi * 10 <= b.mean[0], `sleeper ${lo}..${hi} mA, bulb ${b.mean[0]}..${b.mean[1]} mA`);
  assert.ok(lo >= 0.03 && hi <= 0.2, `sleeper ${lo}..${hi} mA: suspend 30 to 70 uA and the windows`);
  const h = batteryHours(e, 1000)!;
  assert.ok(h[0] > h[1] && h[1] > 1000 / 0.2, `${h}`);
});
