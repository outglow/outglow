// What the page shows of Bluetooth: the module's table of its central (the
// AwoX app's, emulated), what each chip advertises, the characteristics the
// central found, and its records (the link layer's PDUs, the app's events),
// read from the layouts of protocol.gen.ts; and the app's conversions of its
// sliders to the values its commands carry (docs/stock-colour.md).
import { ADV, ADV_FLAG, ADV_LEN, B, BLE_APP, BLE_APP_LEN, BLE_DIR, BLE_LAYER, BLE_OP, BLE_PDU, BLE_PDU_LEN, BLE_STATE, BLE_WHAT, CHR, CHR_LEN, NO_EVENT, NO_MESH } from "../protocol.ts";
import type { Rec } from "../records.ts";

const decoder = new TextDecoder();

const view = (b: Uint8Array): DataView => new DataView(b.buffer, b.byteOffset, b.byteLength);
const h2 = (n: number): string => `0x${n.toString(16).padStart(2, "0")}`;
const h4 = (n: number): string => `0x${n.toString(16).padStart(4, "0")}`;
const hex = (b: Uint8Array): string => [...b].map((x) => x.toString(16).padStart(2, "0")).join("");

export interface Ble {
  state: number;
  node: number;
  cpi: number;
  cpiMax: number;
  since: number;
  intervalMs: number;
  events: number;
  missed: number;
  handles: number;
  commands: number;
  notifications: number;
  statuses: number;
  status: Status | null;
  loggedIn: boolean;
  addr: bigint | null;
  rssi: number;
  pending: number;
}

export interface Status {
  t: number;
  flags: number;
  level: number;
  mireds: number;
  hue: number;
  sat: number;
  addr: number;
  product: number;
}

export function bleOf(t: Float64Array): Ble {
  const n = (k: keyof typeof B): number => t[B[k]] ?? 0;
  const at = n("statusAt");
  return {
    state: n("state"),
    node: n("node"),
    cpi: n("cpi"),
    cpiMax: n("cpiMax"),
    since: n("since"),
    intervalMs: n("intervalMs"),
    events: n("events"),
    missed: n("missed"),
    handles: n("handles"),
    commands: n("commands"),
    notifications: n("notifications"),
    statuses: n("statuses"),
    status:
      at < 0
        ? null
        : { t: at, flags: n("statusFlags"), level: n("statusLevel"), mireds: n("statusMireds"), hue: n("statusHue"), sat: n("statusSat"), addr: n("statusAddr"), product: n("statusProduct") },
    loggedIn: n("loggedIn") === 1,
    addr: n("addr") < 0 ? null : BigInt(n("addr")),
    rssi: n("rssi"),
    pending: n("pending"),
  };
}

/** A connection that holds the radio's events: from connecting until it is closed. */
export function active(state: number): boolean {
  return state === BLE_STATE.connecting || state === BLE_STATE.discovering || state === BLE_STATE.login || state === BLE_STATE.ready || state === BLE_STATE.closing;
}

export const STATE_TEXT: Record<number, string> = {
  [BLE_STATE.none]: "not connected",
  [BLE_STATE.connecting]: "scanning, then connecting",
  [BLE_STATE.discovering]: "connected, discovering the characteristics",
  [BLE_STATE.login]: "logging in to the mesh",
  [BLE_STATE.ready]: "connected and logged in",
  [BLE_STATE.closing]: "disconnecting",
  [BLE_STATE.closed]: "disconnected",
  [BLE_STATE.failed]: "failed",
};

/** A BLE address of the module (its octets as on air, the first the lowest) as one writes it. */
export function addrText(a: bigint): string {
  const s = a.toString(16).padStart(12, "0");
  return s.match(/../g)!.join(":").toUpperCase();
}

export interface Advert {
  node: number;
  flags: number;
  name: string;
  product: number;
  mesh: number | null;
  count: number;
  addr: bigint;
  t: number;
  rssi: number;
}

