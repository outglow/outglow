import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { test } from "node:test";

import { E, O, type Exports } from "../src/emulator/protocol.ts";
import { check, instantiate, observe, put } from "../src/emulator/webemu.ts";
import { boardTag, ImageError, parseManifest, place, type Placement } from "../src/emulator/image.ts";

const root = resolve(import.meta.dirname, "../..");
const wasmPath = process.env.WEBEMU_WASM ?? resolve(root, "emulator/rs/web/pkg/webemu.wasm");
const dimmDir = process.env.WEBEMU_DIMM_DIR ?? resolve(root, "target/tc32");
const files = ["bulb-tc32.bin", "bulb-tc32.elf", "bulb-tc32.emu.json"].map((f) => resolve(dimmDir, f));
const missing = [wasmPath, ...files].filter((p) => !existsSync(p));
const skip = missing.length ? `missing ${missing.join(", ")} (cargo xtask web, cargo xtask build)` : false;

const bin = (): Uint8Array<ArrayBuffer> => new Uint8Array(readFileSync(resolve(dimmDir, "bulb-tc32.bin")));
const manifest = () => parseManifest(JSON.parse(readFileSync(resolve(dimmDir, "bulb-tc32.emu.json"), "utf8")));

async function start(p: Placement, elf: boolean): Promise<Exports> {
  const x = await instantiate(readFileSync(wasmPath));
  put(x, x.image_buf, bin());
  if (elf) put(x, x.elf_buf, readFileSync(resolve(dimmDir, "bulb-tc32.elf")));
  check(x, x.sim_new(3, 11, 1, 0, p.shift, p.idle?.[0] ?? 0, p.idle?.[1] ?? 0), "sim_new");
  return x;
}

async function joinAndRun(x: Exports, ms: number): Promise<number> {
  while (x.sim_now() < 20_000 && observe(x)[O.joined] !== 1) check(x, x.sim_run(100), "sim_run");
  assert.equal(observe(x)[O.joined], 1, `joined by ${x.sim_now()} ms`);
  const t0 = performance.now();
  check(x, x.sim_run(ms), "sim_run");
  return performance.now() - t0;
}

test("the dimmable image with its manifest alone lies at 0x6a000 and joins as fast as with its ELF", { skip }, async () => {
  const m = manifest();
  assert.equal(m.flash_offset, 0x6a000);
  assert.equal(m.board, "ESMLFzm_w6_Dimm-4.63");
  assert.ok(m.idle);
  const byManifest = await place(bin(), { manifest: m });
  assert.deepEqual(byManifest, { shift: 0x6a000, idle: m.idle, board: m.board, source: "manifest" });
  const byElf = (await place(bin(), { elf: true }))!;
  const walls: [number, number][] = [];
  for (let i = 0; i < 3; i++) {
    walls.push([await joinAndRun(await start(byManifest!, false), 30_000), await joinAndRun(await start(byElf, true), 30_000)]);
  }
  const best = (k: 0 | 1): number => Math.min(...walls.map((w) => w[k]));
  const ratio = best(0) / best(1);
  console.log(`30 s emulated after the join: manifest ${best(0).toFixed(0)} ms, ELF ${best(1).toFixed(0)} ms of wall time, ratio ${ratio.toFixed(3)}`);
  assert.ok(ratio > 0.9 && ratio < 1.1, `ratio ${ratio}`);
});

test("a bare .bin of a board known from its tag starts at its board's offset, not at the guessed one", { skip }, async () => {
  const image = bin();
  assert.equal(boardTag(image), "ESMLFzm_w6_Dimm-4.63");
  const p = (await place(image, {}))!;
  assert.deepEqual(p, { shift: 0x6a000, idle: null, board: "ESMLFzm_w6_Dimm-4.63", source: "board" });
  const x = await start(p, false);
  while (x.sim_now() < 20_000 && observe(x)[O.joined] !== 1) check(x, x.sim_run(100), "sim_run");
  assert.equal(observe(x)[O.joined], 1, `joined by ${x.sim_now()} ms`);
});

test("an image that does not match its manifest is refused", { skip }, async () => {
  const image = bin();
  image[100] = (image[100] ?? 0) ^ 0xff;
  await assert.rejects(place(image, { manifest: manifest() }), (e: unknown) => e instanceof ImageError && /does not match its manifest/.test(e.message));
  await assert.rejects(place(bin().slice(1), { manifest: manifest() }), ImageError);
});

test("an image without a board tag, manifest or ELF has no placement until a layout is chosen", async () => {
  const image = new Uint8Array(4096);
  assert.equal(boardTag(image), null);
  assert.equal(await place(image, {}), null);
  assert.deepEqual(await place(image, { layout: "BARE_512K" }), { shift: 0, idle: null, board: null, source: "layout", layout: "BARE_512K" });
});

test("the board tag is read as the firmware tools read it", () => {
  const enc = (s: string): Uint8Array => new TextEncoder().encode(s);
  assert.equal(boardTag(enc("\x00\x01outglow-board:LILYGO_T_ZigBee-1.00\x00")), "LILYGO_T_ZigBee-1.00");
  assert.equal(boardTag(enc("outglow-board:ESMLFzm_w6_TW-4.6312")), "ESMLFzm_w6_TW-4.63");
  assert.equal(boardTag(enc("x open-eglo-board:ESMLFzm_w6_Dimm-4.63\x00")), "ESMLFzm_w6_Dimm-4.63");
  for (const not of ["outglow-board:EGLO_ZM_RGB_W-4.6", "outglow-board:-4.62", "outglow-board:A+4.62", "no tag"]) assert.equal(boardTag(enc(not)), null, not);
});

test("a manifest of another schema or without its fields is refused", () => {
  const good = { schema: 1, board: "B-1.00", flash_offset: 0, size: 1, sha256: "a".repeat(64), idle: [2, 4] };
  assert.equal(parseManifest(good).board, "B-1.00");
  for (const [k, v] of [["schema", 2], ["board", ""], ["flash_offset", -1], ["sha256", "xyz"], ["idle", [4, 2]], ["size", null]] as const) {
    assert.throws(() => parseManifest({ ...good, [k]: v }), ImageError, k);
  }
  assert.equal(E.ok, 0);
});
