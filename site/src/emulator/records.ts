import {
  BUF_HEAD,
  BUF_HEAD_LEN,
  FRAME,
  JOINED,
  KIND,
  LAYER,
  LAYERS,
  REC_HEAD,
  REC_HEAD_LEN,
  RESET,
  WHO,
  type Slot,
} from "./protocol.gen.ts";

export interface Batch {
  count: number;
  dropped: number;
  firstSeq: number;
  records: Rec[];
}

export interface Rec {
  kind: number;
  seq: number;
  t: number;
  body: Uint8Array;
}

export interface Frame {
  seq: number;
  t0: number;
  t1: number;
  ch: number;
  who: number;
  whoIndex: number;
  psdu: Uint8Array;
}

export type Layers = { [K in keyof typeof LAYERS]: K extends "payload" ? Uint8Array : number };

const decoder = new TextDecoder();

function num(v: DataView, base: number, s: Slot): number {
  switch (s.ty) {
    case "u8":
      return v.getUint8(base + s.at);
    case "u16":
      return v.getUint16(base + s.at, true);
    case "u32":
      return v.getUint32(base + s.at, true);
    case "u64":
      return Number(v.getBigUint64(base + s.at, true));
    case "f64":
      return v.getFloat64(base + s.at, true);
    case "bytes":
      return NaN;
  }
}

function big(v: DataView, base: number, s: Slot): bigint {
  return v.getBigUint64(base + s.at, true);
}

function view(b: Uint8Array): DataView {
  return new DataView(b.buffer, b.byteOffset, b.byteLength);
}

export function parseBatch(bytes: Uint8Array): Batch {
  const v = view(bytes);
  const head = {
    count: num(v, 0, BUF_HEAD.count),
    dropped: num(v, 0, BUF_HEAD.dropped),
    firstSeq: num(v, 0, BUF_HEAD.firstSeq),
    bytes: num(v, 0, BUF_HEAD.bytes),
  };
  if (head.bytes !== bytes.length) throw new Error(`record batch of ${bytes.length} B says ${head.bytes} B`);
  const records: Rec[] = [];
  let at = BUF_HEAD_LEN;
  while (at < bytes.length) {
    const len = num(v, at, REC_HEAD.len);
    records.push({
      kind: num(v, at, REC_HEAD.kind),
      seq: num(v, at, REC_HEAD.seq),
      t: num(v, at, REC_HEAD.t),
      body: bytes.slice(at + REC_HEAD_LEN, at + REC_HEAD_LEN + len),
    });
    at += REC_HEAD_LEN + len;
  }
  if (records.length !== head.count) throw new Error(`record batch: ${records.length} records, header says ${head.count}`);
  return { count: head.count, dropped: head.dropped, firstSeq: head.firstSeq, records };
}

export function frameOf(r: Rec): Frame {
  const v = view(r.body);
  const n = num(v, 0, FRAME.psduLen);
  return {
    seq: r.seq,
    t0: r.t,
    t1: num(v, 0, FRAME.t1),
    ch: num(v, 0, FRAME.ch),
    who: num(v, 0, FRAME.who),
    whoIndex: num(v, 0, FRAME.whoIndex),
    psdu: r.body.slice(FRAME.psdu.at, FRAME.psdu.at + n),
  };
}

export function layersOf(r: Rec): Layers {
  const v = view(r.body);
  const out: Record<string, number | Uint8Array> = {};
  for (const [k, s] of Object.entries(LAYERS) as [string, Slot][]) {
    if (s.ty !== "bytes") out[k] = num(v, 0, s);
  }
  const n = num(v, 0, LAYERS.payloadLen);
  out.payload = r.body.slice(LAYERS.payload.at, LAYERS.payload.at + n);
  return out as Layers;
}

export function textOf(r: Rec): string {
  return decoder.decode(r.body);
}

export function joinedOf(r: Rec): { short: number; ext: bigint } {
  const v = view(r.body);
  return { short: num(v, 0, JOINED.short), ext: big(v, 0, JOINED.ext) };
}

export function resetsOf(r: Rec): number {
  return num(view(r.body), 0, RESET.resets);
}

const hex = (b: Uint8Array): string => [...b].map((x) => x.toString(16).padStart(2, "0")).join("");
const h4 = (n: number): string => `0x${n.toString(16).padStart(4, "0")}`;
const h2 = (n: number): string => `0x${n.toString(16).padStart(2, "0")}`;
const ms = (t: number): string => `[${t.toFixed(3).padStart(9)} ms]`;

