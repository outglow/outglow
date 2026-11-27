// Where an image lies in flash and where its idle loop is: from the manifest
// that `cargo xtask build` writes beside each of our images, from the ELF, or,
// for a bare .bin, from the board tag in the image and the board table.
import { BOARDS, FLASH_LAYOUTS, type EmuBoard, type FlashLayout } from "./boards.gen.ts";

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

export async function sha256(bytes: Uint8Array<ArrayBuffer>): Promise<string> {
  const d = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return [...d].map((b) => b.toString(16).padStart(2, "0")).join("");
}

export type Source = "manifest" | "elf" | "board" | "layout";

export interface Placement {
  // -1: the module takes it from the ELF.
  shift: number;
  idle: [number, number] | null;
  board: string | null;
  source: Source;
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
  if (g.layout) return { shift: FLASH_LAYOUTS[g.layout], idle: null, board: tag, source: "layout" };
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
