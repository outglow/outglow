// The log's entries: a radio frame with its decoded layers (and the ZCL
// attributes the module read from it) or an event of the world, in the words
// of a small sniffer: when, on which channel, who to whom, the top layer and
// what it says. The names come from names.gen.ts, generated from the module.
import { CAUSE, FLAG, KIND, LAYER, WHO, ATTR_NONE } from "../protocol.ts";
import { APS_CMD, CLUSTER, MAC_CMD, NWK_CMD, TO_CLIENT, TO_SERVER, ZCL_ATTR, ZCL_GENERAL, ZCL_SPECIFIC, ZCL_STATUS, ZCL_TYPE, ZDO, GLOBAL } from "../names.gen.ts";
import { frameOf, joinedOf, layersOf, startOf, textOf, attrsOf, type Batch, type Frame, type Layers, type Rec, type Start, type ZclAttr, type ZclRecord } from "../records.ts";
import { appOf, appText, fromBulb, pduOf, pduText, toBulb } from "../ble/model.ts";

// BLE is a channel of its own: the PDUs of the page's central with a chip and
// the app's events over them, beside the 802.15.4 frames.
export type Layer = "MAC" | "NWK" | "APS" | "ZDO" | "ZCL" | "BLE" | "event";
export const LAYERS: readonly Layer[] = ["MAC", "NWK", "APS", "ZDO", "ZCL", "BLE", "event"];

export interface Entry {
  /** The record's sequence number: the order of records with the same time. */
  seq: number;
  t: number;
  kind: number;
  ch: number | null;
  from: string;
  to: string;
  layer: Layer;
  /** The ZCL cluster, null for anything else. */
  cluster: number | null;
  ack: boolean;
  linkStatus: boolean;
  text: string;
  frame?: Frame;
  layers?: Layers;
  zcl?: ZclRecord;
}

export const CAUSE_NAMES: Record<number, string> = {
  [CAUSE.powerOn]: "power-on",
  [CAUSE.resetb]: "RESETB",
  [CAUSE.watchdog]: "watchdog",
  [CAUSE.software]: "software reset",
};

/** A start of the chip: what started it and the power-on counter it left. */
export function startText(s: Start): string {
  const why = CAUSE_NAMES[s.cause] ?? `cause ${s.cause}`;
  return `${s.resets ? `restart #${s.resets}` : "start"}: ${why}${s.counter === null ? "" : `, power-on counter ${s.counter}`}`;
}

export const h2 = (n: number): string => `0x${n.toString(16).padStart(2, "0")}`;
export const h4 = (n: number): string => `0x${n.toString(16).padStart(4, "0")}`;
export const hex = (b: Uint8Array, sep = ""): string => [...b].map((x) => x.toString(16).padStart(2, "0")).join(sep);

export function clusterName(c: number): string {
  return CLUSTER[c] ?? h4(c);
}

export function attrName(cluster: number, attr: number): string {
  return ZCL_ATTR[cluster * 65536 + attr] ?? ZCL_ATTR[GLOBAL * 65536 + attr] ?? h4(attr);
}

export function commandName(cluster: number, fc: number, cmd: number): string {
  if ((fc & 3) !== 1) return ZCL_GENERAL[cmd] ?? `general command ${h2(cmd)}`;
  const dir = fc & 8 ? TO_CLIENT : TO_SERVER;
  return ZCL_SPECIFIC[cluster * 512 + dir * 256 + cmd] ?? `command ${h2(cmd)}`;
}

export function statusName(s: number): string {
  return ZCL_STATUS[s] ?? h2(s);
}

function le(b: Uint8Array): bigint {
  let v = 0n;
  for (let i = b.length - 1; i >= 0; i--) v = (v << 8n) | BigInt(b[i] ?? 0);
  return v;
}

