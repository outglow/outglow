// Bulb images of target/ in the WebAssembly module, placed by their manifest
// alone (no ELF) as the page places them, joined to the coordinator.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";

import { parseManifest } from "../src/emulator/image.ts";
import { O, type Exports } from "../src/emulator/protocol.ts";
import { check, instantiate, observe, put } from "../src/emulator/webemu.ts";

const root = resolve(import.meta.dirname, "../..");
const wasmPath = process.env.WEBEMU_WASM ?? resolve(root, "emulator/rs/web/pkg/webemu.wasm");

export function imageDir(board: string): string {
  return board === "ESMLFzm_w6_Dimm-4.63" ? resolve(root, "target/tc32") : resolve(root, `target/tc32-${board.toLowerCase()}`);
}

export function skipFor(board: string): string | false {
  const dir = imageDir(board);
  const missing = [wasmPath, resolve(dir, "bulb-tc32.bin"), resolve(dir, "bulb-tc32.emu.json")].filter((p) => !existsSync(p));
  return missing.length ? `missing ${missing.join(", ")} (cargo xtask web, cargo xtask build --board ${board})` : false;
}

// The image with its manifest, joined to the coordinator.
export async function joinedBulb(board: string): Promise<Exports> {
  const dir = imageDir(board);
  const m = parseManifest(JSON.parse(readFileSync(resolve(dir, "bulb-tc32.emu.json"), "utf8")));
  assert.equal(m.board, board);
  const x = await instantiate(readFileSync(wasmPath));
  put(x, x.image_buf, readFileSync(resolve(dir, "bulb-tc32.bin")));
  check(x, x.sim_new(3, 11, 1, 0, m.flash_offset, m.idle?.[0] ?? 0, m.idle?.[1] ?? 0), "sim_new");
  while (x.sim_now() < 10_000 && observe(x)[O.joined] !== 1) check(x, x.sim_run(50), "sim_run");
  assert.equal(observe(x)[O.joined], 1, `${board} joined by ${x.sim_now()} ms`);
  return x;
}

export function zcl(x: Exports, cluster: number, cmd: number, payload: number[], ms = 1500): void {
  put(x, x.arg_buf, new Uint8Array(payload));
  check(x, x.sim_zcl(cluster, cmd), "sim_zcl");
  check(x, x.sim_run(ms), "sim_run");
}

