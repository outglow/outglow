// The emulator's log of frames: the order by time, the frames in words with
// the names of the ZCL, the filters, and the pcap read back.
import { describe, expect, test } from "vitest";

import { describe as words, frameEntry, lineOf, Names, valueText, type Entry } from "../src/emulator/log/entries";
import { matcher, NO_FILTER } from "../src/emulator/log/filter";
import { Reorder, WINDOW_MS } from "../src/emulator/log/order";
import { fcs, fcsOk, readPcap } from "../src/emulator/log/pcap";
import { KIND, LAYER, LAYERS, WHO, ATTR_NONE } from "../src/emulator/protocol";
import type { Frame, Layers, ZclRecord } from "../src/emulator/records";

describe("the order of the log", () => {
  const at = (t: number, seq: number) => ({ t, seq });

  test("records given out of order come out sorted by time, then by record", () => {
    const r = new Reorder<{ t: number; seq: number }>();
    r.push([at(10, 1), at(4, 2), at(30, 3)]);
    r.push([at(4, 0), at(12, 5), at(2, 4)]);
    const out = r.take(30 + WINDOW_MS + 1);
    expect(out).toEqual([at(2, 4), at(4, 0), at(4, 2), at(10, 1), at(12, 5), at(30, 3)]);
    expect(r.size).toBe(0);
  });

  test("holds the last window of emulated time, so a frame that ends late still goes before what followed its start", () => {
    const r = new Reorder<{ t: number; seq: number }>();
    r.push([at(100, 1), at(140, 2)]);
    expect(r.take(160)).toEqual([at(100, 1)]);
    r.push([at(120, 3)]);
    expect(r.take(200)).toEqual([at(120, 3), at(140, 2)]);
    r.push([at(190, 4)]);
    expect(r.take(200)).toEqual([]);
    expect(r.take(200, true)).toEqual([at(190, 4)]);
  });
});

const layers = (over: Partial<Layers>): Layers => {
  const l: Record<string, number | bigint | Uint8Array> = {};
  for (const [k, slot] of Object.entries(LAYERS)) l[k] = slot.ty === "u64" ? 0n : 0;
  l.payload = new Uint8Array();
  return { ...(l as Layers), ...over };
};

const frame = (who: number = WHO.coord): Frame => ({ seq: 1, node: who === WHO.dut ? 0 : 1, t0: 1250.5, t1: 1252, ch: 11, who, whoIndex: 0, psdu: new Uint8Array([0x02, 0, 0x41, 0, 0]) });

const zclLayers = (cluster: number, fc: number, cmd: number, payload: number[] = []): Layers =>
  layers({
    layers: LAYER.mac | LAYER.nwk | LAYER.nwkPlain | LAYER.aps | LAYER.apsPlain | LAYER.zcl,
    macType: 1,
    macDstMode: 2,
    macDst: 0x7a21n,
    macSrcMode: 2,
    nwkSrc: 0,
    nwkDst: 0x7a21,
    apsCluster: cluster,
    apsProfile: 0x0104,
    apsDstEp: 1,
    apsSrcEp: 1,
    zclFc: fc,
    zclCmd: cmd,
    payload: new Uint8Array(payload),
  });

