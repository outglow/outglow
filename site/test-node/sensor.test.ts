// The sleepy sensor of PWR-14 (cargo xtask build --profile sensor) in
// WebAssembly as the page runs it: it joins the coordinator, polls it every
// 5 s once its 3 minutes of fast polls are over, reports every 30 s, has its
// receiver on less than 1 % of the time and sleeps more than 99 % of it,
// mostly in deep sleep keeping 32 kB; each wake comes as a record with its
// source; PD7 held low wakes it by the pin and its report follows within
// 20 ms; a read sent while it sleeps waits at the coordinator for its poll,
// of its temperature as of its battery (Power Configuration);
// and the page's current estimate drops to microamperes with deep sleep with
// the 32 k timer named as missing.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { test } from "node:test";

import { A, ADDR, KIND, O, SLEEP, WAKE_BIT, type Exports } from "../src/emulator/protocol.ts";
import { describeReply, replyOf } from "../src/emulator/controls/zcl.ts";
import { delta, estimate, meanMa } from "../src/emulator/power/estimate.ts";
import { frameOf, layersOf, type Rec } from "../src/emulator/records.ts";
import { sleepShare, wakeOf } from "../src/emulator/sleep/model.ts";
import { activity, check, instantiate, observe, put, takeRecords } from "../src/emulator/webemu.ts";

const root = resolve(import.meta.dirname, "../..");
const wasmPath = process.env.WEBEMU_WASM ?? resolve(root, "emulator/rs/web/pkg/webemu.wasm");
const dir = process.env.WEBEMU_SENSOR_DIR ?? resolve(root, "target/tc32-lilygo_t_zigbee-1.00-sensor");
const missing = [wasmPath, resolve(dir, "bulb-tc32.bin"), resolve(dir, "bulb-tc32.elf")].filter((p) => !existsSync(p));
const skip = missing.length ? `missing ${missing.join(", ")} (cargo xtask web, cargo xtask build --profile sensor)` : false;

const PD7 = 3 * 8 + 7;
const FAST_MS = 180_000;
const POLL_MS = 5000;

async function sensor(): Promise<{ x: Exports; recs: Rec[] }> {
  const x = await instantiate(readFileSync(wasmPath));
  put(x, x.image_buf, readFileSync(resolve(dir, "bulb-tc32.bin")));
  put(x, x.elf_buf, readFileSync(resolve(dir, "bulb-tc32.elf")));
  check(x, x.sim_new(3, 11, 1, 0, -1, 0, 0), "sim_new");
  return { x, recs: [] };
}

function run(s: { x: Exports; recs: Rec[] }, ms: number): void {
  const end = s.x.sim_now() + ms;
  while (s.x.sim_now() < end) {
    check(s.x, s.x.sim_run(Math.min(1000, end - s.x.sim_now())), "sim_run");
    s.recs.push(...takeRecords(s.x).records);
  }
}

const reports = (recs: Rec[]) => recs.filter((r) => r.kind === KIND.zcl).map((r) => replyOf(r.t, r.body)).filter((r) => r.cluster === 0x0402 && r.cmd === 0x0a);

function polls(recs: Rec[]): number[] {
  const out: number[] = [];
  let dut = -1;
  for (const r of recs) {
    if (r.kind === KIND.frame) dut = frameOf(r).who === 0 ? r.seq : -1;
    else if (r.kind === KIND.layers && dut >= 0) {
      const l = layersOf(r);
      if (l.frame === dut && l.macType === 3 && l.payload[0] === 0x04) out.push(r.t);
    }
  }
  return out;
}

test("the sensor joins, polls every 5 s, reports every 30 s, listens under 1 % and sleeps over 99 % of the time", { skip }, async () => {
  const s = await sensor();
  while (observe(s.x)[O.joined] !== 1 && s.x.sim_now() < 20_000) run(s, 100);
  assert.equal(observe(s.x)[O.joined], 1, "joined");
  run(s, FAST_MS + 10_000);
  s.recs = [];
  const a0 = activity(s.x);
  run(s, 120_000);
  const a = activity(s.x);
  const d = delta(a, a0);
  const share = sleepShare(d)!;
  assert.ok(share > 0.99, `asleep ${share}`);
  assert.ok(d[A.slept + 2 * SLEEP.deep32k + 1]! / d[A.t]! > 0.98, "mostly deep sleep keeping 32 kB with the 32 k timer");
  assert.ok(d[A.rxOnMs]! / d[A.t]! < 0.01, `receiver on ${d[A.rxOnMs]} ms of ${d[A.t]}`);
  const p = polls(s.recs);
  const gaps = p.slice(1).map((t, i) => t - p[i]!);
  assert.ok(p.length >= 22 && gaps.every((g) => Math.abs(g - POLL_MS) <= POLL_MS * 0.01), `polls ${p.length}, gaps ${gaps.map((g) => g.toFixed(1)).join(" ")}`);
  const rep = reports(s.recs);
  const rgaps = rep.slice(1).map((r, i) => r.t - rep[i]!.t);
  assert.ok(rep.length === 4 && rgaps.every((g) => Math.abs(g - 30_000) < 10), `reports at ${rep.map((r) => r.t.toFixed(0)).join(" ")}`);
  const wakes = s.recs.filter((r) => r.kind === KIND.wake).map(wakeOf);
  assert.ok(wakes.length >= p.length + 2 * rep.length - 2 && wakes.every((w) => w.source === WAKE_BIT.timer), `${wakes.length} wakes`);
  const o = observe(s.x);
  assert.equal(o[O.sleep], SLEEP.deep32k);
  assert.ok(o[O.wakes]! >= wakes.length);
  const e = estimate(d);
  const [lo, hi] = meanMa(e)!;
  assert.ok(lo > 0 && hi < 0.05, `mean ${lo}..${hi} mA`);
  assert.ok(e.missing.some((m) => m.id === "deep_32k_k32_timer"), e.missing.map((m) => m.id).join());
});

