// A development board drawn from its description (board/<name>.json): the
// board, its headers labelled as on the silkscreen, its pads and parts, LEDs
// lit by the level of their pin. Every part and pin says on hover, focus or
// tap what it is, which pin of the TLSR8258 it reaches and where the fact
// comes from. On a narrow screen the board stands upright, the text stays
// level.
import { FUNC, O } from "../protocol.ts";
import { readPins } from "../pins/model.ts";
import type { Frame } from "../status.ts";
import type { BoardAction, ImageInfo, View } from "../view.ts";
import { kindOf, SLEEP_LABEL, SLEEP_SHORT, wakeText } from "../sleep/model.ts";

export type Mark = "E" | "I";
export type PinKind = "tlsr" | "esp" | "power" | "gnd" | "nc";

export interface HeaderPin {
  name: string;
  silk: string;
  kind: PinKind;
  pin?: string;
  esp?: string;
  info: string;
  mark: Mark;
}

export interface Header {
  id: string;
  y: number;
  x0: number;
  pitch: number;
  label: number;
  anchor: "start" | "end";
  pins: HeaderPin[];
}

export interface Pad {
  name: string;
  kind: PinKind;
  pin?: string;
  info: string;
  mark: Mark;
}

export interface Part {
  id: string;
  type: "antenna" | "ufl" | "chip" | "soic" | "button" | "led" | "sot" | "back" | "xtal" | "dip" | "usbc" | "switch";
  x: number;
  y: number;
  w?: number;
  h?: number;
  side: "tlsr" | "esp" | "power";
  label?: string;
  sub?: string;
  pin?: string;
  color?: "red" | "green" | "blue";
  poles?: number;
  info: string;
  mark: Mark;
}

export interface BoardData {
  schema: number;
  id: string;
  title: string;
  board: string;
  size: [number, number];
  silk: string;
  note: string;
  headers: Header[];
  pads: { x0: number; y: number; pitch: number; w: number; h: number; pins: Pad[] };
  regions: { id: string; x: number; y: number; w: number; h: number; label: string }[];
  parts: Part[];
  nets?: Record<string, { name: string; info: string; mark: Mark; part?: boolean }>;
}

export interface BoardView extends View {
  highlight(pin: string | null): void;
  onPin(cb: (pin: string | null) => void): void;
  onAction(cb: (a: BoardAction) => void): void;
  showHold(pin: number, level: -1 | 0 | 1): void;
}

const MARKS: Record<Mark, string> = {
  E: "established: the vendor's schematic, code or photos",
  I: "inferred from the vendor's material, not measured",
};

const LED_COLOURS = { red: "#ff3b30", green: "#34ff6a", blue: "#3d8bff" } as const;

export function pinIndex(pin: string): number | null {
  const m = /^P([A-D])([0-7])$/.exec(pin);
  return m ? "ABCD".indexOf(m[1]!) * 8 + Number(m[2]) : null;
}

const esc = (s: string): string => s.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);
const n = (v: number): string => (Math.round(v * 10) / 10).toString();

interface Text {
  x: number;
  y: number;
  s: string;
  cls: string;
  anchor?: "start" | "middle" | "end";
  rot?: number;
  upright?: "start" | "middle" | "end";
  // Where the text goes when the board stands upright, in the board's own
  // coordinates; null leaves it out there.
  pt?: { x: number; y: number; anchor?: "start" | "middle" | "end" } | null;
}

function svgText(t: Text, portrait: boolean): string {
  if (portrait && t.pt === null) return "";
  if (portrait && t.pt) t = { ...t, x: t.pt.x, y: t.pt.y, upright: t.pt.anchor ?? "middle" };
  const rot = portrait ? -90 : (t.rot ?? 0);
  const anchor = portrait ? (t.upright ?? t.anchor ?? "middle") : (t.anchor ?? "middle");
  const tr = rot ? ` transform="rotate(${rot} ${n(t.x)} ${n(t.y)})"` : "";
  return `<text x="${n(t.x)}" y="${n(t.y)}" class="${t.cls}" text-anchor="${anchor}" dominant-baseline="central"${tr}>${esc(t.s)}</text>`;
}

function meander(x: number, y: number, w: number, h: number, vertical: boolean): string {
  const step = 12;
  let d = "";
  if (vertical) {
    const turns = Math.floor((h - 8) / step);
    d = `M${n(x + w / 2)} ${n(y + h)} V${n(y + h - 6)}`;
    for (let i = 0; i < turns; i++) {
      const yy = y + h - 6 - i * step;
      const side = i % 2 === 0 ? x + 6 : x + w - 6;
      d += ` H${n(side)} V${n(yy - step)}`;
    }
  } else {
    const turns = Math.floor((w - 8) / step);
    d = `M${n(x)} ${n(y + h - 6)} H${n(x + 6)}`;
    for (let i = 0; i < turns; i++) {
      const xx = x + 6 + i * step;
      const side = i % 2 === 0 ? y + 6 : y + h - 6;
      d += ` V${n(side)} H${n(xx + step)}`;
    }
  }
  return `<path class="ant-trace" d="${d}"/>`;
}