describe("a frame in words", () => {
  test("names the cluster and command of ZCL, with its direction and arguments", () => {
    expect(words(frame(), zclLayers(0x0006, 0x01, 0x01))).toBe("On/Off: On");
    expect(words(frame(), zclLayers(0x0008, 0x01, 0x04, [64, 5, 0]))).toBe("Level Control: Move To Level With On/Off (level 64, 0.5 s)");
    expect(words(frame(), zclLayers(0x0004, 0x09, 0x00, [0, 1, 0]))).toBe("Groups: Add Group Response 000100");
    expect(words(frame(), zclLayers(0x0300, 0x01, 0x0a, [0x99, 0x01, 0x0a, 0]))).toBe("Color Control: Move To Color Temperature (409 mired, 1 s)");
  });

  test("gives the attributes the module decoded, and a default response with its command and status", () => {
    const z = (over: Partial<ZclRecord>): ZclRecord => ({ frame: 1, status: ATTR_NONE, ofCmd: ATTR_NONE, truncated: false, attrs: [], ...over });
    const report = z({ attrs: [{ attr: 0, status: ATTR_NONE, type: 0x10, dir: ATTR_NONE, value: new Uint8Array([1]) }] });
    expect(words(frame(WHO.dut), zclLayers(0x0006, 0x18, 0x0a), report)).toBe("On/Off: Report Attributes: OnOff = true");
    const read = z({
      attrs: [
        { attr: 5, status: 0, type: 0x42, dir: ATTR_NONE, value: new TextEncoder().encode("\x05T-Zig") },
        { attr: 0x4000, status: 0x86, type: ATTR_NONE, dir: ATTR_NONE, value: new Uint8Array() },
        { attr: 0xfffd, status: 0, type: 0x21, dir: ATTR_NONE, value: new Uint8Array([3, 0]) },
      ],
    });
    expect(words(frame(WHO.dut), zclLayers(0x0000, 0x18, 0x01), read)).toBe('Basic: Read Attributes Response: ModelIdentifier = "T-Zig", SWBuildID: UNSUPPORTED_ATTRIBUTE, ClusterRevision = 3');
    expect(words(frame(WHO.dut), zclLayers(0x0006, 0x18, 0x0b, [1, 0]), z({ status: 0, ofCmd: 1 }))).toBe("On/Off: Default Response to On: SUCCESS");
    const cfg = z({ attrs: [{ attr: 0, status: ATTR_NONE, type: 0x20, dir: 0, value: new Uint8Array([1, 0, 0x2c, 1, 5]) }] });
    expect(words(frame(), zclLayers(0x0008, 0x00, 0x06), cfg)).toBe("Level Control: Configure Reporting: CurrentLevel: uint8 every 1..300 s, change 5");
  });

  test("tells MAC, NWK and APS frames apart, and who sent to whom", () => {
    const names = new Names();
    names.dut = 0x7a21;
    const ack = frameEntry(names, frame(WHO.dut), layers({ layers: LAYER.mac, macType: 2, macSeq: 67 }));
    expect([ack.from, ack.to, ack.layer, ack.text, ack.ack]).toEqual(["dut", "–", "MAC", "Ack seq 67", true]);
    const ls = frameEntry(names, frame(WHO.dut), layers({ layers: LAYER.mac | LAYER.nwk | LAYER.nwkPlain, macType: 1, macDstMode: 2, macDst: 0xffffn, nwkType: 1, nwkCmd: 8, payload: new Uint8Array([8, 0x61]) }));
    expect([ls.to, ls.layer, ls.text, ls.linkStatus]).toEqual(["broadcast", "NWK", "Link Status 61", true]);
    const on = frameEntry(names, frame(), zclLayers(0x0006, 0x01, 0x01));
    expect([on.from, on.to, on.layer, on.cluster]).toEqual(["coord", "dut", "ZCL", 6]);
    expect(lineOf(on)).toBe("     1.250 ch11 coord → dut          ZCL   On/Off: On");
    const enc = frameEntry(names, frame(), layers({ layers: LAYER.mac | LAYER.nwk, macType: 1, nwkSrc: 0, nwkDst: 0x7a21 }));
    expect(enc.text).toBe("NWK 0x0000→0x7a21 (not decrypted)");
  });

  test("values by their ZCL type", () => {
    expect(valueText(0x29, new Uint8Array([0xfe, 0xff]))).toBe("-2");
    expect(valueText(0x23, new Uint8Array([0, 0, 0, 1]))).toBe("16777216");
    expect(valueText(0x19, new Uint8Array([0x10, 0]))).toBe("0x0010");
    expect(valueText(0xf0, new Uint8Array([0xf4, 0x8b, 0x83, 0x11, 0xce, 0x38, 0xc1, 0xa4]))).toBe("a4:c1:38:ce:11:83:8b:f4");
    expect(valueText(0x39, new Uint8Array([0, 0, 0xc0, 0x3f]))).toBe("1.5");
    expect(valueText(0x41, new Uint8Array([2, 0xab, 0xcd]))).toBe("0xabcd");
  });
});

describe("the filters", () => {
  const names = new Names();
  const entries: Entry[] = [
    frameEntry(names, frame(), zclLayers(0x0006, 0x01, 0x01)),
    frameEntry(names, frame(), zclLayers(0x0008, 0x01, 0x04, [64, 5, 0])),
    frameEntry(names, frame(WHO.dut), layers({ layers: LAYER.mac, macType: 2 })),
    frameEntry(names, frame(WHO.dut), layers({ layers: LAYER.mac | LAYER.nwk | LAYER.nwkPlain, macType: 1, nwkType: 1, nwkCmd: 8, payload: new Uint8Array([8]) })),
    { ...frameEntry(names, frame(), zclLayers(0x0006, 0x01, 0x00)), seq: 9 },
    { seq: 10, t: 2000, kind: KIND.joined, ch: null, from: "world", to: "", layer: "event", cluster: null, ack: false, linkStatus: false, text: "joined as 0x7a21" },
  ];
  const keep = (f: Partial<typeof NO_FILTER>) => entries.filter(matcher({ ...NO_FILTER, ...f })).map((e) => e.text);

  test("by cluster, layer, sender, without ACKs or Link Status, and by text", () => {
    expect(keep({})).toHaveLength(entries.length);
    expect(keep({ cluster: 0x0006 })).toEqual(["On/Off: On", "On/Off: Off"]);
    expect(keep({ layer: "event" })).toEqual(["joined as 0x7a21"]);
    expect(keep({ from: "dut" })).toEqual(["Ack seq 0", "Link Status"]);
    expect(keep({ noAck: true, noLinkStatus: true, layer: "" })).not.toContain("Ack seq 0");
    expect(keep({ noLinkStatus: true })).not.toContain("Link Status");
    expect(keep({ text: "LEVEL 64" })).toEqual(["Level Control: Move To Level With On/Off (level 64, 0.5 s)"]);
  });
});

