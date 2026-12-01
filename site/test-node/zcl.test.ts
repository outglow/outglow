// The ZCL panel's commands in the WebAssembly module, through sim_zcl_ex and
// the device's replies recorded as the page reads them: a colour temperature
// moves the tunable white's two channels opposite ways and Read Attributes
// answers it, a group's On reaches the bulb only in that group, a recalled
// scene brings back its level, and discovery finds the clusters.
import assert from "node:assert/strict";
import { test } from "node:test";

import { BOARDS } from "../src/emulator/boards.gen.ts";
import { activeEndpoints, cmds, describeReply, readAttributesResponse, replyOf, simpleDescriptor, type Cmd, type Reply } from "../src/emulator/controls/zcl.ts";
import { pinIndex } from "../src/emulator/board/drawing.ts";
import { ADDR, KIND, O, type Exports } from "../src/emulator/protocol.ts";
import { check, observe, outBytes, put, takeRecords } from "../src/emulator/webemu.ts";
import { joinedBulb, skipFor } from "./bulbs.ts";

const TW = "EGLO_ZM_TW-4.60";
const DIMM = "ESMLFzm_w6_Dimm-4.63";

function send(x: Exports, c: Cmd, to: { ep?: number; group?: number } = {}, ms = 1500): Reply[] {
  takeRecords(x);
  put(x, x.arg_buf, new Uint8Array(c.payload));
  const g = to.group ?? null;
  check(x, x.sim_zcl_ex(to.ep ?? 1, g === null ? ADDR.device : ADDR.group, g ?? 0, c.cluster, c.cmd, -1, c.general ? 1 : 0), c.name);
  assert.equal(outBytes(x).length, 1, "the ZCL sequence number");
  check(x, x.sim_run(ms), "sim_run");
  return takeRecords(x).records.filter((r) => r.kind === KIND.zcl).map((r) => replyOf(r.t, r.body));
}

function read(x: Exports, cluster: number, attr: number): number {
  const r = send(x, cmds.read(cluster, [attr])).find((v) => v.cluster === cluster && v.cmd === 0x01);
  assert.ok(r, `no Read Attributes Response for ${cluster}/${attr}`);
  const a = readAttributesResponse(r.payload)[0]!;
  assert.equal(a.status, 0, describeReply(r));
  return a.value as number;
}

test("tunable white: 153 and 454 mireds move the two channels opposite ways, Read Attributes 0x0300/0x0007 answers the value set", { skip: skipFor(TW) }, async () => {
  const x = await joinedBulb(TW);
  const b = BOARDS.find((v) => v.name === TW)!;
  const drive = (role: string): number => observe(x)[O.pins + pinIndex(b.channels.find((c) => c.role === role)!.pin)!] ?? NaN;
  send(x, cmds.on());
  send(x, cmds.level(254, 0));
  send(x, cmds.ct(153, 0));
  const cold = [drive("warm"), drive("cold")];
  assert.equal(read(x, 0x0300, 0x0007), 153);
  const replies = send(x, cmds.ct(454, 0));
  assert.ok(replies.some((r) => describeReply(r) === "Color Control: Default Response to command 0x0a: SUCCESS"), replies.map(describeReply).join("; "));
  const warm = [drive("warm"), drive("cold")];
  console.log(`${TW}: warm, cold at 153 mireds ${cold.map((v) => v.toFixed(3))}, at 454 ${warm.map((v) => v.toFixed(3))}`);
  assert.ok(warm[0]! > cold[0]! && warm[1]! < cold[1]!, "the warm channel up, the cold one down");
  assert.equal(read(x, 0x0300, 0x0007), b.ct[1], "clamped to the device's warm end");
});

test("Add Group, then On to the group lights the bulb, On to another group does not", { skip: skipFor(DIMM) }, async () => {
  const x = await joinedBulb(DIMM);
  const pwm0 = (): number => observe(x)[O.duty] ?? NaN;
  const added = send(x, cmds.addGroup(0x0102));
  assert.ok(added.some((r) => describeReply(r) === "Groups: Add Group Response: SUCCESS"), added.map(describeReply).join("; "));
  send(x, cmds.off());
  assert.equal(pwm0(), 0);
  send(x, cmds.on(), { group: 0x0203 });
  assert.equal(pwm0(), 0, "On to a group the bulb is not in");
  send(x, cmds.on(), { group: 0x0102 });
  assert.ok(pwm0() > 0, "On to its group");
});

test("Store Scene, a change of level, Recall Scene brings the level back", { skip: skipFor(DIMM) }, async () => {
  const x = await joinedBulb(DIMM);
  send(x, cmds.on());
  send(x, cmds.level(200, 0));
  const stored = send(x, cmds.storeScene(0, 3));
  assert.ok(stored.some((r) => describeReply(r) === "Scenes: Store Scene Response: SUCCESS"), stored.map(describeReply).join("; "));
  send(x, cmds.level(40, 0));
  assert.equal(read(x, 0x0008, 0x0000), 40);
  send(x, cmds.recallScene(0, 3));
  assert.equal(read(x, 0x0008, 0x0000), 200);
});

test("discovery: Active_EP and Simple_Desc name the clusters of the light's endpoint, no Color Control on the dimmable bulb", { skip: skipFor(DIMM) }, async () => {
  const x = await joinedBulb(DIMM);
  const short = observe(x)[O.short]!;
  const zdo = (cluster: number, payload: number[]): Reply[] => {
    takeRecords(x);
    put(x, x.arg_buf, new Uint8Array(payload));
    check(x, x.sim_zdo(cluster), "sim_zdo");
    check(x, x.sim_run(1000), "sim_run");
    return takeRecords(x).records.filter((r) => r.kind === KIND.zcl).map((r) => replyOf(r.t, r.body));
  };
  const addr = [short & 0xff, short >> 8];
  const eps = activeEndpoints(zdo(0x0005, addr).find((r) => r.profile === 0 && r.cluster === 0x8005)!.payload)!;
  assert.ok(eps.includes(1), eps.join());
  const d = simpleDescriptor(zdo(0x0004, [...addr, 1]).find((r) => r.cluster === 0x8004)!.payload)!;
  assert.equal(d.profile, 0x0104);
  for (const c of [0x0003, 0x0004, 0x0005, 0x0006, 0x0008]) assert.ok(d.inputs.includes(c), `0x${c.toString(16)} in ${d.inputs.join()}`);
  assert.ok(!d.inputs.includes(0x0300));
});
