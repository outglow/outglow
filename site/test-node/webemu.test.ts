import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { test } from "node:test";

import { API_VERSION, E, KIND, O, type Exports } from "../src/emulator/protocol.ts";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { EntryBuilder } from "../src/emulator/log/entries.ts";
import { fcsOk, LINKTYPE_IEEE802_15_4_WITHFCS, readPcap } from "../src/emulator/log/pcap.ts";
import { NWK_KEY, PCAP_FRAMES } from "../src/emulator/protocol.ts";
import { frameOf } from "../src/emulator/records.ts";
import { ApiError, check, instantiate, observe, pcapBytes, pins, put, takeLog, takeRecords } from "../src/emulator/webemu.ts";
import { functionName, readPins, readPwm } from "../src/emulator/pins/model.ts";

const root = resolve(import.meta.dirname, "../..");
const wasmPath = process.env.WEBEMU_WASM ?? resolve(root, "emulator/rs/web/pkg/webemu.wasm");
const imageDir = process.env.WEBEMU_IMAGE_DIR ?? resolve(root, "target/tc32-lilygo_t_zigbee-1.00");
const missing = [wasmPath, resolve(imageDir, "bulb-tc32.bin"), resolve(imageDir, "bulb-tc32.elf")].filter((p) => !existsSync(p));
const skip = missing.length ? `missing ${missing.join(", ")} (cargo xtask web, cargo xtask build --board LILYGO_T_ZigBee-1.00)` : false;

async function start(logFrames = true): Promise<Exports> {
  const x = await instantiate(readFileSync(wasmPath));
  put(x, x.image_buf, readFileSync(resolve(imageDir, "bulb-tc32.bin")));
  put(x, x.elf_buf, readFileSync(resolve(imageDir, "bulb-tc32.elf")));
  check(x, x.sim_new(3, 11, 1, logFrames ? 1 : 0, -1, 0, 0), "sim_new");
  return x;
}

test("the module speaks the API version of protocol.gen.ts", { skip }, async () => {
  const x = await start();
  assert.equal(x.api_version(), API_VERSION);
  assert.equal(observe(x)[O.version], API_VERSION);
});

function versionModule(version: number): Uint8Array<ArrayBuffer> {
  const name = [..."api_version"].map((c) => c.charCodeAt(0));
  return new Uint8Array([
    ...[0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00],
    ...[0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7f],
    ...[0x03, 0x02, 0x01, 0x00],
    ...[0x07, 4 + name.length, 0x01, name.length, ...name, 0x00, 0x00],
    ...[0x0a, 0x06, 0x01, 0x04, 0x00, 0x41, version, 0x0b],
  ]);
}

test("a module of another version is refused with a readable message", async () => {
  const other = API_VERSION + 1;
  await assert.rejects(
    instantiate(versionModule(other)),
    (e: unknown) => e instanceof ApiError && e.message.includes(`API version ${other}, this page expects ${API_VERSION}`),
  );
  await assert.rejects(instantiate(new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00])), /API version none/);
});

test("errors come back as codes with their text", { skip }, async () => {
  const x = await instantiate(readFileSync(wasmPath));
  assert.equal(x.sim_run(10), E.noSim);
  put(x, x.image_buf, new Uint8Array(16));
  assert.equal(x.sim_new(3, 30, 1, 1, -1, 0, 0), E.arg);
  assert.equal(x.sim_new(3, 11, 1, 1, -1, 0x200, 0x100), E.arg);
  const y = await start();
  assert.equal(y.sim_zcl(6, 1), E.notJoined);
  assert.throws(() => check(y, y.sim_zcl(6, 1), "sim_zcl"), /notJoined: not joined yet/);
  assert.equal(y.sim_permit(300), E.arg);
  assert.equal(y.sim_run(-1), E.arg);
});