function tipAttrs(id: string, side: string, pin?: string, role = "img"): string {
  return ` data-tip="${esc(id)}" data-side="${side}"${pin ? ` data-pin="${esc(pin)}"` : ""} tabindex="0" role="${role}"`;
}

interface Tip {
  title: string;
  info: string;
  mark: Mark;
  pin?: string;
}

function render(d: BoardData, info: ImageInfo, portrait: boolean): { svg: string; tips: Map<string, Tip> } {
  const [W, H] = d.size;
  const tips = new Map<string, Tip>();
  const out: string[] = [];
  const text = (t: Text): void => {
    out.push(svgText(t, portrait));
  };
  out.push(`<rect class="pcb" x="0" y="0" width="${W}" height="${H}" rx="16"/>`);
  out.push(`<rect class="pcb-inner" x="3" y="3" width="${W - 6}" height="${H - 6}" rx="13"/>`);
  for (const r of d.regions) {
    out.push(`<rect class="region" x="${r.x}" y="${r.y}" width="${r.w}" height="${r.h}" rx="10"/>`);
    text({ x: r.x + 10, y: r.y + 12, s: r.label, cls: "region-label", anchor: "start", upright: "end" });
  }
  out.push(`<g class="traces">`);
  const tlsr = d.parts.find((p) => p.id === "tlsr");
  const target = (id: string): Part | undefined => d.parts.find((p) => p.id === id);
  if (tlsr) {
    const cx = tlsr.x + (tlsr.w ?? 0) / 2;
    const cy = tlsr.y + (tlsr.h ?? 0) / 2;
    for (const id of ["led-green", "led-red"]) {
      const p = target(id);
      if (p) out.push(`<path d="M${n(cx + (id === "led-red" ? 14 : -14))} ${n(tlsr.y + (tlsr.h ?? 0))} V${n(p.y - 12)} H${n(p.x)} V${n(p.y - 6)}"/>`);
    }
    const ant = target("ant-tlsr");
    if (ant) out.push(`<path d="M${n(tlsr.x + (tlsr.w ?? 0))} ${n(cy - 16)} H${n(ant.x - 16)} V${n(ant.y + (ant.h ?? 0) - 6)} H${n(ant.x + (ant.w ?? 0) / 2)}"/>`);
    const swm = d.pads.pins.findIndex((p) => p.name === "SWM");
    if (swm >= 0) {
      const px = d.pads.x0 + swm * d.pads.pitch;
      out.push(`<path d="M${n(tlsr.x)} ${n(cy + 14)} H${n(px + 40)} L${n(px)} ${n(d.pads.y - 20)} V${n(d.pads.y - d.pads.h / 2)}"/>`);
    }
    const sw = target("gpio0");
    const u4 = target("u4");
    if (sw && u4) {
      const sx = sw.x + (sw.w ?? 0) / 2;
      const sy = sw.y + (sw.h ?? 0) / 2;
      out.push(`<path d="M${n(sx)} ${n(sw.y)} V${n(u4.y + (u4.h ?? 0) + 8)} H${n(u4.x + (u4.w ?? 0) * 0.5)} V${n(u4.y + (u4.h ?? 0) + 4)}"/>`);
      const esp = target("esp");
      if (esp) out.push(`<path class="from-esp" d="M${n(esp.x + (esp.w ?? 0))} ${n(esp.y + (esp.h ?? 0) - 6)} H${n(sw.x - 14)} V${n(sy)} H${n(sw.x)}"/>`);
    }
    for (const h of d.headers) {
      h.pins.forEach((p, i) => {
        if (p.kind !== "tlsr") return;
        const x = h.x0 + i * h.pitch;
        const y = h.y < H / 2 ? h.y + 52 : h.y - 52;
        out.push(`<path d="M${n(x)} ${n(h.y < H / 2 ? h.y + 8 : h.y - 8)} V${n(y)}"/>`);
      });
    }
  }
  out.push(`</g>`);
  for (const p of d.parts) {
    const title = p.type === "led" ? `${(p.color ?? "").replace(/^./, (c) => c.toUpperCase())} LED, ${p.label ?? ""}` : (p.label ?? p.id);
    tips.set(p.id, { title, info: p.info, mark: p.mark, ...(p.pin ? { pin: p.pin } : {}) });
    const w = p.w ?? 0;
    const h = p.h ?? 0;
    const act = p.type === "switch" ? ` data-act="power" aria-checked="true"` : "";
    const g = `<g class="part ${p.type} side-${p.side}"${tipAttrs(p.id, p.side, p.pin, act ? "switch" : "img")}${act} aria-label="${esc(`${p.label ?? p.id}: ${p.info}`)}">`;
    out.push(g);
    switch (p.type) {
      case "antenna":
        out.push(`<rect class="hit" x="${p.x}" y="${p.y}" width="${w}" height="${h}" rx="4"/>`);
        out.push(meander(p.x, p.y, w, h, h > w));
        break;
      case "ufl":
        out.push(`<circle class="ufl-ring" cx="${p.x}" cy="${p.y}" r="10"/><circle class="ufl-pin" cx="${p.x}" cy="${p.y}" r="3.5"/>`);
        break;
      case "chip": {
        out.push(`<rect class="chip-glow" x="${p.x - 5}" y="${p.y - 5}" width="${w + 10}" height="${h + 10}" rx="7"/>`);
        out.push(`<rect class="chip-body" x="${p.x}" y="${p.y}" width="${w}" height="${h}" rx="3"/>`);
        for (let i = 0; i < 8; i++) {
          const o = 6 + i * ((w - 12) / 7);
          out.push(`<rect class="lead" x="${n(p.x + o - 1.5)}" y="${p.y - 3}" width="3" height="3"/><rect class="lead" x="${n(p.x + o - 1.5)}" y="${p.y + h}" width="3" height="3"/>`);
          out.push(`<rect class="lead" x="${p.x - 3}" y="${n(p.y + o - 1.5)}" width="3" height="3"/><rect class="lead" x="${p.x + w}" y="${n(p.y + o - 1.5)}" width="3" height="3"/>`);
        }
        out.push(`<circle class="pin1" cx="${p.x + 6}" cy="${p.y + 6}" r="2"/>`);
        const cx = p.x + w / 2;
        const cy = p.y + h / 2;
        text({ x: cx, y: cy - 5, s: p.label ?? "", cls: "chip-label", pt: { x: cx - 5, y: cy } });
        if (p.sub && p.side === "tlsr") text({ x: cx, y: cy + 8, s: p.sub, cls: "chip-sub", pt: { x: cx + 8, y: cy } });
        const note = { x: cx, y: p.y + h + 14, pt: { x: p.x + w + 13, y: cy } };
        if (p.sub && p.side !== "tlsr") text({ ...note, s: p.sub, cls: "ghost-note", pt: null });
        if (p.side === "tlsr") {
          out.push(`<rect class="wake-ring" x="${p.x - 9}" y="${p.y - 9}" width="${w + 18}" height="${h + 18}" rx="10"/>`);
          text({ ...note, s: "emulated", cls: "live-note", pt: { x: p.x - 12, y: cy } });
          text({ ...note, s: "no power", cls: "off-note", pt: { x: p.x - 12, y: cy } });
          text({ ...note, s: "asleep", cls: "sleep-note", pt: { x: p.x - 12, y: cy } });
          text({ x: cx, y: p.y - 16, s: "woke", cls: "wake-note", pt: { x: p.x + w + 26, y: cy } });
        }
        break;
      }
      case "soic":
        out.push(`<rect class="chip-body" x="${p.x}" y="${p.y}" width="${w}" height="${h}" rx="2"/>`);
        for (let i = 0; i < 4; i++) {
          const yy = p.y + 7 + i * ((h - 14) / 3);
          out.push(`<rect class="lead" x="${p.x - 5}" y="${n(yy - 2)}" width="5" height="4"/><rect class="lead" x="${p.x + w}" y="${n(yy - 2)}" width="5" height="4"/>`);
        }
        text({ x: p.x + w / 2, y: p.y + h / 2, s: p.label ?? "", cls: "chip-sub", rot: -90 });
        break;
      case "sot":
        out.push(`<rect class="chip-body" x="${p.x}" y="${p.y}" width="${w}" height="${h}" rx="2"/>`);
        for (const dx of [0.2, 0.5, 0.8]) out.push(`<rect class="lead" x="${n(p.x + w * dx - 2)}" y="${p.y + h}" width="4" height="4"/>`);
        for (const dx of [0.25, 0.75]) out.push(`<rect class="lead" x="${n(p.x + w * dx - 2)}" y="${p.y - 4}" width="4" height="4"/>`);
        text({ x: p.x + w / 2, y: p.y + h + 13, s: p.label ?? "", cls: "silk small", upright: "end" });
        break;
      case "xtal":
        out.push(`<rect class="can" x="${p.x}" y="${p.y}" width="${w}" height="${h}" rx="3"/>`);
        text({ x: p.x + w / 2, y: p.y + h / 2, s: p.label ?? "", cls: "can-label" });
        break;
      case "button":
        out.push(`<rect class="btn-body" x="${p.x}" y="${p.y}" width="${w}" height="${h}" rx="3"/><circle class="btn-cap" cx="${p.x + w / 2}" cy="${p.y + h / 2}" r="${Math.min(w, h) / 2 - 5}"/>`);
        text({ x: p.x + w / 2, y: p.y + h + 11, s: p.label ?? "", cls: "silk", pt: { x: p.x + w / 2, y: p.y - 6, anchor: "start" } });
        break;
      case "back":
        out.push(`<rect class="back" x="${p.x}" y="${p.y}" width="${w}" height="${h}" rx="3"/>`);
        text({ x: p.x + w / 2, y: p.y + h / 2, s: p.label ?? "", cls: "silk small" });
        break;
      case "dip": {
        const poles = p.poles ?? 5;
        out.push(`<rect class="dip-body" x="${p.x}" y="${p.y}" width="${w}" height="${h}" rx="3"/>`);
        const pw = (w - 8) / poles;
        for (let i = 0; i < poles; i++) {
          const x = p.x + 4 + i * pw;
          out.push(`<rect class="dip-slot" x="${n(x + 1.5)}" y="${p.y + 4}" width="${n(pw - 3)}" height="${h - 13}" rx="1.5"/><rect class="dip-knob" x="${n(x + 2.5)}" y="${n(p.y + 4 + (h - 13) / 2 - 3)}" width="${n(pw - 5)}" height="6" rx="1"/>`);
          text({ x: x + pw / 2, y: p.y + h - 4.5, s: String(i + 1), cls: "dip-num" });
        }
        text({ x: p.x + w / 2, y: p.y - 9, s: "1·2 SWS  3·4 ESP", cls: "silk small", pt: null });
        break;
      }
      case "switch": {
        out.push(`<rect class="hit" x="${p.x - 4}" y="${p.y - 4}" width="${w + 8}" height="${h + 8}" rx="4"/>`);
        out.push(`<rect class="sw-body" x="${p.x}" y="${p.y}" width="${w}" height="${h}" rx="${h / 2}"/>`);
        out.push(`<circle class="sw-knob" cx="${p.x + w - h / 2}" cy="${p.y + h / 2}" r="${h / 2 - 2.5}"/>`);
        text({ x: p.x + w / 2, y: p.y + h + 10, s: p.label ?? "", cls: "silk small", upright: "end" });
        break;
      }
      case "usbc":
        out.push(`<rect class="usb-shell" x="${p.x}" y="${p.y}" width="${w + 8}" height="${h}" rx="12"/><rect class="usb-mouth" x="${p.x + 22}" y="${p.y + 14}" width="${w - 14}" height="${h - 28}" rx="8"/><rect class="usb-tongue" x="${p.x + 32}" y="${p.y + 28}" width="${w - 40}" height="${h - 56}" rx="2"/>`);
        text({ x: p.x + w / 2, y: p.y + h + 12, s: p.label ?? "", cls: "silk small", pt: { x: p.x + w / 2, y: p.y - 8, anchor: "start" } });
        break;
      case "led": {
        const c = LED_COLOURS[p.color ?? "green"];
        out.push(`<circle class="led-glow" cx="${p.x}" cy="${p.y}" r="46" fill="url(#glow-${p.color})" opacity="0"/>`);
        out.push(`<rect class="led-pad" x="${p.x - 11}" y="${p.y - 5.5}" width="5" height="11" rx="1"/><rect class="led-pad" x="${p.x + 6}" y="${p.y - 5.5}" width="5" height="11" rx="1"/>`);
        out.push(`<rect class="led-body" x="${p.x - 7}" y="${p.y - 4.5}" width="14" height="9" rx="1.5" style="--led:${c}"/>`);
        out.push(`<rect class="led-die" x="${p.x - 2.5}" y="${p.y - 2.5}" width="5" height="5" rx="1" fill="${c}" opacity=".35"/>`);
        text({ x: p.x, y: p.y + 16, s: p.label ?? "", cls: p.side === "tlsr" ? "silk" : "silk small", upright: "end" });
        if (p.pin === "PD4" && info.ours) text({ x: p.x, y: p.y + 28, s: "unused by Outglow", cls: "unused-note", pt: { x: p.x + 17, y: p.y } });
        break;
      }
    }
    out.push(`</g>`);
  }
  const pads = d.pads;
  pads.pins.forEach((p, i) => {
    const x = pads.x0 + i * pads.pitch;
    const id = `pad-${p.name}`;
    tips.set(id, { title: `Pad ${p.name}`, info: p.info, mark: p.mark, ...(p.pin ? { pin: p.pin } : {}) });
    out.push(`<g class="pad kind-${p.kind}"${tipAttrs(id, p.kind, p.pin)} aria-label="${esc(`Pad ${p.name}: ${p.info}`)}"><rect class="pad-cu" x="${n(x - pads.w / 2)}" y="${n(pads.y - pads.h / 2)}" width="${pads.w}" height="${pads.h}" rx="2"/>`);
    text({ x, y: pads.y + pads.h / 2 + 9, s: p.name, cls: "silk small", upright: "end" });
    out.push(`</g>`);
  });
  for (const h of d.headers) {
    h.pins.forEach((p, i) => {
      const x = h.x0 + i * h.pitch;
      const id = `${h.id}-${i}`;
      const what = p.kind === "tlsr" ? `${p.silk} = ${p.pin}` : p.kind === "esp" ? `${p.silk}, ESP32-C3 ${p.esp}` : p.silk;
      tips.set(id, { title: `Header pin ${what}`, info: p.info, mark: p.mark, ...(p.pin ? { pin: p.pin } : {}) });
      const sq = i === 0 ? `<rect class="hp-cu" x="${n(x - 7.5)}" y="${n(h.y - 7.5)}" width="15" height="15" rx="1.5"/>` : `<circle class="hp-cu" cx="${n(x)}" cy="${h.y}" r="7.5"/>`;
      out.push(`<g class="hp kind-${p.kind}"${tipAttrs(id, p.kind, p.pin)} aria-label="${esc(`Header pin ${what}: ${p.info}`)}">${sq}<circle class="hp-hole" cx="${n(x)}" cy="${h.y}" r="3.6"/>`);
      text({ x, y: h.label, s: p.silk, cls: `silk hp-label kind-${p.kind}`, anchor: h.anchor, rot: -90, upright: h.anchor });
      out.push(`</g>`);
    });
  }
  const ext = buttons(d, info, tips, text);
  out.push(ext.svg);
  text({ x: 420, y: 72, s: d.silk, cls: "silk title", anchor: "middle", pt: null });
  const defs = (["red", "green", "blue"] as const)
    .map((c) => `<radialGradient id="glow-${c}"><stop offset="0" stop-color="#fff" stop-opacity=".95"/><stop offset=".18" stop-color="${LED_COLOURS[c]}" stop-opacity=".9"/><stop offset=".5" stop-color="${LED_COLOURS[c]}" stop-opacity=".28"/><stop offset="1" stop-color="${LED_COLOURS[c]}" stop-opacity="0"/></radialGradient>`)
    .join("");
  const pad = 12;
  const below = ext.below;
  const vb = portrait ? `${-pad - below} ${-pad} ${H + below + 2 * pad} ${W + 2 * pad}` : `${-pad} ${-pad} ${W + 2 * pad} ${H + below + 2 * pad}`;
  const tr = portrait ? ` transform="translate(${H} 0) rotate(90)"` : "";
  const svg = `<svg class="board-svg ${portrait ? "portrait" : "landscape"}" viewBox="${vb}" role="group" aria-label="${esc(`Drawing of the ${d.title}`)}"><defs>${defs}</defs><g${tr}>${out.join("")}</g></svg>`;
  return { svg, tips };
}