describe("the pcap read back", () => {
  const head = [0xd4, 0xc3, 0xb2, 0xa1, 2, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 195, 0, 0, 0];
  const rec = (sec: number, usec: number, data: number[], orig = data.length) => {
    const b = new Uint8Array(16 + data.length);
    const v = new DataView(b.buffer);
    v.setUint32(0, sec, true);
    v.setUint32(4, usec, true);
    v.setUint32(8, data.length, true);
    v.setUint32(12, orig, true);
    b.set(data, 16);
    return [...b];
  };

  test("gives the linktype, each record's time and bytes, and refuses a cut or malformed file", () => {
    const p = readPcap(new Uint8Array([...head, ...rec(1, 234500, [1, 2, 3]), ...rec(2, 0, [])]));
    expect(p.linktype).toBe(195);
    expect(p.snaplen).toBe(256);
    expect(p.records.map((r) => [r.t, [...r.data]])).toEqual([[1234.5, [1, 2, 3]], [2000, []]]);
    expect(() => readPcap(new Uint8Array(head.slice(0, 20)))).toThrow(/shorter than its header/);
    expect(() => readPcap(new Uint8Array([...head, ...rec(1, 0, [1, 2, 3]).slice(0, 18)]))).toThrow(/past the end/);
    expect(() => readPcap(new Uint8Array([...head, ...rec(1, 2_000_000, [1])]))).toThrow(/µs/);
    expect(() => readPcap(new Uint8Array([...head, ...rec(1, 0, [1, 2], 1)]))).toThrow(/kept of/);
  });

  test("checks the FCS of IEEE 802.15.4 (CRC-16/KERMIT)", () => {
    expect(fcs(new TextEncoder().encode("123456789"))).toBe(0x2189);
    const mpdu = [0x02, 0x00, 0x43];
    const c = fcs(new Uint8Array(mpdu));
    expect(fcsOk(new Uint8Array([...mpdu, c & 0xff, c >> 8]))).toBe(true);
    expect(fcsOk(new Uint8Array([...mpdu, (c & 0xff) ^ 1, c >> 8]))).toBe(false);
    expect(fcsOk(new Uint8Array([1]))).toBe(false);
  });
});

describe("the records the frame log leaves to others", () => {
  test("the firmware's own events go to the Firmware tab only, never as lines of the world", async () => {
    const { EntryBuilder } = await import("../src/emulator/log/entries");
    const fw = new Uint8Array([0x81, 0xff, 0x00, 0xc3, 0x10, 0x20, 0x30, 0x40, 0xfe, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07]);
    const world = new TextEncoder().encode("coordinator started");
    const out = new EntryBuilder().add({
      count: 3,
      dropped: 0,
      firstSeq: 0,
      records: [
        { kind: KIND.firmware, node: 0, seq: 0, t: 36_633, body: fw },
        { kind: KIND.world, node: 0, seq: 1, t: 36_700, body: world },
        { kind: KIND.firmware, node: 0, seq: 2, t: 36_937, body: fw },
      ],
    });
    expect(out.map((e) => [e.t, e.from, e.text])).toEqual([[36_700, "world", "coordinator started"]]);
  });

  test("the chip's wakes go to the sleep strip, not to the log", async () => {
    const { EntryBuilder } = await import("../src/emulator/log/entries");
    const out = new EntryBuilder().add({ count: 1, dropped: 0, firstSeq: 0, records: [{ kind: KIND.wake, node: 0, seq: 0, t: 30_011, body: new Uint8Array(16).fill(2) }] });
    expect(out).toEqual([]);
  });

  test("a temperature in a report says its degrees beside the hundredths", async () => {
    const { attrText } = await import("../src/emulator/log/entries");
    const a = { attr: 0, status: 0xff, type: 0x29, dir: 0, value: new Uint8Array([0x35, 0x08]) };
    expect(attrText(0x0402, 0x0a, a)).toMatch(/= 2101 \(21\.01 °C\)$/);
  });

  test("a battery in a report says its volts and percent beside the raw value, nothing for 0xff", async () => {
    const { attrText } = await import("../src/emulator/log/entries");
    const a = (attr: number, v: number) => ({ attr, status: 0xff, type: 0x20, dir: 0, value: new Uint8Array([v]) });
    expect(attrText(0x0001, 0x0a, a(0x0020, 28))).toMatch(/= 28 \(2\.8 V\)$/);
    expect(attrText(0x0001, 0x0a, a(0x0021, 160))).toMatch(/= 160 \(80 %\)$/);
    expect(attrText(0x0001, 0x0a, a(0x0021, 0xff))).toMatch(/= 255$/);
  });
});
