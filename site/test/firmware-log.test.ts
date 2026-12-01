// The firmware log: events of the ring in the words of the table generated
// from the firmware's source, their levels and filters, the line for events
// the ring lost, and the trace build the list of images names for an image.
import { describe, expect, test } from "vitest";

import { parseCatalog } from "../src/emulator/catalog";
import { DIAG, ENUMS, EVENTS } from "../src/emulator/fwlog.gen";
import { describe as words, firmwareOf, fwEntries, fwLine, fwMatcher, fwTextName, FW_DEFAULT, FW_NO_FILTER, type FwEntry, type FwRecord } from "../src/emulator/log/firmware";
import { FIRMWARE, FIRMWARE_LEN, KIND } from "../src/emulator/protocol";
import type { Rec } from "../src/emulator/records";

const id = (name: string): number => Number(Object.entries(EVENTS).find(([, e]) => e.name === name)![0]);
const state = (name: string): number => Number(Object.entries(ENUMS.state!).find(([, v]) => v === name)![0]);
const why = (name: string): number => Number(Object.entries(ENUMS.why!).find(([, v]) => v === name)![0]);

const rec = (r: Partial<FwRecord>): FwRecord => ({ kind: 0, detail: 0, seq: 0, src: 0, peer: 0, aux: 0, lost: 0, tick: 0, ...r });

function record(r: FwRecord, seq = 1, t = 1234.5): Rec {
  const body = new Uint8Array(FIRMWARE_LEN);
  const v = new DataView(body.buffer);
  v.setUint8(FIRMWARE.kind.at, r.kind);
  v.setUint8(FIRMWARE.detail.at, r.detail);
  v.setUint8(FIRMWARE.seq.at, r.seq);
  v.setUint16(FIRMWARE.src.at, r.src, true);
  v.setUint16(FIRMWARE.peer.at, r.peer, true);
  v.setUint32(FIRMWARE.aux.at, r.aux, true);
  v.setUint32(FIRMWARE.lost.at, r.lost, true);
  v.setUint32(FIRMWARE.tick.at, r.tick, true);
  return { kind: KIND.firmware, node: 0, seq, t, body };
}

describe("an event of the firmware in words", () => {
  test("a record is read field by field", () => {
    const r = rec({ kind: 0x20, detail: 1, seq: 2, src: 0x0304, peer: 0x0506, aux: 0x0708_090a, lost: 3, tick: 0xdead_beef });
    expect(firmwareOf(record(r))).toEqual(r);
  });

  test("a change of state names both states and why, and going up is info", () => {
    const w = words(rec({ kind: id("STATE"), detail: state("waiting for the key"), seq: state("up"), src: why("network key") }));
    expect(w).toEqual({ level: "info", sub: "net", name: "STATE", text: "state waiting for the key → up: network key" });
  });

  test("addresses are four hex digits with the well-known ones named, a neighbour carries its LQI", () => {
    expect(words(rec({ kind: DIAG + 5, src: 0x0000, peer: 179 })).text).toBe("neighbour 0x0000 (coordinator) added, LQI 179");
    expect(words(rec({ kind: id("DIAG_UP"), src: 0x7a21, peer: 0 })).text).toBe("network up as 0x7a21, parent 0x0000 (coordinator)");
    expect(words(rec({ kind: id("NETWORK"), detail: 11, seq: 1, src: 0x7a21, peer: 0x1a62, aux: 0 })).text).toBe("network: 0x7a21 on channel 11, PAN 0x1a62, depth 1, update 0");
  });

  test("a transmission with its attempts, and its level by its status", () => {
    const ok = words(rec({ kind: id("MAC"), detail: 0, seq: 7, src: 40, peer: 0x0000, aux: (160 << 16) | 1 }));
    expect(ok).toMatchObject({ level: "debug", sub: "mac", text: "MAC seq 7 to 0x0000 (coordinator), 40 B: ok, 1 attempt, 160 µs" });
    const lost = words(rec({ kind: id("MAC"), detail: 1, seq: 8, src: 40, peer: 0x1234, aux: (4000 << 16) | (1 << 8) | 4 }));
    expect(lost).toMatchObject({ level: "warn", text: "MAC seq 8 to 0x1234, 40 B: no ACK, 4 attempts, 1 busy, 4000 µs" });
    expect(words(rec({ kind: id("TX"), detail: 3, seq: 9, src: 1, peer: 2 })).text).toBe("sent seq 9 of 0x0001 to 0x0002: held for a sleepy child");
  });

  test("a ZCL command by the names of its cluster and command", () => {
    expect(words(rec({ kind: id("ZCL"), detail: 1, seq: 1, src: 0, peer: 0x0006, aux: 0x01 })).text).toBe("On/Off: On from 0x0000 (coordinator) to endpoint 1");
    expect(words(rec({ kind: id("ZCL"), detail: 0x00, seq: 1, src: 0, peer: 0x0000, aux: 0x00 })).text).toMatch(/^Basic: Read Attributes from/);
  });

  test("NV records by name, durations from ticks of 16 MHz, the light and OTA", () => {
    expect(words(rec({ kind: id("NV_PAIR"), detail: 2, seq: 16, src: 13 })).text).toBe("NV records Counters and Boot written, 13 B");
    expect(words(rec({ kind: id("FLASH"), detail: 1, peer: 0xf5, aux: 16 * 20_500 })).text).toBe("flash erase of sector 0x00f5 took 21 ms");
    expect(words(rec({ kind: id("BLE"), detail: 0, aux: 16 * 480 })).text).toBe("radio lent to BLE for advertising, 480 µs");
    expect(words(rec({ kind: id("LIGHT"), detail: 1, seq: 254, src: 333, peer: 2 })).text).toBe("light on, level 254, 333 mireds, colour temperature");
    expect(words(rec({ kind: id("OTA_END"), detail: 0 })).level).toBe("error");
    expect(words(rec({ kind: id("OTA_PROGRESS"), detail: 40, aux: 81_920 })).text).toBe("OTA: 40 % (81920 B)");
  });

  test("an event the table does not know is still shown", () => {
    expect(words(rec({ kind: DIAG + 100, src: 1, peer: 2 }))).toMatchObject({ level: "info", text: "event 100 of the diagnostics' log (0x0001, 0x0002)" });
    expect(words(rec({ kind: 0x7f })).text).toMatch(/^event of kind 127/);
  });

  test("every event of the table can be worded with its placeholders filled", () => {
    for (const [k, e] of Object.entries(EVENTS)) {
      const w = words(rec({ kind: Number(k) }));
      expect(w.text, e.name).not.toMatch(/\{\w+\}/);
      expect(w.name).toBe(e.name);
    }
  });
});

