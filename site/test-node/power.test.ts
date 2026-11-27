// The supply and reset of the LILYGO image in WebAssembly, as the page drives
// them: a power cut keeps the network (the image announces itself again from
// NV, with the same address), the stock power-on sequence resets it to
// factory settings (it associates anew), the fifth power-on of the sequence
// does not and the sixth does, RESETB counts no power-on, and a pin held from
// the pins panel reads in the chip's port.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { test } from "node:test";

import { RESET_SECTORS } from "../src/emulator/boards.gen.ts";
import { CAUSE, E, FACTORY, KIND, O, type Exports } from "../src/emulator/protocol.ts";
import { EntryBuilder, lineOf } from "../src/emulator/log/entries.ts";
import { check, instantiate, observe, put, takeRecords } from "../src/emulator/webemu.ts";

const root = resolve(import.meta.dirname, "../..");
const wasmPath = process.env.WEBEMU_WASM ?? resolve(root, "emulator/rs/web/pkg/webemu.wasm");
const imageDir = process.env.WEBEMU_IMAGE_DIR ?? resolve(root, "target/tc32-lilygo_t_zigbee-1.00");
const missing = [wasmPath, resolve(imageDir, "bulb-tc32.bin"), resolve(imageDir, "bulb-tc32.elf")].filter((p) => !existsSync(p));
const skip = missing.length ? `missing ${missing.join(", ")} (cargo xtask web, cargo xtask build --board LILYGO_T_ZigBee-1.00)` : false;

interface Run {
  x: Exports;
  text: string[];
  log: EntryBuilder;
}

// Joined, and on long enough for the counter to be closed.
async function settled(): Promise<Run> {
  const x = await instantiate(readFileSync(wasmPath));
  put(x, x.image_buf, readFileSync(resolve(imageDir, "bulb-tc32.bin")));
  put(x, x.elf_buf, readFileSync(resolve(imageDir, "bulb-tc32.elf")));
  check(x, x.sim_new(3, 11, 1, 0, -1, 0, 0), "sim_new");
  check(x, x.sim_counter_at(RESET_SECTORS.BARE_512K), "sim_counter_at");
  const r = { x, text: [], log: new EntryBuilder() };
  run(r, 10_000);
  assert.equal(observe(x)[O.joined], 1);
  assert.equal(observe(x)[O.counter], 0);
  return r;
}

function run(r: Run, ms: number): void {
  const end = r.x.sim_now() + ms;
  while (r.x.sim_now() < end) {
    check(r.x, r.x.sim_run(Math.min(50, end - r.x.sim_now())), "sim_run");
    r.text.push(...r.log.add(takeRecords(r.x)).map(lineOf));
  }
}

const count = (r: Run, re: RegExp, from = 0): number => r.text.slice(from).filter((l) => re.test(l)).length;
const ASSOCIATION = /coord: association-request/;

test("a power cut of 2 s: one restart from power-on, and the image is back in its network from NV with the same address", { skip }, async () => {
  const r = await settled();
  const short = observe(r.x)[O.short]!;
  const from = r.text.length;
  check(r.x, r.x.sim_power(0), "sim_power");
  assert.equal(observe(r.x)[O.power], 0);
  run(r, 2000);
  check(r.x, r.x.sim_power(1), "sim_power");
  run(r, 3000);
  const o = observe(r.x);
  assert.deepEqual([o[O.resets], o[O.cause], o[O.counter], o[O.joined], o[O.short]], [1, CAUSE.powerOn, 1, 1, short]);
  assert.equal(count(r, ASSOCIATION, from), 0, "no new association");
  const annce = /ZDO\s+Device_annce/;
  assert.ok(count(r, annce, from) > 0, "Device_annce in the frames, from the same address");
  assert.ok(count(r, /restart #1: power-on, power-on counter 1/, from) === 1);
});

test("the factory reset's sequence leaves the network and joins again; the coordinator gives the same address to the same device", { skip }, async () => {
  const r = await settled();
  const short = observe(r.x)[O.short]!;
  const from = r.text.length;
  check(r.x, r.x.sim_factory_reset(), "sim_factory_reset");
  assert.equal(observe(r.x)[O.planMs], FACTORY.planMs);
  const seen: number[] = [];
  while (observe(r.x)[O.planMs]! > 0) {
    run(r, 50);
    const k = observe(r.x)[O.planStep]!;
    if (seen.at(-1) !== k) seen.push(k);
  }
  assert.deepEqual(seen, [0, 1, 2, 3, 4, 5, 0]);
  run(r, 15_000);
  assert.equal(count(r, ASSOCIATION, from), 1, "associates anew");
  assert.equal(count(r, new RegExp(`left the network: 0x${short.toString(16).padStart(4, "0")}`), from), 1);
  assert.equal(count(r, /factory reset: power-on 6 of 6, the one that resets/, from), 1);
  const o = observe(r.x);
  assert.deepEqual([o[O.joined], o[O.short], o[O.resets]], [1, short, 6]);
});

test("the fifth power-on of the sequence does not reset, the sixth does (bulb-sim's the_stock_sequence_resets_on_the_sixth_power_on)", { skip }, async () => {
  const r = await settled();
  const from = r.text.length;
  for (const [i, long] of FACTORY.sequence.entries()) {
    check(r.x, r.x.sim_power(0), "off");
    run(r, FACTORY.cutMs);
    check(r.x, r.x.sim_power(1), "on");
    run(r, long ? FACTORY.longOnMs : FACTORY.shortOnMs);
    assert.equal(count(r, ASSOCIATION, from), 0, `power-on ${i + 1}`);
  }
  assert.equal(observe(r.x)[O.counter], 7);
  run(r, 3000);
  assert.equal(observe(r.x)[O.joined], 1, "still in its network after the fifth");
  check(r.x, r.x.sim_power(0), "off");
  run(r, FACTORY.cutMs);
  check(r.x, r.x.sim_power(1), "on");
  run(r, 10_000);
  assert.equal(count(r, ASSOCIATION, from), 1);
});

test("RESETB restarts the chip without counting a power-on, and does nothing without power", { skip }, async () => {
  const r = await settled();
  check(r.x, r.x.sim_reset(), "sim_reset");
  run(r, 3000);
  const o = observe(r.x);
  assert.deepEqual([o[O.resets], o[O.cause], o[O.counter], o[O.joined]], [1, CAUSE.resetb, 0, 1]);
  assert.equal(count(r, /restart #1: RESETB, power-on counter 0/), 1);
  check(r.x, r.x.sim_power(0), "sim_power");
  assert.equal(r.x.sim_reset(), E.off);
  r.x.out_clear();
});

test("a pin held low from the pins panel reads low in its port, also after a power cycle", { skip }, async () => {
  const r = await settled();
  const pd7 = 3 * 8 + 7;
  const bit = (): number => ((observe(r.x)[O.pads + 3]! >> 7) & 1);
  check(r.x, r.x.sim_pin_hold(pd7, 0), "hold");
  run(r, 20);
  assert.equal(bit(), 0);
  check(r.x, r.x.sim_power(0), "off");
  run(r, 500);
  check(r.x, r.x.sim_power(1), "on");
  run(r, 500);
  assert.equal(bit(), 0);
  check(r.x, r.x.sim_pin_hold(pd7, 1), "hold");
  run(r, 20);
  assert.equal(bit(), 1);
  assert.ok(takeRecords(r.x).records.every((x) => x.kind !== KIND.stopped));
});
