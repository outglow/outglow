import {
  BUF_HEAD,
  BUF_HEAD_LEN,
  FRAME,
  JOINED,
  LAYERS,
  REC_HEAD,
  REC_HEAD_LEN,
  RESET,
  NO_COUNTER,
  ATTR,
  ATTRS,
  ATTRS_TRUNCATED,
  ATTR_LEN,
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
  /** The node of the world the record is of (NODE_NONE for a line of the world's). */
  node: number;
  seq: number;
  t: number;
  body: Uint8Array;
}

export interface Frame {
  seq: number;
  /** The node that sent it, NODE_NONE when it is none of the world's. */
  node: number;
  t0: number;
  t1: number;
  ch: number;
  who: number;
  whoIndex: number;
  psdu: Uint8Array;
}

export type Layers = {
  [K in keyof typeof LAYERS]: K extends "payload" ? Uint8Array : (typeof LAYERS)[K]["ty"] extends "u64" ? bigint : number;
};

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
      node: num(v, at, REC_HEAD.node),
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
    node: r.node,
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
  const out: Record<string, number | bigint | Uint8Array> = {};
  for (const [k, s] of Object.entries(LAYERS) as [string, Slot][]) {
    if (s.ty === "u64") out[k] = big(v, 0, s);
    else if (s.ty !== "bytes") out[k] = num(v, 0, s);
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

export interface Start {
  resets: number;
  cause: number;
  counter: number | null;
}

export function startOf(r: Rec): Start {
  const v = view(r.body);
  const counter = num(v, 0, RESET.counter);
  return { resets: num(v, 0, RESET.resets), cause: num(v, 0, RESET.cause), counter: counter === NO_COUNTER ? null : counter };
}

export interface ZclAttr {
  attr: number;
  status: number;
  type: number;
  dir: number;
  value: Uint8Array;
}

export interface ZclRecord {
  frame: number;
  status: number;
  ofCmd: number;
  truncated: boolean;
  attrs: ZclAttr[];
}

export function attrsOf(r: Rec): ZclRecord {
  const v = view(r.body);
  const n = num(v, 0, ATTRS.count);
  const attrs: ZclAttr[] = [];
  let at = ATTRS.entries.at;
  for (let i = 0; i < n && at + ATTR_LEN <= r.body.length; i++) {
    const len = num(v, at, ATTR.len);
    attrs.push({
      attr: num(v, at, ATTR.attr),
      status: num(v, at, ATTR.status),
      type: num(v, at, ATTR.type),
      dir: num(v, at, ATTR.dir),
      value: r.body.slice(at + ATTR.value.at, at + ATTR.value.at + len),
    });
    at += ATTR_LEN + len;
  }
  return {
    frame: num(v, 0, ATTRS.frame),
    status: num(v, 0, ATTRS.status),
    ofCmd: num(v, 0, ATTRS.ofCmd),
    truncated: (num(v, 0, ATTRS.flags) & ATTRS_TRUNCATED) !== 0,
    attrs,
  };
}

/** The header of a batch alone, without reading its records. */
export function batchHead(bytes: Uint8Array): { count: number; dropped: number; firstSeq: number } {
  const v = view(bytes);
  return { count: num(v, 0, BUF_HEAD.count), dropped: num(v, 0, BUF_HEAD.dropped), firstSeq: num(v, 0, BUF_HEAD.firstSeq) };
}