/** A ZCL value as on air, in words by its type. */
export function valueText(type: number, b: Uint8Array): string {
  if (type === 0x10) return b[0] === 1 ? "true" : b[0] === 0 ? "false" : h2(b[0] ?? 0);
  if (type === 0x41 || type === 0x42) {
    const n = b[0] ?? 0;
    if (n === 0xff) return "(invalid)";
    const s = b.subarray(1, 1 + n);
    return type === 0x42 ? JSON.stringify(new TextDecoder().decode(s)) : `0x${hex(s)}`;
  }
  if (type >= 0x20 && type <= 0x27) return le(b).toString();
  if (type >= 0x28 && type <= 0x2f) {
    const v = le(b), bits = BigInt(b.length * 8);
    return (v >= 1n << (bits - 1n) ? v - (1n << bits) : v).toString();
  }
  if (type === 0x30 || type === 0x31) return `${le(b)}`;
  if (type === 0x39 && b.length === 4) return String(Number(new DataView(b.buffer, b.byteOffset, 4).getFloat32(0, true).toPrecision(7)));
  if (type === 0xf0 && b.length === 8) return [...b].reverse().map((x) => x.toString(16).padStart(2, "0")).join(":");
  if (b.length && b.length <= 8 && ((type >= 0x08 && type <= 0x1f) || type === 0xe8 || type === 0xe9)) return `0x${le(b).toString(16).padStart(b.length * 2, "0")}`;
  return b.length ? `0x${hex(b)}` : "";
}

export function typeName(t: number): string {
  return ZCL_TYPE[t] ?? h2(t);
}

const u16 = (b: Uint8Array, at: number): number => (b[at] ?? 0) | ((b[at + 1] ?? 0) << 8);

/** The value of one attribute of a general command, in words, without its name. */
export function attrValue(cmd: number, a: ZclAttr): string {
  if (a.status !== ATTR_NONE && a.status !== 0) return statusName(a.status);
  if (cmd === 0x06) {
    if (a.dir === 1) return `received, timeout ${u16(a.value, 0)} s`;
    const change = a.value.length > 4 ? `, change ${valueText(a.type, a.value.subarray(4))}` : "";
    return `${typeName(a.type)} every ${u16(a.value, 0)}..${u16(a.value, 2)} s${change}`;
  }
  if (cmd === 0x0d) return typeName(a.type);
  if (a.type === ATTR_NONE) return "";
  return valueText(a.type, a.value);
}

/** One attribute of a general command, in words. */
export function attrText(cluster: number, cmd: number, a: ZclAttr): string {
  const v = attrValue(cmd, a);
  if (!v) return attrName(cluster, a.attr);
  const plain = (a.status === ATTR_NONE || a.status === 0) && cmd !== 0x06 && cmd !== 0x0d;
  // a measured temperature in hundredths of a degree, 0x8000 for none
  const celsius = plain && cluster === 0x0402 && a.attr <= 0x0002 && a.type === 0x29 && v !== "-32768" ? ` (${(Number(v) / 100).toFixed(2)} °C)` : "";
  // a battery's voltage in units of 100 mV, its percentage remaining in half percent, 0xff for none
  const n = Number(v);
  const cell = plain && cluster === 0x0001 && a.type === 0x20 && n !== 0xff ? (a.attr === 0x0020 ? ` (${(n / 10).toFixed(1)} V)` : a.attr === 0x0021 ? ` (${n / 2} %)` : "") : "";
  return `${attrName(cluster, a.attr)}${plain ? " =" : ":"} ${v}${celsius}${cell}`;
}

const ARGS: Record<number, (p: Uint8Array) => string> = {
  // Level Control: Move To Level (with On/Off)
  [0x0008 * 512 + 0x00]: (p) => `level ${p[0]}, ${u16(p, 1) / 10} s`,
  [0x0008 * 512 + 0x04]: (p) => `level ${p[0]}, ${u16(p, 1) / 10} s`,
  // Color Control: Move To Color Temperature
  [0x0300 * 512 + 0x0a]: (p) => `${u16(p, 0)} mired, ${u16(p, 2) / 10} s`,
  // Groups: Add Group, Scenes: Recall Scene
  [0x0004 * 512 + 0x00]: (p) => `group ${h4(u16(p, 0))}`,
  [0x0005 * 512 + 0x05]: (p) => `group ${h4(u16(p, 0))}, scene ${p[2]}`,
  [0x0003 * 512 + 0x00]: (p) => `${u16(p, 0)} s`,
};