test("the LILYGO image joins within 5 s of emulation and the records tell it", { skip }, async () => {
  const x = await start();
  const kinds: number[] = [];
  const seqs: number[] = [];
  const text: string[] = [];
  const entries = new EntryBuilder();
  const announce: string[] = [];
  while (x.sim_now() < 5000 && observe(x)[O.joined] !== 1) {
    check(x, x.sim_run(50), "sim_run");
    const b = takeRecords(x);
    for (const r of b.records) {
      kinds.push(r.kind);
      seqs.push(r.seq);
    }
    for (const e of entries.add(b)) {
      text.push(e.text);
      if (e.ch === 11 && e.from === "dut" && e.layer === "ZDO" && e.text.startsWith("Device_annce")) announce.push(e.text);
    }
  }
  const o = observe(x);
  assert.equal(o[O.joined], 1, `joined by ${x.sim_now()} ms`);
  assert.notEqual(o[O.short], -1);
  assert.equal(o[O.recordsDropped], 0);
  const n = (k: number): number => kinds.filter((v) => v === k).length;
  assert.equal(n(KIND.frame), o[O.frames]);
  assert.equal(n(KIND.layers), n(KIND.frame));
  assert.equal(n(KIND.joined), 1);
  assert.ok(seqs.every((s, i) => i === 0 || s === (seqs[i - 1] ?? 0) + 1), "records in order, none missing");
  const short = (o[O.short] ?? 0).toString(16).padStart(4, "0");
  assert.ok(text.some((l) => l.includes(`joined as 0x${short}`)), text.slice(-5).join("\n"));
  assert.ok(announce.length > 0, "the device announce is decoded");
});

test("a small ring keeps the last records in order and counts the lost ones", { skip }, async () => {
  const x = await start();
  check(x, x.sim_ring(2048), "sim_ring");
  check(x, x.sim_run(3000), "sim_run");
  const b = takeRecords(x);
  const o = observe(x);
  assert.ok(b.dropped > 0);
  assert.equal(b.dropped, o[O.recordsDropped]);
  assert.equal(b.dropped + b.count, o[O.records]);
  assert.ok(b.records.every((r, i) => i === 0 || r.seq === (b.records[i - 1]?.seq ?? 0) + 1));
  assert.equal(b.records.at(-1)?.seq, (o[O.records] ?? 0) - 1);
  assert.equal(b.firstSeq, b.records[0]?.seq);
});

test("30 min of emulation with frames logged: the memory does not grow after the first 5 min", { skip, timeout: 30 * 60_000 }, async () => {
  const x = await start(true);
  const t0 = performance.now();
  const sizes: [number, number][] = [];
  let next = 0;
  while (x.sim_now() < 30 * 60_000) {
    check(x, x.sim_run(1000 / 60), "sim_run");
    observe(x);
    takeRecords(x);
    takeLog(x);
    if (x.sim_now() >= next) {
      sizes.push([x.sim_now(), x.memory.buffer.byteLength]);
      next += 60_000;
    }
  }
  const o = observe(x);
  const at = (min: number): number => sizes.find(([t]) => t >= min * 60_000)?.[1] ?? NaN;
  const wall = (performance.now() - t0) / 1000;
  console.log(
    `30 min emulated in ${wall.toFixed(0)} s, frames ${o[O.frames]}, records ${o[O.records]}, memory by minute ${sizes
      .map(([t, b]) => `${(t / 60_000).toFixed(0)}:${(b / 1048576).toFixed(2)}`)
      .join(" ")} MiB`,
  );
  assert.equal(o[O.joined], 1);
  assert.equal(at(30), at(5), "memory.buffer after 5 min and after 30 min");
});

async function joined(): Promise<Exports> {
  const x = await start(false);
  while (x.sim_now() < 5000 && observe(x)[O.joined] !== 1) check(x, x.sim_run(50), "sim_run");
  assert.equal(observe(x)[O.joined], 1);
  return x;
}

