// The network of the page as numbers: the tables of the module's nodes and
// links read into objects, the model of reach the module decides frames by
// (net.rs), the ready layouts and which of our images each node runs.
import { isSensor, type CatalogImage } from "../catalog.ts";
import { boardOf } from "../image.ts";
import { LINK, LINK_STRIDE, NODE, NODE_COORD, NODE_KIND, NODE_STRIDE, RADIO } from "../protocol.ts";

export interface NetNode {
  id: number;
  present: boolean;
  kind: number;
  x: number;
  y: number;
  power: boolean;
  joined: boolean;
  short: number | null;
  parent: number | null;
  /** true a router or the coordinator, false an end device, null not known yet. */
  router: boolean | null;
  sleep: number;
  sent: number;
  lastSent: number;
  resets: number;
}

export function nodesOf(t: Float64Array, count: number): NetNode[] {
  const out: NetNode[] = [];
  for (let id = 0; id < count && (id + 1) * NODE_STRIDE <= t.length; id++) {
    const o = (k: keyof typeof NODE) => t[id * NODE_STRIDE + NODE[k]] ?? 0;
    const short = o("short");
    const parent = o("parent");
    const router = o("router");
    out.push({
      id,
      present: o("present") === 1,
      kind: o("kind"),
      x: o("x"),
      y: o("y"),
      power: o("power") === 1,
      joined: o("joined") === 1,
      short: short < 0 ? null : short,
      parent: parent < 0 ? null : parent,
      router: router < 0 ? null : router === 1,
      sleep: o("sleep"),
      sent: o("sent"),
      lastSent: o("lastSent"),
      resets: o("resets"),
    });
  }
  return out;
}

export interface NetLink {
  a: number;
  b: number;
  rssi: number;
  lqi: number;
  /** 0 out of reach, 1 at its edge (frames lost), 2 in reach. */
  reach: number;
  loss: number;
  heardAb: number;
  heardBa: number;
  countAb: number;
  countBa: number;
}

export function linksOf(t: Float64Array): NetLink[] {
  const n = t[0] ?? 0;
  const out: NetLink[] = [];
  for (let k = 0; k < n; k++) {
    const o = (f: keyof typeof LINK) => t[1 + k * LINK_STRIDE + LINK[f]] ?? 0;
    out.push({
      a: o("a"),
      b: o("b"),
      rssi: o("rssi"),
      lqi: o("lqi"),
      reach: o("reach"),
      loss: o("loss"),
      heardAb: o("heardAb"),
      heardBa: o("heardBa"),
      countAb: o("countAb"),
      countBa: o("countBa"),
    });
  }
  return out;
}

/** The module's RSSI d metres away (net.rs rssi_at). */
export function rssiAt(d: number, walls: number): number {
  const m = Math.max(d, 1);
  return RADIO.rssiAt1m - 10 * RADIO.pathExponent * Math.log10(m) - walls * (m - 1);
}

function distanceAt(rssi: number, walls: number): number {
  let lo = 1;
  let hi = 10_000;
  for (let i = 0; i < 60; i++) {
    const mid = (lo + hi) / 2;
    if (rssiAt(mid, walls) > rssi) lo = mid;
    else hi = mid;
  }
  return lo;
}

/** How far a node is heard at all, and how far without losing frames. */
export function reachOf(walls: number): { far: number; clear: number } {
  return { far: distanceAt(RADIO.rssiFloor, walls), clear: distanceAt(RADIO.rssiFloor + RADIO.rssiEdgeDb, walls) };
}

/** The node whose address is n's parent. */
export function parentOf(nodes: readonly NetNode[], n: NetNode): NetNode | null {
  if (n.parent === null || !n.joined) return null;
  return nodes.find((m) => m.present && m.id !== n.id && (m.short === n.parent || (n.parent === 0 && m.id === NODE_COORD))) ?? null;
}

/** When either of two nodes last heard the other, -1 never. */
export const lastHeard = (l: NetLink): number => Math.max(l.heardAb, l.heardBa);

export function kindName(kind: number): string {
  switch (kind) {
    case NODE_KIND.coord:
      return "coordinator";
    case NODE_KIND.router:
      return "scripted router";
    case NODE_KIND.endDevice:
      return "scripted end device";
    case NODE_KIND.sleepy:
      return "scripted sleepy end device";
    default:
      return "emulated chip";
  }
}

export type Role = "main" | "bulb" | "colour" | "white" | "board" | "sensor" | "router" | "endDevice" | "sleepy";

export interface Spec {
  role: Role;
  name: string;
  x: number;
  y: number;
}

export interface Layout {
  id: string;
  title: string;
  note: string;
  coord: { x: number; y: number };
  /** The first is node 0, the chip the page starts with. */
  nodes: Spec[];
}

