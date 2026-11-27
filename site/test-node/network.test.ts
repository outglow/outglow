// Worlds of several chips in WebAssembly as the network card builds them,
// placed by the dimmable bulb's manifest alone: the chain coordinator – A – B
// with B out of the coordinator's reach joins through A (B's parent in the
// table and in its frames is A); with A off, B, a router, keeps its network
// but nothing of it reaches the coordinator (the current firmware: a router
// has no parent to lose and does not rejoin); the same world from the same
// seed sends the same frames; and the cost of the emulation grows with the
// number of bulbs about linearly (n = 1, 2, 4), printed for WEB-15's table.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { test } from "node:test";

import { MAC_SECTORS, RESET_SECTORS } from "../src/emulator/boards.gen.ts";
import { parseManifest } from "../src/emulator/image.ts";
import { KIND, NODE_KIND, O, type Exports } from "../src/emulator/protocol.ts";
import { linksOf, nodesOf } from "../src/emulator/net/model.ts";
import { frameOf, layersOf, type Rec } from "../src/emulator/records.ts";
import { addNode } from "../src/emulator/net/add.ts";
import { check, instantiate, links, nodes, observe, pcapBytes, put, takeRecords } from "../src/emulator/webemu.ts";

const root = resolve(import.meta.dirname, "../..");
const wasmPath = process.env.WEBEMU_WASM ?? resolve(root, "emulator/rs/web/pkg/webemu.wasm");
const dir = resolve(root, "target/tc32");
const missing = [wasmPath, resolve(dir, "bulb-tc32.bin"), resolve(dir, "bulb-tc32.emu.json")].filter((p) => !existsSync(p));
const skip = missing.length ? `missing ${missing.join(", ")} (cargo xtask web, cargo xtask build)` : false;

const COORD = 1;

function chip() {
  const m = parseManifest(JSON.parse(readFileSync(resolve(dir, "bulb-tc32.emu.json"), "utf8")));
  const image = new Uint8Array(readFileSync(resolve(dir, "bulb-tc32.bin")));
  return { image, shift: m.flash_offset, idle: m.idle };
}

// Bulbs at the places given, the first the chip of sim_new; the coordinator at (0, 0).
async function world(at: [number, number][], walls = 2, seed = 1): Promise<Exports> {
  const c = chip();
  const x = await instantiate(readFileSync(wasmPath));
  put(x, x.image_buf, c.image);
  check(x, x.sim_new(3, 11, 1, 0, c.shift, c.idle?.[0] ?? 0, c.idle?.[1] ?? 0), "sim_new");
  check(x, x.sim_mac(MAC_SECTORS.AWOX_1M), "sim_mac");
  check(x, x.sim_counter_at(RESET_SECTORS.AWOX_1M), "sim_counter_at");
  check(x, x.sim_place(0, at[0]![0], at[0]![1]), "sim_place");
  check(x, x.sim_walls(walls), "sim_walls");
  check(x, x.sim_seed(seed), "sim_seed");
  at.slice(1).forEach(([px, py], k) => {
    const chipImage = { image: c.image.slice().buffer, elf: null, shift: c.shift, idle: c.idle, counterAt: RESET_SECTORS.AWOX_1M, macAt: MAC_SECTORS.AWOX_1M, fwlog: null };
    const r = addNode(x, { kind: "chip", name: `bulb ${String.fromCharCode(66 + k)}`, x: px, y: py, chip: chipImage });
    assert.equal(r, k + 2, String(r));
  });
  check(x, x.sim_select(0), "sim_select");
  return x;
}

const table = (x: Exports) => nodesOf(nodes(x), observe(x)[O.nodes]!);

function runUntil(x: Exports, max: number, what: string, cond: () => boolean, recs?: Rec[]): void {
  const end = x.sim_now() + max;
  while (!cond() && x.sim_now() < end) {
    check(x, x.sim_run(100), "sim_run");
    if (recs) recs.push(...takeRecords(x).records);
  }
  assert.ok(cond(), `${what} by ${(x.sim_now() / 1000).toFixed(1)} s`);
}

