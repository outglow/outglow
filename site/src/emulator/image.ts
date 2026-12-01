// Where an image lies in flash and where its idle loop is: from the manifest
// that `cargo xtask build` writes beside each of our images, from the ELF, or,
// for a bare .bin, from the board tag in the image and the board table.
import { BOARDS, FLASH_LAYOUTS, MAC_SECTORS, RESET_SECTORS, type EmuBoard, type FlashLayout } from "./boards.gen.ts";

export const MANIFEST_SCHEMA = 1;

export interface Manifest {
  schema: number;
  board: string;
  kind: string;
  chip: string;
  flash_offset: number;
  idle: [number, number] | null;
  size: number;
  sha256: string;
  source_commit: string | null;
  variant: string[];
  symbols: Record<string, number>;
}

export class ImageError extends Error {}

const isInt = (v: unknown): v is number => typeof v === "number" && Number.isInteger(v) && v >= 0;

export function parseManifest(v: unknown): Manifest {
  const m = v as Partial<Manifest> | null;
  const bad = (what: string): never => {
    throw new ImageError(`the manifest is not one this page reads: ${what}`);
  };
  if (!m || typeof m !== "object") return bad("not an object");
  if (m.schema !== MANIFEST_SCHEMA) return bad(`schema ${String(m.schema)}, expected ${MANIFEST_SCHEMA}`);
  if (typeof m.board !== "string" || !m.board) return bad("no board");
  if (!isInt(m.flash_offset)) return bad("no flash_offset");
  if (!isInt(m.size)) return bad("no size");
  if (typeof m.sha256 !== "string" || !/^[0-9a-f]{64}$/.test(m.sha256)) return bad("no sha256");
  const idle = m.idle ?? null;
  if (idle !== null && !(Array.isArray(idle) && idle.length === 2 && isInt(idle[0]) && isInt(idle[1]) && idle[1] > idle[0])) return bad("idle");
  return {
    schema: m.schema,
    board: m.board,
    kind: typeof m.kind === "string" ? m.kind : "",
    chip: typeof m.chip === "string" ? m.chip : "8258",
    flash_offset: m.flash_offset,
    idle,
    size: m.size,
    sha256: m.sha256,
    source_commit: typeof m.source_commit === "string" ? m.source_commit : null,
    variant: Array.isArray(m.variant) ? m.variant.filter((x): x is string => typeof x === "string") : [],
    symbols: m.symbols && typeof m.symbols === "object" ? m.symbols : {},
  };
}

const TAGS = ["outglow-board:", "open-eglo-board:"].map((t) => new TextEncoder().encode(t));

function find(hay: Uint8Array, needle: Uint8Array): number {
  const first = needle[0];
  outer: for (let i = hay.indexOf(first ?? 0); i >= 0 && i + needle.length <= hay.length; i = hay.indexOf(first ?? 0, i + 1)) {
    for (let j = 1; j < needle.length; j++) if (hay[i + j] !== needle[j]) continue outer;
    return i;
  }
  return -1;
}

const isWord = (c: number): boolean => (c >= 48 && c <= 57) || (c >= 65 && c <= 90) || (c >= 97 && c <= 122) || c === 95;
const isDigit = (c: number | undefined): boolean => c !== undefined && c >= 48 && c <= 57;

// The same rule as outglow_image::board::tag: a model name, '-', and a
// revision d.dd.
export function boardTag(image: Uint8Array): string | null {
  for (const tag of TAGS) {
    const at = find(image, tag);
    if (at < 0) continue;
    const start = at + tag.length;
    let end = start;
    while (end < image.length && isWord(image[end] ?? 0)) end++;
    const r = image.subarray(end, end + 5);
    const ok = end > start && r.length === 5 && r[0] === 45 && isDigit(r[1]) && r[2] === 46 && isDigit(r[3]) && isDigit(r[4]);
    return ok ? new TextDecoder().decode(image.subarray(start, end + 5)) : null;
  }
  return null;
}

export function boardOf(name: string | null): EmuBoard | null {
  return BOARDS.find((b) => b.name === name) ?? null;
}

const K256 = new Uint32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]);