const NWK_CMDS: Record<number, string> = {
  1: "Route Request",
  2: "Route Reply",
  3: "Network Status",
  4: "Leave",
  5: "Route Record",
  6: "Rejoin Request",
  7: "Rejoin Response",
  8: "Link Status",
  9: "Network Report",
  10: "Network Update",
  11: "End Device Timeout Request",
  12: "End Device Timeout Response",
  13: "Link Power Delta",
};

const APS_CMDS: Record<number, string> = {
  5: "Transport Key",
  6: "Update Device",
  7: "Remove Device",
  8: "Request Key",
  9: "Switch Key",
  14: "Tunnel",
  15: "Verify Key",
  16: "Confirm Key",
};

export function whoName(who: number, index: number): string {
  const name = Object.entries(WHO).find(([, v]) => v === who)?.[0] ?? `node${who}`;
  return who === WHO.dut || who === WHO.coord ? name : `${name}${index}`;
}

export function brief(f: Frame, l: Layers): string {
  const who = whoName(f.who, f.whoIndex);
  if (!(l.layers & LAYER.mac)) return `${who}: undecodable ${hex(f.psdu)}`;
  if (l.macType === 2) return `${who}: MAC ACK seq=${l.macSeq}`;
  if (l.macType === 0) return `${who}: beacon`;
  if (l.macType === 3) return l.macPayloadLen > 0 ? `${who}: MAC cmd ${h2(l.payload[0] ?? 0)}` : `${who}: MAC cmd`;
  if (!(l.layers & LAYER.nwk)) return `${who}: MAC data ${hex(l.payload)}`;
  const head = `${who}: ${h4(l.nwkSrc)}->${h4(l.nwkDst)} r=${l.nwkRadius} seq=${l.nwkSeq}`;
  if (!(l.layers & LAYER.nwkPlain)) return `${head} (NWK payload not decrypted)`;
  if (l.nwkType === 1) {
    const name = NWK_CMDS[l.nwkCmd] ?? `0x${l.nwkCmd.toString(16)}`;
    return `${head} NWK ${name} ${hex(l.payload.subarray(1))}`;
  }
  if (!(l.layers & LAYER.aps)) return `${head} NWK data ${hex(l.payload)}`;
  const plain = (l.layers & LAYER.apsPlain) !== 0;
  if (l.apsType === 2) return `${head} APS ack ctr=${l.apsCounter}`;
  if (l.apsType === 1) return `${head} APS ${APS_CMDS[l.apsCmd] ?? "cmd"} ${plain ? hex(l.payload) : "(not decrypted)"}`;
  if (l.apsProfile === 0 && plain) return `${head} ZDO ${h4(l.apsCluster)} ${hex(l.payload)}`;
  if (l.layers & LAYER.zcl) {
    const kind = (l.zclFc & 3) === 1 ? "spec" : "gen";
    return `${head} ZCL cl=${h4(l.apsCluster)} ep${l.apsSrcEp}->${l.apsDstEp} ${kind} cmd=${h2(l.zclCmd)} seq=${l.zclSeq} ${hex(l.payload)}`;
  }
  return `${head} APS data cl=${l.apsCluster} ${plain ? hex(l.payload) : "(not decrypted)"}`;
}

export interface Line {
  t: number;
  kind: number;
  text: string;
}

export function lines(b: Batch, withFrames: boolean): Line[] {
  const out: Line[] = [];
  let frame: Frame | null = null;
  for (const r of b.records) {
    if (r.kind === KIND.frame) {
      frame = frameOf(r);
    } else if (r.kind === KIND.layers) {
      if (frame && withFrames) out.push({ t: frame.t0, kind: r.kind, text: `${ms(frame.t0)} ch${frame.ch} ${brief(frame, layersOf(r))}` });
      frame = null;
    } else if (r.kind === KIND.attrs) {
      continue;
    } else if (r.kind === KIND.joined) {
      const j = joinedOf(r);
      out.push({ t: r.t, kind: r.kind, text: `${ms(r.t)} joined as ${h4(j.short)} (${j.ext.toString(16).padStart(16, "0")})` });
    } else if (r.kind === KIND.reset) {
      out.push({ t: r.t, kind: r.kind, text: `${ms(r.t)} reset #${resetsOf(r)}` });
    } else if (r.kind === KIND.zcl) {
      continue;
    } else if (r.kind === KIND.stopped) {
      out.push({ t: r.t, kind: r.kind, text: `${ms(r.t)} stopped: ${textOf(r)}` });
    } else {
      out.push({ t: r.t, kind: r.kind, text: `${ms(r.t)} ${textOf(r)}` });
    }
  }
  return out;
}
