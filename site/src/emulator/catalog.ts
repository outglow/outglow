// The list of our images (emulator/index.json, written by `cargo xtask web
// --site`, later by CI) and the state the page's address carries.
import { boardOf } from "./image.ts";

export const INDEX_SCHEMA = 1;

export interface CatalogImage {
  id: string;
  board: string;
  kind: string;
  variant: string[];
  bin: string;
  manifest: string;
  size: number;
  sha256: string;
  /** The id of the trace build of the same board and features, with the firmware log, when one is published. */
  trace: string | null;
}

export interface Catalog {
  module: string;
  default: string | null;
  images: CatalogImage[];
}

export class CatalogError extends Error {}

export function parseCatalog(v: unknown): Catalog {
  const c = v as { schema?: unknown; module?: unknown; default?: unknown; images?: unknown } | null;
  if (!c || typeof c !== "object") throw new CatalogError("the image list is not an object");
  if (c.schema !== INDEX_SCHEMA) throw new CatalogError(`the image list has schema ${String(c.schema)}, this page reads ${INDEX_SCHEMA}`);
  if (!Array.isArray(c.images)) throw new CatalogError("the image list has no images");
  const images: CatalogImage[] = [];
  for (const raw of c.images as unknown[]) {
    const i = raw as Partial<CatalogImage>;
    const ok =
      typeof i.id === "string" &&
      /^[A-Za-z0-9_.-]+$/.test(i.id) &&
      typeof i.board === "string" &&
      typeof i.bin === "string" &&
      typeof i.manifest === "string" &&
      !/^[a-z]+:|^\/|\.\./i.test(i.bin + i.manifest);
    if (!ok) continue;
    images.push({
      id: i.id!,
      board: i.board!,
      kind: typeof i.kind === "string" ? i.kind : "",
      variant: Array.isArray(i.variant) ? i.variant.filter((x): x is string => typeof x === "string") : [],
      bin: i.bin!,
      manifest: i.manifest!,
      size: typeof i.size === "number" ? i.size : 0,
      sha256: typeof i.sha256 === "string" ? i.sha256 : "",
      trace: typeof i.trace === "string" ? i.trace : null,
    });
  }
  for (const i of images) if (i.trace && !images.some((j) => j.id === i.trace)) i.trace = null;
  const module = typeof c.module === "string" && !/^[a-z]+:|^\/|\.\./i.test(c.module) ? c.module : "webemu.wasm";
  const def = typeof c.default === "string" && images.some((i) => i.id === c.default) ? c.default : (images[0]?.id ?? null);
  return { module, default: def, images };
}

const KIND_NAMES: Record<string, string> = {
  "outglow-dimm": "dimmable",
  "outglow-tw": "tunable white",
  "outglow-rgbtw": "colour and tunable white",
  "outglow-rgbw": "colour and white",
  "outglow-ebf": "colour beside white",
};

// A sensor image (the firmware feature sensor) is a battery device, not a
// bulb: it has neither Bluetooth nor sensing of the bulbs to miss.
export const isSensor = (variant: readonly string[]): boolean => variant.includes("sensor");

export function titleOf(i: { board: string; kind: string; variant: string[] }): string {
  const dev = boardOf(i.board)?.devboard;
  const trace = i.variant.includes("trace") && "trace build with the firmware log";
  if (isSensor(i.variant)) {
    const name = `${dev === "lilygo-t-zigbee" ? "LILYGO T-Zigbee" : i.board}: battery sensor`;
    return trace ? `${name} (${trace})` : name;
  }
  const name = dev === "lilygo-t-zigbee" ? "LILYGO T-Zigbee development board" : `${i.board}, ${KIND_NAMES[i.kind] ?? "bulb"}`;
  const extra = [!i.variant.includes("ble") && "no Bluetooth", !i.variant.includes("sense") && "no sensing", trace].filter(Boolean);
  return extra.length ? `${name} (${extra.join(", ")})` : name;
}

export const CPIS = [3, 12, 24] as const;
export const SPEEDS = [
  { value: 1, label: "real time" },
  { value: 0.25, label: "×0.25" },
  { value: 4, label: "×4" },
  { value: 10, label: "×10" },
  { value: 100, label: "×100" },
  { value: 0, label: "as fast as it goes" },
] as const;

export interface PageState {
  image: string | null;
  cpi: number;
  speed: number;
  /** The layout of the network, null the one device of the image. */
  net: string | null;
}

export const DEFAULT_STATE: PageState = { image: null, cpi: 3, speed: 1, net: null };

export function readState(search: string): PageState {
  const q = new URLSearchParams(search);
  const image = q.get("image");
  const cpi = Number(q.get("cpi"));
  const speed = Number(q.get("speed") ?? NaN);
  const net = q.get("net");
  return {
    net: net && /^[a-z]+$/.test(net) && net !== "one" ? net : null,
    image: image && /^[A-Za-z0-9_.-]+$/.test(image) ? image : null,
    cpi: (CPIS as readonly number[]).includes(cpi) ? cpi : DEFAULT_STATE.cpi,
    speed: SPEEDS.some((s) => s.value === speed) ? speed : DEFAULT_STATE.speed,
  };
}

// The address of a state: only what differs from the defaults, and never a
// file of the user's (image null).
export function writeState(s: PageState): string {
  const q = new URLSearchParams();
  if (s.image) q.set("image", s.image);
  if (s.cpi !== DEFAULT_STATE.cpi) q.set("cpi", String(s.cpi));
  if (s.speed !== DEFAULT_STATE.speed) q.set("speed", String(s.speed));
  if (s.net) q.set("net", s.net);
  const t = q.toString();
  return t ? `?${t}` : "";
}