// Push buttons off the board for the header pins an image reads as buttons
// (info.buttons): each wired from its header hole down to a tact switch and
// from there to a GND pin of the same header. Only for a header along the
// bottom edge; the room they take below the board.
function buttons(d: BoardData, info: ImageInfo, tips: Map<string, Tip>, text: (t: Text) => void): { svg: string; below: number } {
  const [, H] = d.size;
  const out: string[] = [];
  const at: { x: number; y: number; p: HeaderPin }[] = [];
  let gnd: { x: number; y: number } | null = null;
  for (const h of d.headers) {
    if (h.y < H / 2) continue;
    h.pins.forEach((p, i) => {
      const x = h.x0 + i * h.pitch;
      if (p.pin && info.buttons?.includes(p.pin)) at.push({ x, y: h.y, p });
    });
    if (at.length) {
      const g = h.pins.map((p, i) => ({ p, x: h.x0 + i * h.pitch })).filter((q) => q.p.kind === "gnd");
      const near = g.sort((a, b) => Math.abs(a.x - at[0]!.x) - Math.abs(b.x - at[0]!.x))[0];
      if (near) gnd = { x: near.x, y: h.y };
      break;
    }
  }
  if (!at.length || !gnd) return { svg: "", below: 0 };
  const g0 = gnd as { x: number; y: number };
  const size = 22;
  const gap = 48;
  const jog = H + 8;
  const top = H + 20;
  const rail = top + size + 14;
  const mid = (at[0]!.x + at.at(-1)!.x) / 2;
  const bx = at.map((_, i) => mid + (i - (at.length - 1) / 2) * gap);
  out.push(`<g class="ext">`);
  out.push(`<path class="ext-wire gnd" d="M${n(g0.x)} ${n(g0.y)} V${n(rail)} H${n(Math.max(...bx))}"/>`);
  at.forEach((b, i) => {
    const x = bx[i]!;
    out.push(`<path class="ext-wire sig" d="M${n(b.x)} ${n(b.y)} V${n(jog)} H${n(x)} V${n(top)}"/><path class="ext-wire gnd" d="M${n(x)} ${n(top + size)} V${n(rail)}"/>`);
    out.push(`<circle class="ext-dot" cx="${n(x)}" cy="${n(rail)}" r="2.2"/><circle class="ext-dot sig" cx="${n(b.x)}" cy="${n(b.y)}" r="2.6"/>`);
  });
  out.push(`<circle class="ext-dot" cx="${n(g0.x)}" cy="${n(g0.y)}" r="2.6"/>`);
  text({ x: g0.x + 6, y: rail - 6, s: "GND", cls: "ext-label", anchor: "start", pt: { x: g0.x + 10, y: rail - 10, anchor: "middle" } });
  at.forEach((b, i) => {
    const x = bx[i]!;
    const id = `ext-${b.p.pin}`;
    tips.set(id, {
      title: `Push button on ${b.p.silk} (${b.p.pin})`,
      info: `Not on the board: a button from the header pin ${b.p.silk} to GND, which this image reads active low against its 10 k pull-up and wakes on. Press and hold it with the mouse, a finger, Space or Enter.`,
      mark: "I",
      pin: b.p.pin!,
    });
    out.push(`<g class="ext-btn"${tipAttrs(id, "tlsr", b.p.pin, "button")} data-press="${esc(b.p.pin!)}" aria-label="${esc(`Push button on ${b.p.silk} (${b.p.pin}) to GND: hold to press`)}">`);
    out.push(`<rect class="hit" x="${n(x - size / 2 - 6)}" y="${n(top - 6)}" width="${size + 12}" height="${size + 12}" rx="5"/>`);
    out.push(`<rect class="ext-body" x="${n(x - size / 2)}" y="${top}" width="${size}" height="${size}" rx="3"/>`);
    for (const [dx, dy] of [[1.5, 1.5], [size - 4.5, 1.5], [1.5, size - 4.5], [size - 4.5, size - 4.5]] as const) out.push(`<rect class="ext-corner" x="${n(x - size / 2 + dx)}" y="${n(top + dy)}" width="3" height="3" rx=".6"/>`);
    out.push(`<circle class="ext-cap" cx="${n(x)}" cy="${n(top + size / 2)}" r="7"/>`);
    out.push(`</g>`);
    text({ x: x + size / 2 + 4, y: top + size / 2, s: b.p.pin!, cls: "ext-label pin", anchor: "start", pt: { x: x + size / 2 + 6, y: top + size / 2, anchor: "middle" } });
  });
  out.push(`</g>`);
  return { svg: out.join(""), below: rail + 14 - H };
}