test("in the chain coordinator – A – B, B joins through A, and with A off it keeps its network but nothing of it reaches the coordinator", { skip }, async () => {
  const x = await world([[10, 0], [22, 0]]);
  const link = (a: number, b: number) => linksOf(links(x)).find((l) => l.a === a && l.b === b)!;
  assert.equal(link(COORD, 2).reach, 0, "B is out of the coordinator's reach");
  const recs: Rec[] = [];
  runUntil(x, 60_000, "A and B join", () => table(x).filter((n) => n.kind === NODE_KIND.device).every((n) => n.joined), recs);
  check(x, x.sim_run(5_000), "sim_run");
  recs.push(...takeRecords(x).records);
  const [a, , b] = table(x);
  assert.equal(b!.parent, a!.short, "B's parent in the table is A");
  // In its frames: B's association request and its frames to the coordinator went to A.
  let fromB = -1;
  const dsts = new Set<number>();
  for (const r of recs) {
    if (r.kind === KIND.frame) fromB = r.node === 2 ? frameOf(r).seq : -1;
    else if (r.kind === KIND.layers && fromB >= 0) {
      const l = layersOf(r);
      if (l.frame === fromB && l.macType === 1 && l.macDstMode === 2) dsts.add(Number(l.macDst));
    }
  }
  assert.ok(dsts.has(a!.short!) && !dsts.has(0), `B's unicasts went to ${[...dsts].map((d) => d.toString(16)).join(", ")}`);
  assert.equal(link(COORD, 2).countAb + link(COORD, 2).countBa, 0, "the coordinator and B never heard each other");
  check(x, x.sim_power(0), "sim_power");
  const sent = table(x)[2]!.sent;
  check(x, x.sim_run(30_000), "sim_run");
  const after = table(x)[2]!;
  assert.ok(after.joined && after.sent > sent, "B keeps its network and goes on sending");
  assert.equal(link(COORD, 2).countBa + link(COORD, 2).countAb, 0, "nothing of B reached the coordinator");
});

test("the same world from the same seed sends the same frames", { skip }, async () => {
  const frames = async (seed: number) => {
    const x = await world([[10, 0], [19, 0]], 3, seed);
    check(x, x.sim_run(15_000), "sim_run");
    return Buffer.from(pcapBytes(x));
  };
  const one = await frames(7);
  assert.ok(one.length > 2000);
  assert.ok(one.equals(await frames(7)), "the same frames");
});

test("the cost of n bulbs grows about linearly (n = 1, 2, 4)", { skip }, async () => {
  const ring = (n: number): [number, number][] => Array.from({ length: n }, (_, k) => [3 * Math.cos((2 * Math.PI * k) / n), 3 * Math.sin((2 * Math.PI * k) / n)]);
  const cost: number[] = [];
  for (const n of [1, 2, 4]) {
    const x = await world(ring(n));
    runUntil(x, 60_000, `${n} bulbs join`, () => table(x).filter((m) => m.kind === NODE_KIND.device).every((m) => m.joined));
    check(x, x.sim_run(5_000), "sim_run");
    const t0 = performance.now();
    const s0 = x.sim_now();
    while (x.sim_now() < s0 + 20_000) {
      check(x, x.sim_run(50), "sim_run");
      takeRecords(x);
    }
    cost.push((performance.now() - t0) / 20_000);
  }
  const speeds = cost.map((c) => 1 / c);
  console.log(`emulated speed after the join, cpi 3: ${[1, 2, 4].map((n, i) => `${n} bulb${n > 1 ? "s" : ""} ×${speeds[i]!.toFixed(1)}`).join(", ")}; cost per bulb ${[1, 2, 4].map((n, i) => (cost[i]! / n / cost[0]!).toFixed(2)).join(", ")} of one`);
  // Linear but for the lockstep of several chips, which one chip alone does not need.
  const per4 = cost[2]! / 4;
  const per2 = cost[1]! / 2;
  assert.ok(per4 < per2 * 1.6 && per4 > per2 * 0.4, `per bulb at 4 ${per4.toFixed(4)} and at 2 ${per2.toFixed(4)} wall ms per emulated ms`);
  assert.ok(cost[1]! > cost[0]!, "two cost more than one");
});