function zclText(l: Layers, z: ZclRecord | undefined): string {
  const cluster = l.apsCluster;
  const cmd = commandName(cluster, l.zclFc, l.zclCmd);
  const head = `${clusterName(cluster)}: ${cmd}`;
  if ((l.zclFc & 3) === 1) {
    const dir = l.zclFc & 8 ? TO_CLIENT : TO_SERVER;
    const args = dir === TO_SERVER && l.payload.length ? ARGS[cluster * 512 + l.zclCmd]?.(l.payload) : undefined;
    return args ? `${head} (${args})` : l.payload.length ? `${head} ${hex(l.payload)}` : head;
  }
  if (!z) return l.payload.length ? `${head} ${hex(l.payload)}` : head;
  if (l.zclCmd === 0x0b) {
    const of = ZCL_SPECIFIC[cluster * 512 + (l.zclFc & 8 ? TO_SERVER : TO_CLIENT) * 256 + z.ofCmd] ?? ZCL_GENERAL[z.ofCmd] ?? h2(z.ofCmd);
    return `${clusterName(cluster)}: Default Response to ${of}: ${statusName(z.status)}`;
  }
  const parts = z.attrs.map((a) => attrText(cluster, l.zclCmd, a));
  if (!z.attrs.length && z.status === 0) parts.push("all SUCCESS");
  if (z.truncated) parts.push("…(not decoded further)");
  return parts.length ? `${head}: ${parts.join(", ")}` : head;
}

export class Names {
  dut: number | null = null;
  dutExt: bigint | null = null;
  /** The names of the nodes of a network, by their number; none for one device and the coordinator. */
  readonly labels = new Map<number, string>();
  private readonly shorts = new Map<number, string>();
  private readonly exts = new Map<bigint, string>();

  node(who: number, index: number, node?: number): string {
    const label = node === undefined ? undefined : this.labels.get(node);
    if (label) return label;
    const name = Object.entries(WHO).find(([, v]) => v === who)?.[0] ?? `node${who}`;
    return who === WHO.dut || who === WHO.coord ? name : `${name}${index}`;
  }

  /** What a node's frame or join tells of its addresses. */
  learn(node: number, short: number | null, ext: bigint | null): void {
    const label = this.labels.get(node);
    if (label === undefined) {
      if (node !== 0) return;
      if (short !== null) this.dut = short;
      if (ext !== null) this.dutExt = ext;
      return;
    }
    if (short !== null) this.shorts.set(short, label);
    if (ext !== null) this.exts.set(ext, label);
  }

  short(a: number): string {
    if (a === 0xffff) return "broadcast";
    if (a === 0xfffd) return "rx-on";
    if (a === 0xfffc) return "routers";
    if (a === 0x0000) return "coord";
    if (a === this.dut) return "dut";
    return this.shorts.get(a) ?? h4(a);
  }

  dest(l: Layers): string {
    if (!(l.layers & LAYER.mac)) return "?";
    if (l.macDstMode === 2) return this.short(Number(l.macDst));
    if (l.macDstMode === 3) return l.macDst === this.dutExt ? "dut" : (this.exts.get(l.macDst) ?? l.macDst.toString(16).padStart(16, "0"));
    return "–";
  }
}

export function layerOf(l: Layers): Layer {
  if (l.layers & LAYER.zcl) return "ZCL";
  if (l.layers & LAYER.aps) return l.apsProfile === 0 && l.apsType === 0 ? "ZDO" : "APS";
  if (l.layers & LAYER.nwk) return "NWK";
  return "MAC";
}

