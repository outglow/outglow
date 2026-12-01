// The firmware log: the events the trace image writes into its ring ZB_TRACE
// (crates/zigbee/src/fwlog.rs), read by the module from the emulated SRAM and
// printed here in the words of fwlog.gen.ts, which the module's tests generate
// from the firmware's own table: the firmware carries no text, like defmt.
import { DIAG, ENUMS, EVENTS, LEVELS, SUBSYSTEMS, type FwArg, type FwEvent, type FwSlot, type Level, type Subsystem } from "../fwlog.gen.ts";
import { FIRMWARE } from "../protocol.gen.ts";
import type { Rec } from "../records.ts";
import { clusterName, commandName, fmtT } from "./entries.ts";

export { LEVELS, SUBSYSTEMS, type Level, type Subsystem };

export interface FwRecord {
  kind: number;
  detail: number;
  seq: number;
  src: number;
  peer: number;
  aux: number;
  lost: number;
  tick: number;
}

export interface FwEntry {
  /** The record's sequence number: the order of entries of the same time. */
  seq: number;
  t: number;
  level: Level;
  sub: Subsystem;
  name: string;
  text: string;
}

export function firmwareOf(r: Rec): FwRecord {
  const v = new DataView(r.body.buffer, r.body.byteOffset, r.body.byteLength);
  return {
    kind: v.getUint8(FIRMWARE.kind.at),
    detail: v.getUint8(FIRMWARE.detail.at),
    seq: v.getUint8(FIRMWARE.seq.at),
    src: v.getUint16(FIRMWARE.src.at, true),
    peer: v.getUint16(FIRMWARE.peer.at, true),
    aux: v.getUint32(FIRMWARE.aux.at, true),
    lost: v.getUint32(FIRMWARE.lost.at, true),
    tick: v.getUint32(FIRMWARE.tick.at, true),
  };
}

const hexOf = (v: number, bits: number): string => `0x${v.toString(16).padStart(bits / 4, "0")}`;

const ADDRESSES: Record<number, string> = { 0x0000: "coordinator", 0xffff: "everyone", 0xfffd: "awake devices", 0xfffc: "routers" };

function ticks(v: number): string {
  const us = v / 16;
  if (us >= 1000) return `${(us / 1000).toFixed(us >= 10_000 ? 0 : 1)} ms`;
  return `${Math.round(us)} µs`;
}

function slotOf(r: FwRecord, s: FwSlot): number {
  return r[s];
}

function show(e: FwEvent, a: FwArg, r: FwRecord): string {
  const v = slotOf(r, a.slot);
  switch (a.show) {
    case "hex":
      return hexOf(v, a.bits);
    case "addr":
      return ADDRESSES[v] ? `${hexOf(v, 16)} (${ADDRESSES[v]})` : hexOf(v, 16);
    case "signed":
      return String(v >= 2 ** (a.bits - 1) ? v - 2 ** a.bits : v);
    case "enum":
      return ENUMS[a.values ?? ""]?.[v] ?? String(v);
    case "cluster":
      return clusterName(v);
    case "command": {
      const of = (name: string) => {
        const x = e.args.find((y) => y.name === name);
        return x ? slotOf(r, x.slot) : 0;
      };
      return commandName(of("cluster"), of("fc"), v);
    }
    case "txaux": {
      if (v === 0) return "";
      const attempts = v & 0xff, busy = (v >>> 8) & 0xff, us = v >>> 16;
      return `, ${attempts} attempt${attempts === 1 ? "" : "s"}${busy ? `, ${busy} busy` : ""}, ${us} µs`;
    }
    case "ticks":
      return ticks(v);
    default:
      return String(v);
  }
}

/** An event of the ring in words: its level, subsystem, name and text. */
export function describe(r: FwRecord): Omit<FwEntry, "seq" | "t"> {
  const e = EVENTS[r.kind];
  if (!e) {
    if (r.kind >= DIAG) return { level: "info", sub: "sys", name: `DIAG_${r.kind - DIAG}`, text: `event ${r.kind - DIAG} of the diagnostics' log (${hexOf(r.src, 16)}, ${hexOf(r.peer, 16)})` };
    return { level: "debug", sub: "sys", name: `KIND_${r.kind}`, text: `event of kind ${r.kind}: ${r.detail} ${r.seq} ${hexOf(r.src, 16)} ${hexOf(r.peer, 16)} ${hexOf(r.aux, 32)}` };
  }
  const text = e.text.replace(/\{(\w+)\}/g, (all, name: string) => {
    const a = e.args.find((x) => x.name === name);
    return a ? show(e, a, r) : all;
  });
  return { level: e.levels[r.detail] ?? e.level, sub: e.sub, name: e.name, text };
}

/** The entries of one record: a line for events the ring lost before it, then the event. */
export function fwEntries(rec: Rec): FwEntry[] {
  const r = firmwareOf(rec);
  const out: FwEntry[] = [];
  if (r.lost) {
    out.push({
      seq: rec.seq - 0.5,
      t: rec.t,
      level: "warn",
      sub: "sys",
      name: "LOST",
      text: `${r.lost.toLocaleString("en-US")} event${r.lost === 1 ? "" : "s"} lost: the ring was overwritten before the emulator read it`,
    });
  }
  out.push({ seq: rec.seq, t: rec.t, ...describe(r) });
  return out;
}

export function fwLine(e: FwEntry): string {
  return `${fmtT(e.t).padStart(10)} ${e.level.padEnd(5)} ${e.sub.padEnd(6)} ${e.text}`;
}

export interface FwFilter {
  /** The least severe level shown. */
  level: Level;
  sub: Subsystem | "";
  text: string;
}

export const FW_NO_FILTER: FwFilter = { level: "debug", sub: "", text: "" };
export const FW_DEFAULT: FwFilter = { level: "info", sub: "", text: "" };

export function fwMatcher(f: FwFilter): (e: FwEntry) => boolean {
  const most = LEVELS.indexOf(f.level);
  const words = f.text.trim().toLowerCase();
  return (e) =>
    LEVELS.indexOf(e.level) <= most && (!f.sub || e.sub === f.sub) && (!words || `${e.name} ${e.sub} ${e.text}`.toLowerCase().includes(words));
}

export function fwTextName(now: Date, emulatedMs: number): string {
  const p = (n: number) => String(n).padStart(2, "0");
  const d = `${now.getFullYear()}${p(now.getMonth() + 1)}${p(now.getDate())}-${p(now.getHours())}${p(now.getMinutes())}${p(now.getSeconds())}`;
  return `outglow-firmware-${d}-${Math.floor(emulatedMs / 1000)}s.txt`;
}