export const LAYOUTS: readonly Layout[] = [
  {
    id: "one",
    title: "One device and the coordinator",
    note: "The image chosen above, a few metres from the coordinator.",
    coord: { x: 0, y: 0 },
    nodes: [{ role: "main", name: "dut", x: 3, y: 0 }],
  },
  {
    id: "house",
    title: "Three bulbs and the battery sensor",
    note: "Bulb C, further than the coordinator reaches, joins through a nearer bulb; the sensor, out of the coordinator's reach too, takes a bulb for its parent.",
    coord: { x: 0, y: 0 },
    nodes: [
      { role: "bulb", name: "bulb A", x: 10, y: 0 },
      { role: "colour", name: "bulb B", x: 8, y: -7 },
      { role: "white", name: "bulb C", x: 18, y: -6 },
      { role: "sensor", name: "sensor", x: 17, y: 2 },
    ],
  },
  {
    id: "chain",
    title: "A chain of three bulbs",
    note: "Each bulb hears only its neighbours: the last joins through the two before it.",
    coord: { x: 0, y: 0 },
    nodes: [
      { role: "bulb", name: "bulb A", x: 9, y: 0 },
      { role: "colour", name: "bulb B", x: 19, y: 0 },
      { role: "white", name: "bulb C", x: 29, y: 0 },
    ],
  },
  {
    id: "sensor",
    title: "A bulb as the sensor's parent",
    note: "The sensor is out of the coordinator's reach and joins through the bulb, which holds its frames until it polls.",
    coord: { x: 0, y: 0 },
    nodes: [
      { role: "bulb", name: "bulb A", x: 9, y: 0 },
      { role: "sensor", name: "sensor", x: 17, y: 1 },
    ],
  },
];

export function layoutOf(id: string | null | undefined): Layout {
  return LAYOUTS.find((l) => l.id === id) ?? LAYOUTS[0]!;
}

const notTrace = (i: CatalogImage) => !i.variant.includes("trace");
const isBulb = (i: CatalogImage) => notTrace(i) && !isSensor(i.variant) && boardOf(i.board)?.devboard === null;
const BOARD_OF: Partial<Record<Role, string>> = { bulb: "ESMLFzm_w6_Dimm-4.63", colour: "EGLO_ZM_RGB_TW-4.60", white: "EGLO_ZM_TW-4.60" };

/** Which of our images a node of a role runs: the board named for it, or another bulb, or any image but a sensor. */
export function imageFor(role: Role, images: readonly CatalogImage[]): CatalogImage | null {
  if (role === "sensor") return images.find((i) => notTrace(i) && isSensor(i.variant)) ?? null;
  const named = BOARD_OF[role];
  const board = (i: CatalogImage) => notTrace(i) && !isSensor(i.variant) && !!boardOf(i.board)?.devboard;
  if (role === "board") return images.find(board) ?? images.find(isBulb) ?? null;
  return images.find((i) => isBulb(i) && i.board === named) ?? images.find((i) => isBulb(i) && i.board === BOARD_OF.bulb) ?? images.find(isBulb) ?? images.find(board) ?? null;
}

/** A free place a few metres from `near`, away from every node. */
export function freeSpot(nodes: readonly { x: number; y: number }[], near: { x: number; y: number }): { x: number; y: number } {
  for (let r = 4; r < 40; r += 2) {
    for (let k = 0; k < 12; k++) {
      const a = (k / 12) * 2 * Math.PI - Math.PI / 4;
      const p = { x: Math.round(near.x + r * Math.cos(a)), y: Math.round(near.y + r * Math.sin(a)) };
      if (nodes.every((n) => Math.hypot(n.x - p.x, n.y - p.y) >= 3)) return p;
    }
  }
  return { x: near.x + 4, y: near.y };
}

/** The part of the floor to draw: every node with room around, at least 16 by 10 m. */
export function bounds(nodes: readonly { x: number; y: number }[]): { x: number; y: number; w: number; h: number } {
  const xs = nodes.map((n) => n.x);
  const ys = nodes.map((n) => n.y);
  let x0 = Math.min(0, ...xs) - 4;
  let x1 = Math.max(0, ...xs) + 4;
  let y0 = Math.min(0, ...ys) - 4;
  let y1 = Math.max(0, ...ys) + 4;
  const grow = (lo: number, hi: number, min: number): [number, number] => (hi - lo >= min ? [lo, hi] : [lo - (min - (hi - lo)) / 2, hi + (min - (hi - lo)) / 2]);
  [x0, x1] = grow(x0, x1, 16);
  [y0, y1] = grow(y0, y1, 10);
  return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
}