// Plain SHA-256 for pages served without a secure context (plain HTTP on a LAN), where
// crypto.subtle does not exist.
export function sha256Plain(bytes: Uint8Array): Uint8Array {
  const total = Math.ceil((bytes.length + 9) / 64) * 64;
  const m = new Uint8Array(total);
  m.set(bytes);
  m[bytes.length] = 0x80;
  const dv = new DataView(m.buffer);
  dv.setUint32(total - 8, Math.floor(bytes.length / 0x20000000));
  dv.setUint32(total - 4, (bytes.length * 8) >>> 0);
  const h = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
  const w = new Uint32Array(64);
  const wv = new DataView(w.buffer);
  const at = (i: number) => wv.getUint32(i * 4, true);
  const rotr = (x: number, n: number) => (x >>> n) | (x << (32 - n));
  for (let off = 0; off < total; off += 64) {
    for (let i = 0; i < 16; i++) wv.setUint32(i * 4, dv.getUint32(off + i * 4), true);
    for (let i = 16; i < 64; i++) {
      const s0 = rotr(at(i - 15), 7) ^ rotr(at(i - 15), 18) ^ (at(i - 15) >>> 3);
      const s1 = rotr(at(i - 2), 17) ^ rotr(at(i - 2), 19) ^ (at(i - 2) >>> 10);
      wv.setUint32(i * 4, (at(i - 16) + s0 + at(i - 7) + s1) >>> 0, true);
    }
    let [a, b, c, d, e, f, g, hh] = h as [number, number, number, number, number, number, number, number];
    K256.forEach((k, i) => {
      const t1 = (hh + (rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25)) + ((e & f) ^ (~e & g)) + k + at(i)) >>> 0;
      const t2 = ((rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22)) + ((a & b) ^ (a & c) ^ (b & c))) >>> 0;
      hh = g; g = f; f = e; e = (d + t1) >>> 0; d = c; c = b; b = a; a = (t1 + t2) >>> 0;
    });
    [a, b, c, d, e, f, g, hh].forEach((x, i) => { h[i] = ((h[i] ?? 0) + x) >>> 0; });
  }
  const out = new Uint8Array(32);
  const ov = new DataView(out.buffer);
  h.forEach((x, i) => ov.setUint32(i * 4, x));
  return out;
}

export async function sha256(bytes: Uint8Array<ArrayBuffer>): Promise<string> {
  const subtle = globalThis.crypto?.subtle;
  const d = subtle ? new Uint8Array(await subtle.digest("SHA-256", bytes)) : sha256Plain(bytes);
  return [...d].map((b) => b.toString(16).padStart(2, "0")).join("");
}

export type Source = "manifest" | "elf" | "board" | "layout";

export interface Placement {
  // -1: the module takes it from the ELF.
  shift: number;
  idle: [number, number] | null;
  board: string | null;
  source: Source;
  // The flash layout chosen for a file that names no board.
  layout?: FlashLayout;
}

// The sector of the firmware's power-on counter, by the board's layout or the
// one chosen; -1 when neither is known.
export function counterSector(p: Placement): number {
  const layout = boardOf(p.board)?.layout ?? p.layout;
  return layout ? RESET_SECTORS[layout] : -1;
}

// The sector of the chip's MAC record, by the board's layout or the one chosen;
// -1 when neither is known.
export function macSector(p: Placement): number {
  const layout = boardOf(p.board)?.layout ?? p.layout;
  return layout ? MAC_SECTORS[layout] : -1;
}

export interface Given {
  manifest?: Manifest | null;
  elf?: boolean;
  layout?: FlashLayout | null;
}

// Throws an ImageError when a manifest does not belong to the image; returns
// null when nothing tells where the image lies, and the page has to ask.
export async function place(image: Uint8Array<ArrayBuffer>, g: Given): Promise<Placement | null> {
  const tag = boardTag(image);
  if (g.manifest) {
    const m = g.manifest;
    const have = await sha256(image);
    if (image.length !== m.size || have !== m.sha256) {
      throw new ImageError(
        `the image does not match its manifest: ${image.length} B with SHA-256 ${have.slice(0, 12)}…, the manifest says ${m.size} B with ${m.sha256.slice(0, 12)}…`,
      );
    }
    return { shift: m.flash_offset, idle: m.idle, board: m.board, source: "manifest" };
  }
  if (g.elf) return { shift: -1, idle: null, board: tag, source: "elf" };
  if (g.layout) return { shift: FLASH_LAYOUTS[g.layout], idle: null, board: tag, source: "layout", layout: g.layout };
  const b = boardOf(tag);
  if (b) return { shift: FLASH_LAYOUTS[b.layout], idle: null, board: b.name, source: "board" };
  return null;
}

export const LAYOUT_NAMES: Record<FlashLayout, string> = {
  AWOX_1M: "bulb module, 1 MB flash, image at 0x6a000",
  BARE_512K: "bare chip, 512 KB flash, image at 0x0",
};

export function describe(p: Placement): string {
  const at = p.shift < 0 ? "from the ELF" : `at 0x${p.shift.toString(16)}`;
  switch (p.source) {
    case "manifest":
      return `${p.board ?? "?"}, ${at}, idle loop skipped (from its manifest)`;
    case "elf":
      return `${p.board ?? "unknown board"}, link offset and idle loop from the ELF`;
    case "board":
      return `${p.board}, ${at} by its board; without the ELF the idle loop is emulated in full, 2–4 times slower`;
    case "layout":
      return `${at} as chosen; without the ELF the idle loop is emulated in full, 2–4 times slower`;
  }
}