export function advertsOf(b: Uint8Array): Advert[] {
  const v = view(b);
  const out: Advert[] = [];
  let at = 0;
  while (at + ADV_LEN <= b.length) {
    const n = v.getUint8(at + ADV.nameLen.at);
    const mesh = v.getUint16(at + ADV.mesh.at, true);
    out.push({
      node: v.getUint8(at + ADV.node.at),
      flags: v.getUint8(at + ADV.flags.at),
      name: decoder.decode(b.subarray(at + ADV.name.at, at + ADV.name.at + n)),
      product: v.getUint16(at + ADV.product.at, true),
      mesh: mesh === NO_MESH ? null : mesh,
      count: v.getUint32(at + ADV.count.at, true),
      addr: v.getBigUint64(at + ADV.addr.at, true),
      t: v.getFloat64(at + ADV.t.at, true),
      rssi: v.getFloat64(at + ADV.rssi.at, true),
    });
    at += ADV_LEN + n;
  }
  return out;
}

export const connectable = (a: Advert): boolean => (a.flags & ADV_FLAG.connectable) !== 0;
export const connectedTo = (a: Advert): boolean => (a.flags & ADV_FLAG.connected) !== 0;

export interface Chr {
  handle: number;
  props: number;
  role: number | null;
  uuid: string;
}

/** A UUID as the module has it (little-endian, as on air), as one writes it. */
export function uuidText(le: Uint8Array): string {
  const s = [...le].reverse().map((x) => x.toString(16).padStart(2, "0")).join("");
  if (s.length !== 32) return `0x${s}`;
  return `${s.slice(0, 8)}-${s.slice(8, 12)}-${s.slice(12, 16)}-${s.slice(16, 20)}-${s.slice(20)}`;
}

export function gattOf(b: Uint8Array): Chr[] {
  const v = view(b);
  const out: Chr[] = [];
  for (let at = 0; at + CHR_LEN <= b.length; at += CHR_LEN) {
    const role = v.getUint8(at + CHR.role.at);
    const n = v.getUint8(at + CHR.uuidLen.at);
    out.push({
      handle: v.getUint16(at + CHR.handle.at, true),
      props: v.getUint8(at + CHR.props.at),
      role: role === 0 ? null : role,
      uuid: uuidText(b.subarray(at + CHR.uuid.at, at + CHR.uuid.at + n)),
    });
  }
  return out;
}

// The characteristics of the Telink mesh service ...1910 (docs/ble.md).
export const ROLE_NAMES: Record<number, string> = {
  0x11: "status and notifications (1911)",
  0x12: "commands (1912)",
  0x13: "OTA, old (1913)",
  0x14: "pairing and login (1914)",
  0x15: "OTA (1915)",
};

const PROPS: [number, string][] = [
  [0x02, "read"],
  [0x04, "write without response"],
  [0x08, "write"],
  [0x10, "notify"],
  [0x20, "indicate"],
];

export function propsText(p: number): string {
  return PROPS.filter(([b]) => p & b).map(([, n]) => n).join(", ") || h2(p);
}

/** The app's status 0x80 in words. */
export function statusText(s: Omit<Status, "t">): string {
  const parts = [s.flags & 1 ? "on" : "off", `level ${s.level}`];
  if (s.mireds !== 0xffff) parts.push(`${s.mireds} mired`);
  if (s.hue !== 0xff) parts.push(`hue ${s.hue}, saturation ${s.sat}`);
  if (s.flags & 4) parts.push("the hue turns");
  if (s.flags & 16) parts.push("candle");
  parts.push(`mesh address ${h4(s.addr)}`);
  return parts.join(", ");
}

export function statusOf(t: number, d: Uint8Array): Status {
  const u16 = (i: number): number => (d[i] ?? 0) | ((d[i + 1] ?? 0) << 8);
  return { t, flags: d[12] ?? 0, level: d[13] ?? 0, mireds: u16(14), hue: d[16] ?? 0, sat: d[17] ?? 0, addr: u16(0), product: u16(5) };
}

export interface Pdu {
  dir: number;
  layer: number;
  ch: number;
  event: number | null;
  text: string;
}

export function pduOf(r: Rec): Pdu {
  const v = view(r.body);
  const event = v.getUint32(BLE_PDU.event.at, true);
  return {
    dir: v.getUint8(BLE_PDU.dir.at),
    layer: v.getUint8(BLE_PDU.layer.at),
    ch: v.getUint8(BLE_PDU.ch.at),
    event: event === NO_EVENT ? null : event,
    text: decoder.decode(r.body.subarray(BLE_PDU_LEN)),
  };
}