test("PD7 held low wakes the sensor by its pin and its raised report goes out within 20 ms; a read waits for the next poll", { skip }, async () => {
  const s = await sensor();
  while (observe(s.x)[O.joined] !== 1 && s.x.sim_now() < 20_000) run(s, 100);
  run(s, FAST_MS + 10_000);
  const before = reports(s.recs).at(-1)!;
  s.recs = [];
  check(s.x, s.x.sim_pin_hold(PD7, 0), "hold");
  const at = s.x.sim_now();
  run(s, 50);
  check(s.x, s.x.sim_pin_hold(PD7, -1), "let go");
  run(s, 100);
  const pin = s.recs.filter((r) => r.kind === KIND.wake).map(wakeOf).find((w) => w.source & WAKE_BIT.pin);
  assert.ok(pin && pin.t - at < 1, `pin wake ${pin?.t} after ${at}`);
  const rep = reports(s.recs);
  const v = (r: { payload: Uint8Array }) => new DataView(r.payload.buffer, r.payload.byteOffset).getInt16(3, true);
  assert.ok(rep.length === 1 && rep[0]!.t - at < 20 && v(rep[0]!) === v(before) + 100, `report ${rep.map((r) => `${r.t} ${v(r)}`)}, before ${v(before)}`);
  s.recs = [];
  put(s.x, s.x.arg_buf, new Uint8Array([0x00, 0x00]));
  const asked = s.x.sim_now();
  check(s.x, s.x.sim_zcl_ex(1, ADDR.device, 0, 0x0402, 0x00, -1, 1), "read");
  run(s, POLL_MS + 500);
  const rsp = s.recs.filter((r) => r.kind === KIND.zcl).map((r) => replyOf(r.t, r.body)).filter((r) => r.cluster === 0x0402 && r.cmd === 0x01);
  assert.ok(rsp.length === 1 && rsp[0]!.t - asked <= POLL_MS + 100 && rsp[0]!.payload[2] === 0, `${rsp.length} responses`);
});

test("Read Attributes of Power Configuration gives the battery, BatteryVoltage and BatteryPercentageRemaining, at the next poll, and Basic says battery", { skip }, async () => {
  const s = await sensor();
  while (observe(s.x)[O.joined] !== 1 && s.x.sim_now() < 20_000) run(s, 100);
  run(s, FAST_MS + 10_000);
  s.recs = [];
  const asked = s.x.sim_now();
  put(s.x, s.x.arg_buf, new Uint8Array([0x20, 0x00, 0x21, 0x00]));
  check(s.x, s.x.sim_zcl_ex(1, ADDR.device, 0, 0x0001, 0x00, -1, 1), "read the battery");
  put(s.x, s.x.arg_buf, new Uint8Array([0x07, 0x00]));
  check(s.x, s.x.sim_zcl_ex(1, ADDR.device, 0, 0x0000, 0x00, -1, 1), "read the power source");
  run(s, 2 * POLL_MS);
  const rsp = (cluster: number) => s.recs.filter((r) => r.kind === KIND.zcl).map((r) => replyOf(r.t, r.body)).filter((r) => r.cluster === cluster && r.cmd === 0x01);
  const power = rsp(0x0001);
  assert.ok(power.length === 1 && power[0]!.t - asked <= 2 * POLL_MS, `${power.length} responses of Power Configuration`);
  assert.deepEqual([...power[0]!.payload], [0x20, 0x00, 0x00, 0x20, 33, 0x21, 0x00, 0x00, 0x20, 200], "3.3 V and 100 %, the supply the ADC reads, the board's regulated 3.3 V");
  assert.equal(describeReply(power[0]!), "Power Configuration: BatteryVoltage = 3.3 V, BatteryPercentageRemaining = 100 %");
  const basic = rsp(0x0000);
  assert.ok(basic.length === 1 && [...basic[0]!.payload].join() === [0x07, 0x00, 0x00, 0x30, 0x03].join(), "PowerSource battery");
});
