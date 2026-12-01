// The page's speed benchmark (src/emulator/bench/bench.ts) in node, on the
// same module and LILYGO T-Zigbee image with its manifest, for the speed
// matrix: prints the JSON the page's ?bench mode gives.
//
//   node --experimental-transform-types test-node/bench.ts [--cpi 3,24] [--idle 1|0] [--ble 1]
import { readFileSync } from "node:fs";
import { cpus } from "node:os";
import { resolve } from "node:path";

import { benchRuns, report } from "../src/emulator/bench/options.ts";
import { runBench, warmUp } from "../src/emulator/bench/bench.ts";
import { parseManifest } from "../src/emulator/image.ts";
import { instantiate } from "../src/emulator/webemu.ts";

const root = resolve(import.meta.dirname, "../..");
const wasmPath = process.env.WEBEMU_WASM ?? resolve(root, "emulator/rs/web/pkg/webemu.wasm");
const imageDir = process.env.WEBEMU_IMAGE_DIR ?? resolve(root, "target/tc32-lilygo_t_zigbee-1.00");
const args = process.argv.slice(2);
const opt = (name: string): string | undefined => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const q = new URLSearchParams({ bench: "" });
for (const k of ["cpi", "idle", "ble"]) {
  const v = opt(`--${k}`);
  if (v !== undefined) q.set(k, v);
}

const wasm = await WebAssembly.compile(readFileSync(wasmPath));
const image = new Uint8Array(readFileSync(resolve(imageDir, "bulb-tc32.bin")));
const m = parseManifest(JSON.parse(readFileSync(resolve(imageDir, "bulb-tc32.emu.json"), "utf8")));
warmUp(await instantiate(wasm), { image, shift: m.flash_offset, idle: m.idle });
const runs = [];
for (const r of benchRuns(q.toString())!) {
  const x = await instantiate(wasm);
  const res = runBench(x, { image, shift: m.flash_offset, idle: m.idle }, r);
  console.error(`cpi ${r.cpi}, idle ${r.idleSkip ? "skipped" : "emulated"}${r.ble ? `, BLE (logged in at ${res.bleReadyAtMs} ms)` : ""}: ${res.phases.map((p) => `${p.phase} x${p.speed}`).join(", ")}, joined at ${res.joinedAtMs} ms`);
  runs.push(res);
}
const out = report({
  runs,
  userAgent: `Node.js/${process.versions.node} V8/${process.versions.v8}`,
  hardwareConcurrency: cpus().length,
  device: cpus()[0]?.model ?? null,
  image: { board: m.board, sha256: m.sha256, source_commit: m.source_commit },
  date: new Date(),
});
console.log(JSON.stringify(out, null, 2));