describe("the lines of the firmware log", () => {
  test("events the ring lost before a record come first as a warning", () => {
    const e = fwEntries(record(rec({ kind: id("SCAN"), detail: 15, lost: 88 }), 10, 5000));
    expect(e.map((x) => [x.level, x.text])).toEqual([
      ["warn", "88 events lost: the ring was overwritten before the emulator read it"],
      ["debug", "beacon request on channel 15"],
    ]);
    expect(e[0]!.seq).toBeLessThan(e[1]!.seq);
    expect(fwLine(e[1]!)).toBe("     5.000 debug net    beacon request on channel 15");
  });

  const at = (level: FwEntry["level"], sub: FwEntry["sub"], text: string): FwEntry => ({ seq: 0, t: 0, level, sub, name: "X", text });

  test("filters by the least level, the subsystem and words", () => {
    const list = [at("error", "ota", "bad image"), at("warn", "nbr", "neighbour silent"), at("info", "net", "network up"), at("debug", "mac", "MAC seq 1")];
    const shown = (f: Parameters<typeof fwMatcher>[0]) => list.filter(fwMatcher(f)).map((e) => e.text);
    expect(shown(FW_DEFAULT)).toEqual(["bad image", "neighbour silent", "network up"]);
    expect(shown(FW_NO_FILTER)).toHaveLength(4);
    expect(shown({ level: "warn", sub: "", text: "" })).toEqual(["bad image", "neighbour silent"]);
    expect(shown({ level: "debug", sub: "nbr", text: "" })).toEqual(["neighbour silent"]);
    expect(shown({ level: "debug", sub: "", text: "UP" })).toEqual(["network up"]);
  });

  test("a saved log is named by the date and the emulated time", () => {
    expect(fwTextName(new Date(2026, 10, 27, 9, 5, 7), 61_999)).toBe("outglow-firmware-20261127-090507-61s.txt");
  });
});

describe("the trace build in the list of images", () => {
  const image = { id: "LILYGO_T_ZigBee-1.00", board: "LILYGO_T_ZigBee-1.00", kind: "outglow-dimm", variant: ["ble", "sense"], bin: "images/a.bin", manifest: "images/a.emu.json", size: 4, sha256: "ab" };

  test("an image names its trace build only when that is in the list", () => {
    const c = parseCatalog({
      schema: 1,
      images: [
        { ...image, trace: "LILYGO_T_ZigBee-1.00-trace" },
        { ...image, id: "LILYGO_T_ZigBee-1.00-trace", variant: ["ble", "sense", "trace"] },
        { ...image, id: "B", trace: "B-trace" },
      ],
    });
    expect(c.images.map((i) => [i.id, i.trace])).toEqual([
      ["LILYGO_T_ZigBee-1.00", "LILYGO_T_ZigBee-1.00-trace"],
      ["LILYGO_T_ZigBee-1.00-trace", null],
      ["B", null],
    ]);
  });
});