export const LAYER_NAMES: Record<number, string> = {
  [BLE_LAYER.link]: "LL",
  [BLE_LAYER.att]: "ATT",
  [BLE_LAYER.l2cap]: "L2CAP",
  [BLE_LAYER.smp]: "SMP",
  [BLE_LAYER.adv]: "ADV",
};

/** A PDU of the link layer as a line of the log: the event, then what the central's transcript prints. */
export function pduText(p: Pdu): string {
  const body = p.text.replace(/^\[NESN(\d) SN(\d) MD(\d) len +(\d+)\] /, "");
  return `${p.event === null ? "" : `ev ${p.event} `}${body}`;
}

export const toBulb = (p: Pdu): boolean => p.dir === BLE_DIR.toBulb;

export interface App {
  what: number;
  op: number;
  handle: number;
  data: Uint8Array;
}

export function appOf(r: Rec): App {
  const v = view(r.body);
  return { what: v.getUint8(BLE_APP.what.at), op: v.getUint8(BLE_APP.op.at), handle: v.getUint16(BLE_APP.handle.at, true), data: r.body.slice(BLE_APP_LEN) };
}

export const OP_NAMES: Record<number, string> = {
  [BLE_OP.status]: "status request",
  [BLE_OP.off]: "Off",
  [BLE_OP.on]: "On",
  [BLE_OP.toggle]: "Toggle",
  [BLE_OP.level]: "brightness",
  [BLE_OP.mireds]: "white temperature",
  [BLE_OP.colour]: "colour",
  [BLE_OP.animate]: "colour animation",
  [BLE_OP.still]: "end of the animation",
  [BLE_OP.candle]: "candle mode on",
  [BLE_OP.steady]: "candle mode off",
};

function commandText(a: App): string {
  const name = OP_NAMES[a.op] ?? `command ${a.op}`;
  if (a.data.length < 2) return `app: ${name} (value[0] 2, 0x0a) to ${h4(a.handle)}`;
  const cluster = a.data[0]! | (a.data[1]! << 8);
  const args = a.data.subarray(2);
  const what = a.op === BLE_OP.level ? ` ${args[1]}` : a.op === BLE_OP.mireds ? ` ${args[1]! | (args[2]! << 8)} mired` : a.op === BLE_OP.colour ? ` hue ${args[1]}, saturation ${args[2]}` : "";
  return `app: ${name}${what}, ZCL tunnel ${h4(cluster)} ${hex(args)} to ${h4(a.handle)}`;
}

/** An event of the app's central as a line of the log. */
export function appText(t: number, a: App): string {
  switch (a.what) {
    case BLE_WHAT.state:
      return `central: ${decoder.decode(a.data.subarray(1))}`;
    case BLE_WHAT.login:
      return a.data[0] === 1 ? `login: the bulb answered ${hex(a.data.subarray(1))}, session key made` : `login refused: ${hex(a.data.subarray(1))}`;
    case BLE_WHAT.command:
      return commandText(a);
    case BLE_WHAT.status:
      return `status 0x80 on ${h4(a.handle)}: ${statusText(statusOf(t, a.data))}`;
    case BLE_WHAT.notify:
      return `notification on ${h4(a.handle)}: ${hex(a.data)}`;
    case BLE_WHAT.att:
      return `ATT response for ${h4(a.handle)}: ${hex(a.data)}`;
    case BLE_WHAT.error:
      return `error: ${decoder.decode(a.data)}`;
    default:
      return `BLE event ${a.what}`;
  }
}

/** From the bulb (a notification, a status, a response) or to it. */
export const fromBulb = (a: App): boolean => a.what === BLE_WHAT.status || a.what === BLE_WHAT.notify || a.what === BLE_WHAT.att || a.what === BLE_WHAT.login;

// The app's sliders, as com.awox.homecontrol converts them (docs/stock-colour.md).
export const levelOf = (percent: number): number => Math.round(2 + (Math.min(100, Math.max(0, percent)) * 252) / 100);
export const miredsOf = (percent: number): number => Math.round(153 + (Math.min(100, Math.max(0, percent)) * (454 - 153)) / 100);
export const hueOf = (deg: number): number => Math.min(254, Math.floor(((((deg % 360) + 360) % 360) * 254) / 360));
export const satOf = (percent: number): number => Math.min(254, Math.floor((Math.min(100, Math.max(0, percent)) * 254) / 100));
