// What the ZCL panel says and reads: the device's replies as the module
// records them (ZCL with its header taken apart, ZDO whole), the commands of
// On/Off, Level, Color Control, Scenes, Groups and Identify as payloads, the
// known attributes of each cluster and their values in words.
import { ZCL, type Slot } from "../protocol.gen.ts";

export interface Reply {
  t: number;
  src: number;
  srcEp: number;
  dstEp: number;
  cluster: number;
  profile: number;
  fc: number;
  seq: number;
  cmd: number;
  mfg: number;
  payload: Uint8Array;
}

function num(v: DataView, s: Slot): number {
  return s.ty === "u8" ? v.getUint8(s.at) : v.getUint16(s.at, true);
}

export function replyOf(t: number, body: Uint8Array): Reply {
  const v = new DataView(body.buffer, body.byteOffset, body.byteLength);
  return {
    t,
    src: num(v, ZCL.src),
    srcEp: num(v, ZCL.srcEp),
    dstEp: num(v, ZCL.dstEp),
    cluster: num(v, ZCL.cluster),
    profile: num(v, ZCL.profile),
    fc: num(v, ZCL.fc),
    seq: num(v, ZCL.seq),
    cmd: num(v, ZCL.cmd),
    mfg: num(v, ZCL.mfg),
    payload: body.slice(ZCL.payload.at),
  };
}

export const isZdo = (r: Reply): boolean => r.profile === 0;
export const isGeneral = (r: Reply): boolean => (r.fc & 3) === 0;

export const CLUSTERS: Record<number, string> = {
  0x0000: "Basic",
  0x0001: "Power Configuration",
  0x0003: "Identify",
  0x0004: "Groups",
  0x0005: "Scenes",
  0x0006: "On/Off",
  0x0008: "Level Control",
  0x0019: "OTA Upgrade",
  0x0300: "Color Control",
  0x0402: "Temperature Measurement",
  0x0406: "Occupancy Sensing",
  0x1000: "Touchlink",
};

export const clusterName = (c: number): string => CLUSTERS[c] ?? `cluster 0x${c.toString(16).padStart(4, "0")}`;

export interface Attr {
  id: number;
  name: string;
}

export const ATTRS: Record<number, Attr[]> = {
  0x0000: [
    { id: 0x0000, name: "ZCLVersion" },
    { id: 0x0004, name: "ManufacturerName" },
    { id: 0x0005, name: "ModelIdentifier" },
    { id: 0x0007, name: "PowerSource" },
    { id: 0x4000, name: "SWBuildID" },
  ],
  0x0001: [
    { id: 0x0020, name: "BatteryVoltage" },
    { id: 0x0021, name: "BatteryPercentageRemaining" },
    { id: 0x0031, name: "BatterySize" },
    { id: 0x0033, name: "BatteryQuantity" },
    { id: 0x0034, name: "BatteryRatedVoltage" },
    { id: 0x0035, name: "BatteryAlarmMask" },
    { id: 0x003e, name: "BatteryAlarmState" },
  ],
  0x0003: [{ id: 0x0000, name: "IdentifyTime" }],
  0x0004: [{ id: 0x0000, name: "NameSupport" }],
  0x0005: [
    { id: 0x0000, name: "SceneCount" },
    { id: 0x0001, name: "CurrentScene" },
    { id: 0x0002, name: "CurrentGroup" },
    { id: 0x0003, name: "SceneValid" },
  ],
  0x0006: [
    { id: 0x0000, name: "OnOff" },
    { id: 0x4003, name: "StartUpOnOff" },
  ],
  0x0008: [
    { id: 0x0000, name: "CurrentLevel" },
    { id: 0x0011, name: "OnLevel" },
    { id: 0x4000, name: "StartUpCurrentLevel" },
  ],
  0x0300: [
    { id: 0x0000, name: "CurrentHue" },
    { id: 0x0001, name: "CurrentSaturation" },
    { id: 0x0003, name: "CurrentX" },
    { id: 0x0004, name: "CurrentY" },
    { id: 0x0007, name: "ColorTemperatureMireds" },
    { id: 0x0008, name: "ColorMode" },
    { id: 0x4001, name: "EnhancedColorMode" },
    { id: 0x400a, name: "ColorCapabilities" },
    { id: 0x400b, name: "ColorTempPhysicalMinMireds" },
    { id: 0x400c, name: "ColorTempPhysicalMaxMireds" },
  ],
  0x0402: [
    { id: 0x0000, name: "MeasuredValue" },
    { id: 0x0001, name: "MinMeasuredValue" },
    { id: 0x0002, name: "MaxMeasuredValue" },
    { id: 0x0003, name: "Tolerance" },
  ],
};