export function describe(f: Frame, l: Layers, z?: ZclRecord): string {
  if (!(l.layers & LAYER.mac)) return `undecodable ${hex(f.psdu)}`;
  if (l.macType === 2) return `Ack seq ${l.macSeq}`;
  if (l.macType === 0) return "Beacon";
  if (l.macType === 3) {
    const c = l.payload[0];
    return c === undefined ? "MAC command" : (MAC_CMD[c] ?? `MAC command ${h2(c)}`);
  }
  if (!(l.layers & LAYER.nwk)) return `MAC data ${hex(l.payload)}`;
  const route = `${h4(l.nwkSrc)}→${h4(l.nwkDst)}`;
  if (!(l.layers & LAYER.nwkPlain)) return `NWK ${route} (not decrypted)`;
  if (l.nwkType === 1) return `${NWK_CMD[l.nwkCmd] ?? `NWK command ${h2(l.nwkCmd)}`} ${hex(l.payload.subarray(1))}`.trim();
  if (!(l.layers & LAYER.aps)) return `NWK data ${route} ${hex(l.payload)}`;
  const plain = (l.layers & LAYER.apsPlain) !== 0;
  if (l.apsType === 2) return `APS Ack counter ${l.apsCounter}`;
  if (l.apsType === 1) return plain ? `${APS_CMD[l.apsCmd] ?? `APS command ${h2(l.apsCmd)}`}` : "APS command (not decrypted)";
  if (!plain) return `APS data cluster ${h4(l.apsCluster)} (not decrypted)`;
  if (l.apsProfile === 0) return `${ZDO[l.apsCluster] ?? `ZDO ${h4(l.apsCluster)}`} ${hex(l.payload.subarray(1))}`.trim();
  if (l.layers & LAYER.zcl) return zclText(l, z);
  return `APS data ${clusterName(l.apsCluster)} ${hex(l.payload)}`;
}

export function frameEntry(names: Names, f: Frame, l: Layers, z?: ZclRecord): Entry {
  const chip = f.who === WHO.dut || f.who === WHO.bulb;
  if (chip && l.macSrcMode === 2 && l.macSrc !== 0xffffn && l.macSrc !== 0n) names.learn(f.node, Number(l.macSrc), null);
  if (chip && l.macSrcMode === 3) names.learn(f.node, null, l.macSrc);
  // An Association Response that grants an address names the device.
  if (l.macType === 3 && l.payload[0] === 2 && l.payload.length >= 4 && l.payload[3] === 0 && l.macDst === names.dutExt) names.dut = (l.payload[1] ?? 0) | ((l.payload[2] ?? 0) << 8);
  const layer = layerOf(l);
  return {
    seq: f.seq,
    t: f.t0,
    kind: KIND.frame,
    ch: f.ch,
    from: names.node(f.who, f.whoIndex, f.node),
    to: l.macType === 2 ? "–" : names.dest(l),
    layer,
    cluster: layer === "ZCL" ? l.apsCluster : null,
    ack: l.macType === 2 || (layer === "APS" && l.apsType === 2),
    linkStatus: layer === "NWK" && l.nwkType === 1 && l.nwkCmd === 8,
    text: describe(f, l, z),
    frame: f,
    layers: l,
    ...(z ? { zcl: z } : {}),
  };
}

/** A record of the page's BLE central: a PDU of the link layer, or an event of the app. */
export function bleEntry(names: Names, r: Rec): Entry {
  const chip = names.labels.get(r.node) ?? (r.node === 0 ? "dut" : `chip${r.node}`);
  const base = { seq: r.seq, t: r.t, kind: r.kind, layer: "BLE" as const, cluster: null, ack: false, linkStatus: false };
  if (r.kind === KIND.ble) {
    const p = pduOf(r);
    const [from, to] = toBulb(p) ? ["phone", chip] : [chip, "phone"];
    return { ...base, ch: p.ch, from, to, text: pduText(p) };
  }
  const a = appOf(r);
  const [from, to] = fromBulb(a) ? [chip, "phone"] : ["phone", chip];
  return { ...base, ch: null, from, to, text: appText(r.t, a) };
}

