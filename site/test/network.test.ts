import { describe, expect, test } from "vitest";

import type { CatalogImage } from "../src/emulator/catalog.ts";
import { EntryBuilder } from "../src/emulator/log/entries.ts";
import { bounds, freeSpot, imageFor, LAYOUTS, layoutOf, linksOf, nodesOf, parentOf, reachOf, rssiAt } from "../src/emulator/net/model.ts";
import { LINK_STRIDE, LINKS_LEN, NODE, NODE_KIND, NODE_STRIDE, NODES_LEN, RADIO } from "../src/emulator/protocol.ts";

const img = (id: string, board: string, variant: string[] = ["ble", "sense"]): CatalogImage => ({ id, board, kind: "", variant, bin: "", manifest: "", size: 0, sha256: "", trace: null });
const catalog = [
  img("LILYGO_T_ZigBee-1.00", "LILYGO_T_ZigBee-1.00"),
  img("LILYGO_T_ZigBee-1.00-trace", "LILYGO_T_ZigBee-1.00", ["ble", "sense", "trace"]),
  img("LILYGO_T_ZigBee-1.00-sensor", "LILYGO_T_ZigBee-1.00", ["sensor"]),
  img("ESMLFzm_w6_Dimm-4.63", "ESMLFzm_w6_Dimm-4.63"),
  img("EGLO_ZM_RGB_TW-4.60", "EGLO_ZM_RGB_TW-4.60"),
];

describe("the network's model", () => {
  test("the reach is the module's: -40 dBm at a metre, nothing below the floor, about 15 m through walls of 2 dB/m", () => {
    expect(rssiAt(0.5, 2)).toBe(RADIO.rssiAt1m);
    expect(rssiAt(10, 0)).toBeCloseTo(-65, 6);
    const r = reachOf(2);
    expect(rssiAt(r.far, 2)).toBeCloseTo(RADIO.rssiFloor, 3);
    expect(rssiAt(r.clear, 2)).toBeCloseTo(RADIO.rssiFloor + RADIO.rssiEdgeDb, 3);
    expect(r.far).toBeGreaterThan(14);
    expect(r.far).toBeLessThan(16);
    expect(reachOf(0).far).toBeGreaterThan(reachOf(4).far);
  });

  test("the tables of nodes and links read back, and a parent is found by its address", () => {
    const t = new Float64Array(NODES_LEN);
    const put = (id: number, f: Partial<Record<keyof typeof NODE, number>>) => {
      for (const [k, v] of Object.entries(f)) t[id * NODE_STRIDE + NODE[k as keyof typeof NODE]] = v;
    };
    put(0, { present: 1, kind: NODE_KIND.device, x: 9, y: 0, power: 1, joined: 1, short: 0x7a21, parent: 0, router: 1, sleep: -1 });
    put(1, { present: 1, kind: NODE_KIND.coord, power: 1, joined: 1, short: 0, parent: -1, router: 1, sleep: -1 });
    put(2, { present: 1, kind: NODE_KIND.device, x: 17, y: 1, power: 1, joined: 1, short: 0x9c04, parent: 0x7a21, router: 0, sleep: 1 });
    const n = nodesOf(t, 3);
    expect(n.map((m) => [m.short, m.router])).toEqual([[0x7a21, true], [0, true], [0x9c04, false]]);
    expect(parentOf(n, n[2]!)?.id).toBe(0);
    expect(parentOf(n, n[0]!)?.id).toBe(1);
    expect(parentOf(n, n[1]!)).toBe(null);
    const l = new Float64Array(LINKS_LEN);
    l[0] = 1;
    l.set([0, 2, -77, 66, 2, 0, 1000, 900, 5, 6], 1);
    expect(linksOf(l)).toEqual([{ a: 0, b: 2, rssi: -77, lqi: 66, reach: 2, loss: 0, heardAb: 1000, heardBa: 900, countAb: 5, countBa: 6 }]);
    expect(LINK_STRIDE).toBe(10);
  });

  test("a layout's roles take our images, a sensor the sensor, a missing board another bulb, never a trace build", () => {
    expect(layoutOf("house").nodes.map((s) => imageFor(s.role, catalog)?.id)).toEqual(["ESMLFzm_w6_Dimm-4.63", "EGLO_ZM_RGB_TW-4.60", "ESMLFzm_w6_Dimm-4.63", "LILYGO_T_ZigBee-1.00-sensor"]);
    expect(imageFor("board", catalog)?.id).toBe("LILYGO_T_ZigBee-1.00");
    expect(imageFor("sensor", catalog.slice(0, 2))).toBe(null);
    expect(layoutOf("nonsense").id).toBe("one");
    for (const l of LAYOUTS) expect(new Set(l.nodes.map((n) => n.name)).size).toBe(l.nodes.length);
  });

  test("in every ready layout but the first the sensor and the far bulbs are out of the coordinator's reach and in a bulb's", () => {
    const far = reachOf(RADIO.defaultWalls).far;
    for (const l of LAYOUTS.filter((x) => x.id !== "one")) {
      const d = (a: { x: number; y: number }, b: { x: number; y: number }) => Math.hypot(a.x - b.x, a.y - b.y);
      const out = l.nodes.filter((n) => d(n, l.coord) > far);
      expect(out.length).toBeGreaterThan(0);
      for (const n of l.nodes) expect(l.nodes.some((m) => m !== n && m.role !== "sensor" && d(m, n) < far) || d(n, l.coord) < far).toBe(true);
    }
  });

  test("a new node goes to a free place near the chosen one, and the floor drawn holds every node", () => {
    const nodes = [{ x: 0, y: 0 }, { x: 9, y: 0 }, { x: 17, y: 1 }];
    const p = freeSpot(nodes, nodes[1]!);
    expect(nodes.every((n) => Math.hypot(n.x - p.x, n.y - p.y) >= 3)).toBe(true);
    expect(Math.hypot(p.x - 9, p.y)).toBeLessThan(8);
    const b = bounds([...nodes, { x: 40, y: -20 }]);
    expect(b.x).toBeLessThan(0);
    expect(b.x + b.w).toBeGreaterThan(40);
    expect(b.y).toBeLessThan(-20);
    expect(bounds([]).w).toBeGreaterThanOrEqual(16);
  });

  test("the log names the nodes of a network by their names, by their addresses as they learn them", () => {
    const b = new EntryBuilder();
    b.names.labels.set(0, "bulb A");
    b.names.labels.set(2, "sensor");
    b.names.learn(2, 0x9c04, 0x1234n);
    b.names.learn(0, 0x7a21, null);
    expect(b.names.node(3, 1, 2)).toBe("sensor");
    expect(b.names.node(0, 0, 0)).toBe("bulb A");
    expect(b.names.short(0x9c04)).toBe("sensor");
    expect(b.names.short(0x7a21)).toBe("bulb A");
    expect(b.names.short(0x1111)).toBe("0x1111");
    const one = new EntryBuilder();
    one.names.learn(0, 0x7a21, 5n);
    expect([one.names.short(0x7a21), one.names.node(0, 0, 0)]).toEqual(["dut", "dut"]);
  });
});