export const attrName = (cluster: number, id: number): string =>
  ATTRS[cluster]?.find((a) => a.id === id)?.name ?? `0x${id.toString(16).padStart(4, "0")}`;

export const STATUS: Record<number, string> = {
  0x00: "SUCCESS",
  0x01: "FAILURE",
  0x7e: "NOT_AUTHORIZED",
  0x80: "MALFORMED_COMMAND",
  0x81: "UNSUP_COMMAND",
  0x82: "UNSUP_GENERAL_COMMAND",
  0x84: "UNSUP_MANUF_CLUSTER_COMMAND",
  0x85: "INVALID_FIELD",
  0x86: "UNSUPPORTED_ATTRIBUTE",
  0x87: "INVALID_VALUE",
  0x88: "READ_ONLY",
  0x89: "INSUFFICIENT_SPACE",
  0x8a: "DUPLICATE_EXISTS",
  0x8b: "NOT_FOUND",
  0xc3: "UNSUPPORTED_CLUSTER",
};

export const statusName = (s: number): string => STATUS[s] ?? `status 0x${s.toString(16).padStart(2, "0")}`;

export type Value = number | boolean | string | null;

export interface Read {
  id: number;
  status: number;
  type: number;
  value: Value;
}

const FIXED: Record<number, number> = {
  0x08: 1, 0x09: 2, 0x0a: 3, 0x0b: 4, 0x10: 1, 0x18: 1, 0x19: 2, 0x1a: 3, 0x1b: 4,
  0x20: 1, 0x21: 2, 0x22: 3, 0x23: 4, 0x24: 5, 0x25: 6, 0x26: 7, 0x27: 8,
  0x28: 1, 0x29: 2, 0x2a: 3, 0x2b: 4, 0x30: 1, 0x31: 2, 0xe8: 2, 0xe9: 2, 0xea: 4, 0xf0: 8, 0xf1: 16,
};

// One attribute's value of a ZCL data type at `at`; its length.
export function readValue(type: number, b: Uint8Array, at: number): [Value, number] {
  if (type === 0x41 || type === 0x42) {
    const n = b[at] ?? 0;
    const s = b.subarray(at + 1, at + 1 + (n === 0xff ? 0 : n));
    return [type === 0x42 ? new TextDecoder().decode(s) : [...s].map((x) => x.toString(16).padStart(2, "0")).join(""), 1 + (n === 0xff ? 0 : n)];
  }
  const n = FIXED[type];
  if (n === undefined) return [null, b.length - at];
  let v = 0;
  for (let i = n - 1; i >= 0; i--) v = v * 256 + (b[at + i] ?? 0);
  if (type === 0x10) return [v !== 0, n];
  if (type >= 0x28 && type <= 0x2b && v >= 2 ** (8 * n - 1)) v -= 2 ** (8 * n);
  return [v, n];
}

// The records of a Report Attributes command: attribute, type, value.
export function reportAttributes(p: Uint8Array): Read[] {
  const out: Read[] = [];
  let at = 0;
  while (at + 3 <= p.length) {
    const id = (p[at] ?? 0) | ((p[at + 1] ?? 0) << 8);
    const type = p[at + 2] ?? 0;
    const [value, n] = readValue(type, p, at + 3);
    at += 3 + n;
    out.push({ id, status: 0, type, value });
  }
  return out;
}

// The capability octet of a Device_annce (ZDO 0x0013 after its sequence
// number: address, IEEE address, capability); bit 3 is "receiver on when idle".
export function announceCapability(p: Uint8Array): number | null {
  return p.length >= 12 ? (p[11] ?? 0) : null;
}

export const RX_ON_WHEN_IDLE = 0x08;

// The records of a Read Attributes Response.
export function readAttributesResponse(p: Uint8Array): Read[] {
  const out: Read[] = [];
  let at = 0;
  while (at + 3 <= p.length) {
    const id = (p[at] ?? 0) | ((p[at + 1] ?? 0) << 8);
    const status = p[at + 2] ?? 0;
    at += 3;
    if (status !== 0) {
      out.push({ id, status, type: 0, value: null });
      continue;
    }
    const type = p[at] ?? 0;
    const [value, n] = readValue(type, p, at + 1);
    at += 1 + n;
    out.push({ id, status, type, value });
  }
  return out;
}