test("the pins panel's table: PA0 is PWM0_N, PB1 and PB7 in words, and it costs less than 5 µs a frame", { skip }, async () => {
  const x = await joined();
  const p = readPins(pins(x));
  assert.equal(functionName(p[0]!), "PWM0_N");
  const words = [p[9]!, p[15]!].map(functionName);
  console.log(`PB1: ${words[0]}, PB7: ${words[1]}, PD4: ${functionName(p[28]!)}`);
  for (const w of words) assert.match(w, /^(GPIO input|GPIO output|UART TX|UART RX|SPI DO|PWM\d(_N)?)$/);
  const n = 20000;
  for (let i = 0; i < 1000; i++) pins(x);
  const t0 = performance.now();
  for (let i = 0; i < n; i++) pins(x);
  const us = ((performance.now() - t0) * 1000) / n;
  console.log(`sim_pins and its copy: ${us.toFixed(2)} µs a frame`);
  assert.ok(us < 5, `${us} µs`);
});

test("from level 254 to 64 the duty of PWM0 moves, its period stays and PA0 dims", { skip }, async () => {
  const x = await joined();
  const zcl = (level: number) => {
    put(x, x.arg_buf, new Uint8Array([level, 0, 0]));
    check(x, x.sim_zcl(8, 4), "sim_zcl");
    check(x, x.sim_run(1500), "sim_run");
    return { pwm0: readPwm(pins(x))[0]!, pa0: observe(x)[O.pins] ?? NaN };
  };
  const hi = zcl(254);
  const lo = zcl(64);
  console.log(`PWM0 at 254: duty ${hi.pwm0.duty.toFixed(4)}, ${hi.pwm0.hz.toFixed(0)} Hz, period ${hi.pwm0.max}; at 64: duty ${lo.pwm0.duty.toFixed(4)}; PA0 ${hi.pa0.toFixed(3)} then ${lo.pa0.toFixed(3)}`);
  assert.ok(hi.pwm0.enabled && lo.pwm0.enabled);
  assert.equal(lo.pwm0.max, hi.pwm0.max);
  assert.notEqual(lo.pwm0.duty, hi.pwm0.duty);
  assert.ok(lo.pa0 < hi.pa0 / 4, `PA0 ${hi.pa0} then ${lo.pa0}`);
});

function tshark(): string | null {
  try {
    execFileSync("tshark", ["--version"], { stdio: "ignore" });
    return "tshark";
  } catch {
    return null;
  }
}

async function sixtySeconds(): Promise<{ pcap: Uint8Array; frames: Uint8Array[]; onAt: number }> {
  const x = await start();
  const frames: Uint8Array[] = [];
  let onAt = -1;
  while (x.sim_now() < 60_000) {
    check(x, x.sim_run(100), "sim_run");
    for (const r of takeRecords(x).records) if (r.kind === KIND.frame) frames.push(frameOf(r).psdu);
    if (onAt < 0 && observe(x)[O.joined] === 1 && x.sim_now() > 10_000) {
      check(x, x.sim_zcl(6, 1), "sim_zcl");
      onAt = x.sim_now();
    }
  }
  return { pcap: pcapBytes(x), frames, onAt };
}

test("the pcap of 60 s of the LILYGO image: header, linktype with FCS, one record per frame record, every FCS good", { skip }, async () => {
  const { pcap, frames, onAt } = await sixtySeconds();
  const p = readPcap(pcap);
  assert.deepEqual(p.version, [2, 4]);
  assert.equal(p.linktype, LINKTYPE_IEEE802_15_4_WITHFCS);
  assert.ok(frames.length < PCAP_FRAMES, `${frames.length} frames fit the ring`);
  assert.equal(p.records.length, frames.length, "a pcap record for each frame record of the log");
  for (const [i, r] of p.records.entries()) {
    assert.ok(r.data.length >= 5 && r.data.length <= 127 && r.data.length === r.origLen, `record ${i}: ${r.data.length} B`);
    assert.ok(fcsOk(r.data), `record ${i} ends in its FCS`);
    assert.deepEqual([...r.data], [...frames[i]!], `record ${i} is the frame of the log`);
  }
  assert.ok(p.records.every((r, i) => i === 0 || r.t >= p.records[i - 1]!.t), "in time order");
  console.log(`60 s: ${p.records.length} frames, ${pcap.length} B of pcap, On sent at ${onAt.toFixed(0)} ms`);
});