export function drawBoard(host: HTMLElement, d: BoardData, info: ImageInfo): BoardView {
  host.replaceChildren();
  const wrap = document.createElement("div");
  wrap.className = "board";
  const stage = document.createElement("div");
  stage.className = "board-stage";
  const tip = document.createElement("div");
  tip.className = "board-tip";
  tip.hidden = true;
  tip.setAttribute("role", "tooltip");
  tip.id = `tip-${d.id}`;
  const cap = document.createElement("p");
  cap.className = "board-note";
  cap.textContent = d.note;
  wrap.append(stage, tip, cap);
  host.append(wrap);

  let tips = new Map<string, Tip>();
  let portrait: boolean | null = null;
  let leds: { el: SVGGElement; glow: SVGElement; die: SVGElement; idx: number | null }[] = [];
  let shown: Element | null = null;
  let pinned = false;
  let last: Frame | null = null;
  let highlighted: string | null = null;
  const pinListeners: ((pin: string | null) => void)[] = [];
  const actionListeners: ((a: BoardAction) => void)[] = [];
  const held = new Map<number, 0 | 1>();
  let switches: SVGGElement[] = [];
  let sleepNote: SVGTextElement | null = null;
  let wakeNote: SVGTextElement | null = null;
  let wakes = -1;
  let woke: ReturnType<typeof setTimeout> | null = null;
  const pressed = new Set<number>();
  const act = (a: BoardAction): void => {
    for (const f of actionListeners) f(a);
  };
  const powered = (): boolean => (last?.obs[O.power] ?? 1) === 1;
  // A pin of the TLSR8258 the firmware reads: one it can be held at from outside.
  const input = (pin: string | undefined): number | null => {
    const i = pin ? pinIndex(pin) : null;
    if (i === null || !last) return null;
    return readPins(last.pins)[i]?.func === FUNC.gpioIn ? i : null;
  };

  const draw = (p: boolean): void => {
    if (p === portrait) return;
    portrait = p;
    const r = render(d, info, p);
    tips = r.tips;
    stage.innerHTML = r.svg;
    switches = [...stage.querySelectorAll<SVGGElement>("g[data-act='power']")];
    sleepNote = stage.querySelector<SVGTextElement>(".sleep-note");
    wakeNote = stage.querySelector<SVGTextElement>(".wake-note");
    leds = [...stage.querySelectorAll<SVGGElement>("g.led")].map((el) => ({
      el,
      glow: el.querySelector<SVGElement>(".led-glow")!,
      die: el.querySelector<SVGElement>(".led-die")!,
      idx: el.dataset.pin ? pinIndex(el.dataset.pin) : null,
    }));
    hide();
    highlight(highlighted);
    markHeld();
    if (last) update(last);
  };

  const markHeld = (): void => {
    for (const g of stage.querySelectorAll<SVGElement>("[data-pin]")) {
      const i = pinIndex(g.dataset.pin ?? "");
      const h = i === null ? undefined : held.get(i);
      g.classList.toggle("held", h !== undefined);
      if (h !== undefined) g.dataset.held = String(h);
    }
  };

  const live = (pin: string | undefined): string => {
    if (!pin || !last) return "";
    if (!powered()) return pin === "RESETB" ? "" : "no power";
    const h = pinIndex(pin);
    if (h !== null && held.has(h)) return `held ${held.get(h) ? "high" : "low"} from outside`;
    const i = pinIndex(pin);
    if (i === null) return "";
    const v = last.obs[O.pins + i] ?? 0;
    return v <= 0.001 ? "now low" : v >= 0.999 ? "now high" : `now driven ${(v * 100).toFixed(1)} % of the time`;
  };

  const place = (el: Element): void => {
    const t = tips.get((el as SVGElement).dataset.tip ?? "");
    if (!t) return;
    const state = live(t.pin);
    tip.innerHTML = "";
    const h = document.createElement("strong");
    h.textContent = t.title;
    const p = document.createElement("span");
    p.textContent = t.info;
    const m = document.createElement("small");
    m.textContent = `[${t.mark}] ${MARKS[t.mark]}`;
    tip.append(h, p);
    if (state) {
      const s = document.createElement("em");
      s.textContent = state;
      tip.append(s);
    }
    tip.append(m);
    const acts = actionsOf(el, t);
    const idx = t.pin ? pinIndex(t.pin) : null;
    if (idx !== null && el.classList.contains("hp") && powered() && input(t.pin) === null && !held.has(idx)) {
      const n = document.createElement("small");
      n.textContent = "Not a GPIO input of this image now: nothing to hold.";
      tip.append(n);
    }
    if (acts.length) {
      const row = document.createElement("span");
      row.className = "tip-acts";
      for (const [label, a] of acts) {
        const b = document.createElement("button");
        b.type = "button";
        b.className = "small";
        b.textContent = label;
        b.addEventListener("click", (e) => {
          e.stopPropagation();
          act(a);
          if (shown) place(shown);
        });
        row.append(b);
      }
      tip.append(row);
    }
    tip.hidden = false;
    const box = wrap.getBoundingClientRect();
    const r = el.getBoundingClientRect();
    const tw = tip.offsetWidth;
    const th = tip.offsetHeight;
    let x = r.left + r.width / 2 - box.left - tw / 2;
    x = Math.max(4, Math.min(box.width - tw - 4, x));
    let y = r.top - box.top - th - 10;
    if (y < 0) y = r.bottom - box.top + 10;
    tip.style.transform = `translate(${Math.round(x)}px, ${Math.round(y)}px)`;
    el.setAttribute("aria-describedby", tip.id);
  };

  // What the element lets one do, for the buttons of its tip and for Enter.
  function actionsOf(el: Element, t: Tip): [string, BoardAction][] {
    if ((el as SVGElement).dataset.act === "power") return [[powered() ? "Switch the supply off" : "Switch the supply on", { type: "power", on: !powered() }]];
    if ((el as SVGElement).dataset.press) return [];
    if (t.pin === "RESETB") return powered() ? [["Pull RST low and let go", { type: "reset" }]] : [];
    const i = input(t.pin);
    if (i === null || !powered()) return [];
    return held.has(i) ? [["Let go", { type: "hold", pin: i, level: -1 }]] : [["Hold to GND", { type: "hold", pin: i, level: 0 }]];
  }

  function show(el: Element): void {
    shown?.classList.remove("active");
    shown = el;
    el.classList.add("active");
    place(el);
    const pin = (el as SVGElement).dataset.pin ?? null;
    for (const f of pinListeners) f(pin);
  }

  function hide(): void {
    shown?.classList.remove("active");
    shown?.removeAttribute("aria-describedby");
    if (shown) for (const f of pinListeners) f(null);
    shown = null;
    pinned = false;
    tip.hidden = true;
  }

  const target = (e: Event): Element | null => (e.target as Element | null)?.closest?.("[data-tip]") ?? null;
  stage.addEventListener("pointerover", (e) => {
    if (pinned || e.pointerType === "touch") return;
    const t = target(e);
    if (t && t !== shown) show(t);
  });
  stage.addEventListener("pointerleave", () => {
    if (!pinned) hide();
  });
  stage.addEventListener("click", (e) => {
    const t = target(e);
    if (!t) return hide();
    if ((t as SVGElement).dataset.act === "power") act({ type: "power", on: !powered() });
    if ((t as SVGElement).dataset.press) return show(t);
    if (t === shown && pinned) return hide();
    show(t);
    pinned = true;
  });
  stage.addEventListener("focusin", (e) => {
    const t = target(e);
    if (t) show(t);
  });
  stage.addEventListener("focusout", () => {
    if (!pinned) hide();
  });
  const onKey = (e: KeyboardEvent): void => {
    if (e.key === "Escape") hide();
  };
  stage.addEventListener("keydown", (e) => {
    if (e.key !== "Enter" && e.key !== " ") return;
    const t = target(e);
    const tp = t && tips.get((t as SVGElement).dataset.tip ?? "");
    const a = t && tp ? actionsOf(t, tp)[0] : undefined;
    if (!a) return;
    e.preventDefault();
    act(a[1]);
    if (shown) place(shown);
  });
  document.addEventListener("keydown", onKey);
  // A push button off the board: held while the pointer or the key is down.
  const pressPin = (e: Event): number | null => {
    const g = (e.target as Element | null)?.closest?.("[data-press]") as SVGElement | null;
    return g ? pinIndex(g.dataset.press ?? "") : null;
  };
  const press = (i: number, down: boolean): void => {
    if (down === pressed.has(i) || (down && !powered())) return;
    if (down) pressed.add(i);
    else pressed.delete(i);
    act({ type: "hold", pin: i, level: down ? 0 : -1 });
  };
  const releaseAll = (): void => {
    for (const i of [...pressed]) press(i, false);
  };
  stage.addEventListener("pointerdown", (e) => {
    const i = pressPin(e);
    if (i === null) return;
    e.preventDefault();
    (e.target as Element).setPointerCapture?.(e.pointerId);
    press(i, true);
  });
  stage.addEventListener("pointerup", releaseAll);
  stage.addEventListener("pointercancel", releaseAll);
  stage.addEventListener("lostpointercapture", releaseAll);
  stage.addEventListener("keydown", (e) => {
    const i = pressPin(e);
    if (i === null || (e.key !== " " && e.key !== "Enter")) return;
    e.preventDefault();
    if (!e.repeat) press(i, true);
  });
  stage.addEventListener("keyup", (e) => {
    const i = pressPin(e);
    if (i !== null && (e.key === " " || e.key === "Enter")) press(i, false);
  });
  stage.addEventListener("focusout", releaseAll);
  const onOutside = (e: PointerEvent): void => {
    if (!wrap.contains(e.target as Node)) hide();
  };
  document.addEventListener("pointerdown", onOutside);

  const ro = new ResizeObserver(() => draw(host.clientWidth < 520));
  ro.observe(host);
  draw(host.clientWidth < 520);

  function highlight(pin: string | null): void {
    highlighted = pin;
    for (const el of stage.querySelectorAll(".hl")) el.classList.remove("hl");
    if (!pin) return;
    for (const el of stage.querySelectorAll(`[data-pin="${CSS.escape(pin)}"]`)) el.classList.add("hl");
  }

  function update(f: Frame): void {
    last = f;
    for (const l of leds) {
      const v = l.idx === null ? 0 : Math.max(0, Math.min(1, f.obs[O.pins + l.idx] ?? 0));
      l.el.dataset.level = v.toFixed(4);
      l.glow.setAttribute("opacity", v.toFixed(4));
      l.die.setAttribute("opacity", (0.35 + 0.65 * v).toFixed(3));
      l.el.classList.toggle("lit", v > 0.02);
    }
    const on = (f.obs[O.power] ?? 1) === 1;
    const sleep = on ? kindOf(f.obs[O.sleep] ?? -1) : null;
    stage.classList.toggle("asleep", sleep !== null);
    if (sleep) stage.dataset.sleep = sleep;
    else delete stage.dataset.sleep;
    if (sleepNote && sleep) sleepNote.textContent = SLEEP_SHORT[sleep];
    stage.title = sleep ? `The TLSR8258 is asleep: ${SLEEP_LABEL[sleep].toLowerCase()}` : "";
    const n = f.obs[O.wakes] ?? 0;
    if (wakes >= 0 && n > wakes) {
      const by = wakeText(f.obs[O.wakeSource] ?? 0);
      if (wakeNote) wakeNote.textContent = `woke: ${by}`;
      stage.dataset.wake = by;
      stage.classList.remove("woke");
      void stage.getBoundingClientRect();
      stage.classList.add("woke");
      if (woke) clearTimeout(woke);
      woke = setTimeout(() => stage.classList.remove("woke"), 1100);
    }
    wakes = n;
    const flipped = stage.classList.contains("unpowered") === on;
    stage.classList.toggle("running", on && !f.paused && !f.hidden);
    stage.classList.toggle("unpowered", !on);
    for (const g of switches) {
      if (g.getAttribute("aria-checked") !== String(on)) g.setAttribute("aria-checked", String(on));
    }
    if (shown && !tip.hidden && flipped) place(shown);
    else if (shown && !tip.hidden) {
      const em = tip.querySelector("em");
      const t = tips.get((shown as SVGElement).dataset.tip ?? "");
      if (em && t) em.textContent = live(t.pin);
    }
  }

  return {
    update,
    highlight,
    onPin(cb) {
      pinListeners.push(cb);
    },
    onAction(cb) {
      actionListeners.push(cb);
    },
    showHold(pin, level) {
      if (level === -1) held.delete(pin);
      else held.set(pin, level);
      markHeld();
      if (shown && !tip.hidden) place(shown);
    },
    destroy() {
      if (woke) clearTimeout(woke);
      ro.disconnect();
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("pointerdown", onOutside);
      host.replaceChildren();
    },
  };
}