export interface SimpleDescriptor {
  status: number;
  ep: number;
  profile: number;
  device: number;
  inputs: number[];
  outputs: number[];
}

const u16 = (b: Uint8Array, at: number): number => (b[at] ?? 0) | ((b[at + 1] ?? 0) << 8);

// Active_EP_rsp (0x8005) after its sequence number: status, address, endpoints.
export function activeEndpoints(p: Uint8Array): number[] | null {
  if (p[1] !== 0) return null;
  const n = p[4] ?? 0;
  return [...p.subarray(5, 5 + n)];
}

// Simple_Desc_rsp (0x8004) after its sequence number.
export function simpleDescriptor(p: Uint8Array): SimpleDescriptor | null {
  if (p[1] !== 0 || p.length < 13) return null;
  const d = 5;
  const nin = p[d + 6] ?? 0;
  const inputs = Array.from({ length: nin }, (_, k) => u16(p, d + 7 + 2 * k));
  const nout = p[d + 7 + 2 * nin] ?? 0;
  const outputs = Array.from({ length: nout }, (_, k) => u16(p, d + 8 + 2 * nin + 2 * k));
  return { status: 0, ep: p[d] ?? 0, profile: u16(p, d + 1), device: u16(p, d + 3), inputs, outputs };
}

const le16 = (v: number): number[] => [v & 0xff, (v >> 8) & 0xff];

// The commands the panel sends, as cluster, command and payload; times in
// tenths of a second as ZCL counts them.
export interface Cmd {
  cluster: number;
  cmd: number;
  payload: number[];
  general?: boolean;
  name: string;
}

export const cmds = {
  on: (): Cmd => ({ cluster: 0x0006, cmd: 0x01, payload: [], name: "On" }),
  off: (): Cmd => ({ cluster: 0x0006, cmd: 0x00, payload: [], name: "Off" }),
  toggle: (): Cmd => ({ cluster: 0x0006, cmd: 0x02, payload: [], name: "Toggle" }),
  offWithEffect: (): Cmd => ({ cluster: 0x0006, cmd: 0x40, payload: [0, 0], name: "Off with effect (delayed all off, fade)" }),
  level: (level: number, tenths: number): Cmd => ({ cluster: 0x0008, cmd: 0x04, payload: [level, ...le16(tenths)], name: `Move to Level (with On/Off) ${level}` }),
  hueSat: (hue: number, sat: number, tenths: number): Cmd => ({ cluster: 0x0300, cmd: 0x06, payload: [hue, sat, ...le16(tenths)], name: `Move to Hue and Saturation ${hue}, ${sat}` }),
  xy: (x: number, y: number, tenths: number): Cmd => {
    const [cx, cy] = [Math.round(x * 65536), Math.round(y * 65536)].map((v) => Math.min(0xfeff, Math.max(0, v))) as [number, number];
    return { cluster: 0x0300, cmd: 0x07, payload: [...le16(cx), ...le16(cy), ...le16(tenths)], name: `Move to Color x ${x.toFixed(3)}, y ${y.toFixed(3)}` };
  },
  ct: (mireds: number, tenths: number): Cmd => ({ cluster: 0x0300, cmd: 0x0a, payload: [...le16(mireds), ...le16(tenths)], name: `Move to Color Temperature ${mireds} mireds` }),
  storeScene: (group: number, scene: number): Cmd => ({ cluster: 0x0005, cmd: 0x04, payload: [...le16(group), scene], name: `Store Scene ${scene} of group 0x${group.toString(16).padStart(4, "0")}` }),
  recallScene: (group: number, scene: number): Cmd => ({ cluster: 0x0005, cmd: 0x05, payload: [...le16(group), scene], name: `Recall Scene ${scene} of group 0x${group.toString(16).padStart(4, "0")}` }),
  addGroup: (group: number): Cmd => ({ cluster: 0x0004, cmd: 0x00, payload: [...le16(group), 0], name: `Add Group 0x${group.toString(16).padStart(4, "0")}` }),
  removeGroup: (group: number): Cmd => ({ cluster: 0x0004, cmd: 0x03, payload: le16(group), name: `Remove Group 0x${group.toString(16).padStart(4, "0")}` }),
  identify: (seconds: number): Cmd => ({ cluster: 0x0003, cmd: 0x00, payload: le16(seconds), name: `Identify ${seconds} s` }),
  read: (cluster: number, attrs: number[]): Cmd => ({
    cluster,
    cmd: 0x00,
    payload: attrs.flatMap(le16),
    general: true,
    name: `Read Attributes ${clusterName(cluster)} ${attrs.map((a) => attrName(cluster, a)).join(", ")}`,
  }),
};