const ts = tshark();
test("tshark opens the pcap and, with NWK_KEY, decrypts the On/Off On", { skip: skip || (!ts && "tshark is not on PATH: the pcap is checked by readPcap alone") }, async () => {
  const { pcap, frames } = await sixtySeconds();
  const dir = mkdtempSync(join(tmpdir(), "webemu-pcap-"));
  try {
    const file = join(dir, "emu.pcap");
    writeFileSync(file, pcap);
    const key = ["-o", `uat:zigbee_pc_keys:"${NWK_KEY}","Normal","emulator"`];
    const all = execFileSync(ts!, ["-r", file, "-T", "fields", "-e", "frame.number"], { encoding: "utf8" }).trim().split("\n");
    assert.equal(all.length, frames.length);
    const on = execFileSync(ts!, ["-r", file, ...key, "-Y", "zbee_aps.cluster == 0x0006 && zbee_zcl", "-V"], { encoding: "utf8" });
    assert.match(on, /Command: On \(0x01\)/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

const traceDir = resolve(root, "target/tc32-lilygo_t_zigbee-1.00-trace");
const traceSkip = skip || (!existsSync(resolve(traceDir, "bulb-tc32.emu.json")) && "no LILYGO trace build (cargo xtask build --board LILYGO_T_ZigBee-1.00 --profile bulb-trace)");

test("the LILYGO trace build, given ZB_TRACE from its manifest as the page does, logs its boot, its way up and a MAC entry per transmission in 10 s", { skip: traceSkip }, async () => {
  const { fwEntries, firmwareOf } = await import("../src/emulator/log/firmware.ts");
  const m = JSON.parse(readFileSync(resolve(traceDir, "bulb-tc32.emu.json"), "utf8")) as { flash_offset: number; idle: [number, number]; symbols: Record<string, number> };
  const x = await instantiate(readFileSync(wasmPath));
  put(x, x.image_buf, readFileSync(resolve(traceDir, "bulb-tc32.bin")));
  check(x, x.sim_new(3, 11, 1, 0, m.flash_offset, m.idle[0], m.idle[1]), "sim_new");
  assert.equal(x.sim_fwlog(0x84_0001 + 0.5), E.arg, "an address that is no word of SRAM is refused");
  check(x, x.sim_fwlog(m.symbols.ZB_TRACE!), "sim_fwlog");
  const lines: string[] = [];
  let macs = 0, attempts = 0, dutFrames = 0;
  while (x.sim_now() < 10_000) {
    check(x, x.sim_run(50), "sim_run");
    for (const r of takeRecords(x).records) {
      if (r.kind === KIND.frame) {
        const f = frameOf(r);
        if (f.who === 0 && ((f.psdu[0] ?? 0) & 7) !== 2) dutFrames++;
      }
      if (r.kind !== KIND.firmware) continue;
      const fw = firmwareOf(r);
      for (const e of fwEntries(r)) lines.push(`${e.level} ${e.sub} ${e.text}`);
      if (lines.at(-1)!.includes(" mac MAC seq")) {
        macs++;
        attempts += (fw.aux & 0xff) - ((fw.aux >>> 8) & 0xff);
      }
    }
  }
  assert.ok(lines.slice(0, 5).some((l) => /^info sys boot after power on \(cold start\)/.test(l)), lines.slice(0, 5).join("\n"));
  assert.ok(lines.some((l) => l === "info net state waiting for the key → up: network key"), lines.slice(0, 30).join("\n"));
  assert.ok(lines.some((l) => l.startsWith("info nbr neighbour 0x0000 (coordinator) added as its parent")));
  assert.ok(!lines.some((l) => l.includes("lost")), "no event lost");
  assert.ok(macs > 0 && Math.abs(attempts - dutFrames) <= 2, `${attempts} attempts on air in ${macs} MAC entries, ${dutFrames} frames of the device but ACKs`);
});

test("an image without the ring gives no firmware record", { skip }, async () => {
  const x = await start(false);
  check(x, x.sim_run(3000), "sim_run");
  assert.ok(takeRecords(x).records.every((r) => r.kind !== KIND.firmware));
});
