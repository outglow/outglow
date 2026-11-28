// The page's BLE central in WebAssembly on the LILYGO T-Zigbee image (built
// with BLE, as every bulb image is): the board advertises, the AwoX app's
// central connects and logs in to its mesh, the app's On lights PWM0 after
// its Off put it out, the status 0x80 that follows is in the log (the frame
// log's BLE channel: the notification as a PDU and the app's status in
// words), and while the connection holds the cpi stays 3: the policy offers
// no other however slow the device, and a world at cpi 24 cannot connect.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { test } from "node:test";

import { B, BLE, BLE_OP, BLE_STATE, E, KIND, O, type Exports } from "../src/emulator/protocol.ts";
import { EntryBuilder, type Entry } from "../src/emulator/log/entries.ts";
import { advertsOf, bleOf, gattOf } from "../src/emulator/ble/model.ts";
import { CpiPolicy } from "../src/emulator/bench/policy.ts";
import { ble, bleAdverts, bleGatt, check, instantiate, observe, put, takeRecords } from "../src/emulator/webemu.ts";

const root = resolve(import.meta.dirname, "../..");
const wasmPath = process.env.WEBEMU_WASM ?? resolve(root, "emulator/rs/web/pkg/webemu.wasm");
const imageDir = process.env.WEBEMU_IMAGE_DIR ?? resolve(root, "target/tc32-lilygo_t_zigbee-1.00");
const missing = [wasmPath, resolve(imageDir, "bulb-tc32.bin"), resolve(imageDir, "bulb-tc32.elf")].filter((p) => !existsSync(p));
const skip = missing.length ? `missing ${missing.join(", ")} (cargo xtask web, cargo xtask build --board LILYGO_T_ZigBee-1.00)` : false;

async function start(cpi = 3): Promise<Exports> {
  const x = await instantiate(readFileSync(wasmPath));
  put(x, x.image_buf, readFileSync(resolve(imageDir, "bulb-tc32.bin")));
  put(x, x.elf_buf, readFileSync(resolve(imageDir, "bulb-tc32.elf")));
  check(x, x.sim_new(cpi, 11, 1, 0, -1, 0, 0), "sim_new");
  return x;
}

function runUntil(x: Exports, max: number, what: string, cond: () => boolean, entries?: Entry[], b = new EntryBuilder()): void {
  const end = x.sim_now() + max;
  while (!cond() && x.sim_now() < end) {
    check(x, x.sim_run(50), "sim_run");
    const recs = takeRecords(x);
    entries?.push(...b.add(recs));
  }
  assert.ok(cond(), `${what} by ${(x.sim_now() / 1000).toFixed(1)} s: ${JSON.stringify(bleOf(ble(x)), (_, v) => (typeof v === "bigint" ? v.toString(16) : v))}`);
}

const state = (x: Exports): number => ble(x)[B.state]!;
const duty0 = (x: Exports): number => observe(x)[O.duty]!;

test("the board advertises, the app connects and logs in, its On lights PWM0 and the status 0x80 is in the log", { skip }, async () => {
  const x = await start();
  const entries: Entry[] = [];
  const builder = new EntryBuilder();
  runUntil(x, 3000, "the board advertises", () => advertsOf(bleAdverts(x)).length > 0, entries, builder);
  const [adv] = advertsOf(bleAdverts(x));
  assert.equal(adv!.node, 0);
  assert.ok(adv!.name.length > 0 && adv!.product > 0, JSON.stringify({ ...adv, addr: adv!.addr.toString(16) }));
  check(x, x.sim_ble_connect(0), "sim_ble_connect");
  runUntil(x, 20_000, "logged in", () => state(x) === BLE_STATE.ready, entries, builder);
  const b = bleOf(ble(x));
  assert.equal(b.addr, adv!.addr, "the address it advertised");
  assert.ok(b.loggedIn);
  const roles = gattOf(bleGatt(x)).map((c) => c.role);
  for (const r of [0x11, 0x12, 0x14]) assert.ok(roles.includes(r), `characteristic 0x${r.toString(16)}`);

  check(x, x.sim_ble_command(BLE_OP.off, 0, 0), "Off");
  runUntil(x, 2000, "the app's Off puts PWM0 out", () => duty0(x) === 0, entries, builder);
  const n0 = entries.length;
  check(x, x.sim_ble_command(BLE_OP.on, 0, 0), "On");
  runUntil(x, 2000, "the app's On lights PWM0", () => duty0(x) > 0.5, entries, builder);
  runUntil(x, 1000, "a status after On", () => bleOf(ble(x)).status?.flags === 1, entries, builder);
  const after = entries.slice(n0).filter((e) => e.layer === "BLE");
  assert.ok(after.some((e) => e.text.startsWith("app: On, ZCL tunnel 0x0006 01")), after.map((e) => e.text).join("\n"));
  const ntf = after.find((e) => /^ev \d+ ATT Handle Value Ntf 1b[0-9a-f]{4}80/.test(e.text));
  assert.ok(ntf, `the notification 0x80 as a PDU:\n${after.map((e) => e.text).join("\n")}`);
  assert.equal(ntf.from, "dut");
  assert.equal(ntf.to, "phone");
  assert.ok(after.some((e) => e.text.startsWith("status 0x80 on ") && e.text.includes(": on, level")), "the status in words");
  assert.ok(entries.every((e) => e.layer !== "BLE" || !e.text.includes("empty")), "no empty PDU in the log");
  assert.ok(entries.some((e) => e.kind === KIND.bleApp && e.text.startsWith("login: ")));
});

test("while a connection holds the cpi stays 3: nothing else is offered, and at cpi 24 there is no connection", { skip }, async () => {
  const x = await start();
  runUntil(x, 3000, "the board advertises", () => advertsOf(bleAdverts(x)).length > 0);
  check(x, x.sim_ble_connect(0), "sim_ble_connect");
  runUntil(x, 20_000, "logged in", () => state(x) === BLE_STATE.ready);
  const policy = new CpiPolicy();
  const s0 = x.sim_now();
  let wall = 0;
  while (x.sim_now() < s0 + 5_000) {
    check(x, x.sim_run(16), "sim_run");
    wall += 16;
    const b = bleOf(ble(x));
    assert.equal(b.cpi, 3);
    assert.equal(policy.observe({ now: wall, capacity: 0.5, cpi: b.cpi, running: true, ble: b.state === BLE_STATE.ready }), null, "no other cpi is offered");
  }
  assert.equal(state(x), BLE_STATE.ready, "the connection holds");
  assert.ok(bleOf(ble(x)).events > 150);
  assert.equal(x.sim_ble_connect(0), E.ble, "one connection at a time");
  assert.ok(policy.observe({ now: wall + 6_000, capacity: 0.5, cpi: 3, running: true, ble: false }) === null, "a stretch starts anew without BLE");
  assert.equal(policy.observe({ now: wall + 12_000, capacity: 0.5, cpi: 3, running: true, ble: false }), 12, "and only then is cpi 12 offered");

  const fast = await start(24);
  check(fast, fast.sim_run(1000), "sim_run");
  assert.equal(fast.sim_ble_connect(0), E.cpi);
  assert.equal(bleOf(ble(fast)).cpiMax, BLE.cpiMax);
  assert.equal(state(fast), BLE_STATE.none);
});