const GENERAL: Record<number, string> = { 0x01: "Read Attributes Response", 0x04: "Write Attributes Response", 0x07: "Configure Reporting Response", 0x0a: "Report Attributes", 0x0b: "Default Response" };

const SPECIFIC: Record<number, Record<number, string>> = {
  0x0004: { 0x00: "Add Group Response", 0x01: "View Group Response", 0x02: "Get Group Membership Response", 0x03: "Remove Group Response" },
  0x0005: { 0x00: "Add Scene Response", 0x01: "View Scene Response", 0x02: "Remove Scene Response", 0x03: "Remove All Scenes Response", 0x04: "Store Scene Response", 0x06: "Get Scene Membership Response" },
};

// A measured temperature in hundredths of a degree, 0x8000 for none (ZCL 4.4.2.2.1).
export function celsius(v: number): string {
  return v === -0x8000 ? "unknown" : `${(v / 100).toFixed(2)} °C`;
}

// A battery's voltage in units of 100 mV and its percentage remaining in half
// percent, 0xff for none (ZCL 3.3.2.2.3.1, 3.3.2.2.3.2); null for the other
// attributes.
export function battery(id: number, v: number): string | null {
  if ((id === 0x0020 || id === 0x0021 || id === 0x0034) && v === 0xff) return "unknown";
  if (id === 0x0020 || id === 0x0034) return `${(v / 10).toFixed(1)} V`;
  if (id === 0x0021) return `${v / 2} %`;
  return null;
}

export const fmtValue = (cluster: number, r: Read): string => {
  if (r.status !== 0) return statusName(r.status);
  const v = r.value;
  if (typeof v === "number" && cluster === 0x0001 && battery(r.id, v) !== null) return battery(r.id, v)!;
  if (typeof v === "number" && cluster === 0x0402 && r.id <= 0x0002) return celsius(v);
  if (typeof v === "number" && cluster === 0x0402 && r.id === 0x0003) return `±${(v / 100).toFixed(2)} °C`;
  if (typeof v === "number" && cluster === 0x0300 && (r.id === 0x0007 || r.id === 0x400b || r.id === 0x400c) && v > 0) return `${v} (${Math.round(1e6 / v)} K)`;
  if (typeof v === "number" && (r.type === 0x18 || r.type === 0x19)) return `0x${v.toString(16)}`;
  return typeof v === "string" ? JSON.stringify(v) : String(v);
};

// A reply in words, for the panel and the log.
export function describeReply(r: Reply): string {
  if (isZdo(r)) {
    if (r.cluster === 0x8005) return `Active Endpoints: ${activeEndpoints(r.payload)?.join(", ") ?? "error"}`;
    if (r.cluster === 0x8004) {
      const d = simpleDescriptor(r.payload);
      return d ? `Simple Descriptor of endpoint ${d.ep}: in ${d.inputs.map(clusterName).join(", ")}` : "Simple Descriptor: error";
    }
    return `ZDO 0x${r.cluster.toString(16).padStart(4, "0")}`;
  }
  const where = clusterName(r.cluster);
  if (isGeneral(r)) {
    if (r.cmd === 0x01) return `${where}: ${readAttributesResponse(r.payload).map((a) => `${attrName(r.cluster, a.id)} = ${fmtValue(r.cluster, a)}`).join(", ")}`;
    if (r.cmd === 0x0a) return `${where}: Report Attributes: ${reportAttributes(r.payload).map((a) => `${attrName(r.cluster, a.id)} = ${fmtValue(r.cluster, a)}`).join(", ")}`;
    if (r.cmd === 0x0b) return `${where}: Default Response to command 0x${(r.payload[0] ?? 0).toString(16).padStart(2, "0")}: ${statusName(r.payload[1] ?? 0)}`;
    return `${where}: ${GENERAL[r.cmd] ?? `general command 0x${r.cmd.toString(16)}`}`;
  }
  const name = SPECIFIC[r.cluster]?.[r.cmd] ?? `command 0x${r.cmd.toString(16).padStart(2, "0")}`;
  return `${where}: ${name}${r.payload.length ? `: ${statusName(r.payload[0] ?? 0)}` : ""}`;
}