export function event(seq: number, t: number, kind: number, text: string): Entry {
  return { seq, t, kind, ch: null, from: kind === 0 ? "page" : "world", to: "", layer: "event", cluster: null, ack: false, linkStatus: false, text };
}

/** Builds entries from the batches of records: a frame from its frame, layers
 * and (for a general ZCL command) ZCL record, an event from its own. */
export class EntryBuilder {
  readonly names = new Names();
  private frame: Frame | null = null;
  private layers: Layers | null = null;

  private flush(out: Entry[]): void {
    if (this.frame && this.layers) out.push(frameEntry(this.names, this.frame, this.layers));
    this.frame = null;
    this.layers = null;
  }

  add(b: Batch): Entry[] {
    const out: Entry[] = [];
    for (const r of b.records) {
      if (r.kind === KIND.frame) {
        this.flush(out);
        this.frame = frameOf(r);
      } else if (r.kind === KIND.layers) {
        const l = layersOf(r);
        if (this.frame && l.frame === this.frame.seq) this.layers = l;
        else this.flush(out);
      } else if (r.kind === KIND.zcl || r.kind === KIND.firmware || r.kind === KIND.wake) {
        // The device's reply as the ZCL panel reads it (its frame is here already),
        // the firmware's own events, which the Firmware tab prints, and the
        // chip's wakes, which the sleep strip under the drawing shows.
        continue;
      } else if (r.kind === KIND.ble || r.kind === KIND.bleApp) {
        this.flush(out);
        out.push(bleEntry(this.names, r));
      } else if (r.kind === KIND.attrs) {
        const z = attrsOf(r);
        if (this.frame && this.layers && z.frame === this.frame.seq) out.push(frameEntry(this.names, this.frame, this.layers, z));
        this.frame = null;
        this.layers = null;
      } else {
        this.flush(out);
        const e = this.eventOf(r.seq, r.t, r.kind, r);
        const label = this.names.labels.get(r.node);
        out.push(label ? { ...e, from: label } : e);
      }
    }
    // A frame's records are written together, so none of them waits for the
    // next batch.
    this.flush(out);
    return out;
  }

  private eventOf(seq: number, t: number, kind: number, r: Parameters<typeof textOf>[0]): Entry {
    if (kind === KIND.joined) {
      const j = joinedOf(r);
      this.names.learn(r.node, j.short, j.ext);
      return event(seq, t, kind, `joined as ${h4(j.short)} (${j.ext.toString(16).padStart(16, "0")})`);
    }
    if (kind === KIND.reset) return event(seq, t, kind, startText(startOf(r)));
    if (kind === KIND.stopped) return event(seq, t, kind, `stopped: ${textOf(r)}`);
    return event(seq, t, kind, textOf(r));
  }
}

export function fmtT(t: number): string {
  return (t / 1000).toFixed(3);
}

/** One entry as a line of text, for copying. */
export function lineOf(e: Entry): string {
  const ch = e.ch === null ? "    " : `ch${e.ch}`;
  const who = e.layer === "event" ? e.from : `${e.from} → ${e.to}`;
  return `${fmtT(e.t).padStart(10)} ${ch} ${who.padEnd(20)} ${e.layer.padEnd(5)} ${e.text}`;
}

/** The fields of an entry, layer by layer, for its expanded row. */
export function fields(e: Entry): [string, [string, string][]][] {
  const l = e.layers;
  if (!l || !e.frame) return [];
  const out: [string, [string, string][]][] = [];
  const flags = (bits: number, names: [string, number][]) => names.filter(([, b]) => bits & b).map(([n]) => n).join(", ") || "none";
  if (l.layers & LAYER.mac) {
    const type = ["Beacon", "Data", "Ack", "Command"][l.macType] ?? String(l.macType);
    const addr = (mode: number, a: bigint, pan: number) => (mode === 2 ? `${h4(Number(a))} on PAN ${h4(pan)}` : mode === 3 ? `${a.toString(16).padStart(16, "0")} on PAN ${h4(pan)}` : "none");
    out.push(["MAC", [
      ["type", type],
      ["sequence", String(l.macSeq)],
      ["destination", addr(l.macDstMode, l.macDst, l.macDstPan)],
      ["source", addr(l.macSrcMode, l.macSrc, l.macSrcPan)],
      ["flags", flags(l.macFlags, [["security", FLAG.macSec], ["frame pending", FLAG.macPending], ["ack request", FLAG.macAckReq], ["PAN ID compression", FLAG.macPanComp]])],
    ]]);
  }
  if (l.layers & LAYER.nwk) {
    out.push(["NWK", [
      ["type", l.nwkType === 1 ? "command" : "data"],
      ["source → destination", `${h4(l.nwkSrc)} → ${h4(l.nwkDst)}`],
      ["radius, sequence", `${l.nwkRadius}, ${l.nwkSeq}`],
      ["flags", flags(l.nwkFlags, [["secured", FLAG.nwkSecured], ["multicast", FLAG.nwkMulticast], ["source route", FLAG.nwkSourceRoute]])],
      ["payload", l.layers & LAYER.nwkPlain ? `${l.nwkPayloadLen} B decrypted` : "not decrypted (no key learned yet)"],
    ]]);
  }
  if (l.layers & LAYER.aps) {
    const rows: [string, string][] = [["type", ["data", "command", "ack"][l.apsType] ?? String(l.apsType)], ["counter", String(l.apsCounter)]];
    if (l.apsType !== 1) {
      rows.push(["endpoints", `${l.apsSrcEp} → ${l.apsDstEp}`]);
      rows.push(["cluster, profile", `${h4(l.apsCluster)} (${l.apsProfile === 0 ? (ZDO[l.apsCluster] ?? "ZDO") : clusterName(l.apsCluster)}), ${h4(l.apsProfile)}`]);
    }
    if (l.apsGroup !== 0xffff) rows.push(["group", h4(l.apsGroup)]);
    rows.push(["flags", flags(l.apsFlags, [["secured", FLAG.apsSecured], ["ack request", FLAG.apsAckReq], ["fragment", FLAG.apsFragment]])]);
    out.push(["APS", rows]);
  }
  if (l.layers & LAYER.zcl) {
    const fc = l.zclFc;
    const rows: [string, string][] = [
      ["command", `${commandName(l.apsCluster, fc, l.zclCmd)} (${h2(l.zclCmd)}, ${(fc & 3) === 1 ? "cluster-specific" : "general"})`],
      ["direction", fc & 8 ? "server to client" : "client to server"],
      ["sequence", String(l.zclSeq)],
      ["default response", fc & 0x10 ? "disabled" : "wanted"],
    ];
    if (fc & 4) rows.push(["manufacturer", h4(l.zclMfg)]);
    for (const a of e.zcl?.attrs ?? []) {
      const ty = a.type === ATTR_NONE ? "" : ` (${typeName(a.type)})`;
      rows.push([`${h4(a.attr)} ${attrName(l.apsCluster, a.attr)}`, `${attrValue(l.zclCmd, a) || "–"}${ty}`]);
    }
    if (l.payload.length) rows.push(["payload", hex(l.payload, " ")]);
    out.push(["ZCL", rows]);
  }
  return out;
}

/** The frame's bytes as a hex dump, 16 a line. */
export function hexDump(b: Uint8Array): string {
  const lines: string[] = [];
  for (let i = 0; i < b.length; i += 16) lines.push(`${i.toString(16).padStart(4, "0")}  ${hex(b.subarray(i, i + 16), " ")}`);
  return lines.join("\n");
}
