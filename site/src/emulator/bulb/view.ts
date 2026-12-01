// A bulb drawn for an image of a bulb board: a filament bulb for the
// dimmable and tunable white ones, a frosted globe for the colour ones, lit
// in the colour and as bright as its PWM channels make it (model.ts), on a
// dark wall that its light falls on; beside it a bar per channel with what
// it lights and where. An image whose board the page does not know gets the
// bars of the six PWM channels alone.
import type { EmuBoard, EmuChannel } from "../boards.gen.ts";
import { O } from "../protocol.ts";
import type { Frame } from "../status.ts";
import type { View } from "../view.ts";
import { channelLinear, describeLight, encode, hexOf, lightOf, roleName, sharesOf, DIMM_MIREDS, type Rgb } from "./model.ts";

const SVG = "http://www.w3.org/2000/svg";

export function filament(kind: string): boolean {
  return kind === "outglow-dimm" || kind === "outglow-tw";
}

function swatch(c: EmuChannel): string {
  return hexOf(channelLinear(c).map((v) => Math.round(encode(v))) as unknown as Rgb);
}

const kelvin = (mireds: number): number => Math.round(1e6 / mireds / 10) * 10;

function sourceNote(b: EmuBoard): string {
  const whites = b.channels.filter((c) => c.role === "warm" || c.role === "cold");
  const parts = whites.map((c) => `${roleName(c, b)} ${c.mireds ? `${kelvin(c.mireds)} K` : `${kelvin(DIMM_MIREDS)} K (assumed: the profile does not tell)`}`);
  if (b.channels.some((c) => c.role === "r")) parts.push("red, green and blue as the sRGB primaries");
  return `The light is computed from the PWM channels with the board's table (${parts.join("; ")}): an approximation for the eye, not a measurement.`;
}

interface Row {
  el: HTMLElement;
  bar: HTMLElement;
  value: HTMLElement;
  pin: string | null;
}

function rows(list: HTMLElement, items: { label: string; meta: string; colour: string; pin: string | null }[], onPin: (pin: string | null) => void): Row[] {
  return items.map((it) => {
    const el = document.createElement("li");
    el.className = "bulb-ch";
    if (it.pin) el.dataset.pin = it.pin;
    el.style.setProperty("--ch", it.colour);
    el.innerHTML = `<span class="bulb-ch-dot" aria-hidden="true"></span><span class="bulb-ch-name"></span><span class="bulb-ch-value">0 %</span><span class="meter"><i></i></span><span class="bulb-ch-meta"></span>`;
    el.querySelector(".bulb-ch-name")!.textContent = it.label;
    el.querySelector(".bulb-ch-meta")!.textContent = it.meta;
    el.addEventListener("pointerenter", () => onPin(it.pin));
    el.addEventListener("pointerleave", () => onPin(null));
    list.append(el);
    return { el, bar: el.querySelector<HTMLElement>(".meter > i")!, value: el.querySelector<HTMLElement>(".bulb-ch-value")!, pin: it.pin };
  });
}

const pct = (v: number): string => `${(v * 100).toFixed(v > 0 && v < 0.1 ? 1 : 0)} %`;

function glassPath(): string {
  return "M100 18c-39 0-66 28-66 63 0 22 10 37 23 50 9 9 14 18 15 30l1 9h54l1-9c1-12 6-21 15-30 13-13 23-28 23-50 0-35-27-63-66-63z";
}

function filamentPaths(): string {
  return [
    "M84 172V108l-12-20",
    "M116 172V108l12-20",
    "M72 88c4-7 8 7 12 0s8 7 12 0 8 7 12 0 8 7 12 0 8 7 8 0",
    "M78 98c4-6 7 6 11 0s7 6 11 0 7 6 11 0 7 6 11 0",
  ]
    .map((d) => `<path d="${d}"/>`)
    .join("");
}

function drawSvg(kind: "filament" | "globe"): string {
  const threads = [0, 1, 2, 3].map((i) => `<rect x="70" y="${186 + i * 9}" width="60" height="5" rx="2.5"/>`).join("");
  const inner =
    kind === "filament"
      ? `<g class="bulb-wire">${filamentPaths()}</g><g class="bulb-filament">${filamentPaths()}</g>`
      : `<ellipse class="bulb-diffuse" cx="100" cy="82" rx="52" ry="50"/>`;
  return `
    <defs>
      <radialGradient id="bulb-wall" cx="50%" cy="34%" r="70%"><stop offset="0" style="stop-color:var(--glow);stop-opacity:.55"/><stop offset=".45" style="stop-color:var(--glow);stop-opacity:.16"/><stop offset="1" style="stop-color:var(--glow);stop-opacity:0"/></radialGradient>
      <radialGradient id="bulb-halo"><stop offset="0" style="stop-color:var(--core);stop-opacity:.95"/><stop offset=".3" style="stop-color:var(--glow);stop-opacity:.55"/><stop offset=".62" style="stop-color:var(--glow);stop-opacity:.14"/><stop offset="1" style="stop-color:var(--glow);stop-opacity:0"/></radialGradient>
      <radialGradient id="bulb-core" cx="50%" cy="45%" r="62%"><stop offset="0" style="stop-color:var(--core)"/><stop offset=".55" style="stop-color:var(--glow);stop-opacity:.92"/><stop offset="1" style="stop-color:var(--glow);stop-opacity:.7"/></radialGradient>
      <linearGradient id="bulb-metal" x1="0" x2="1"><stop offset="0" stop-color="#6b6e73"/><stop offset=".35" stop-color="#d9dce0"/><stop offset=".6" stop-color="#9a9ea4"/><stop offset="1" stop-color="#55585c"/></linearGradient>
      <filter id="bulb-blur" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="2.2"/></filter>
    </defs>
    <rect class="bulb-room" x="-110" y="-20" width="420" height="270" rx="0"/>
    <rect class="bulb-wall" x="-110" y="-20" width="420" height="270" fill="url(#bulb-wall)"/>
    <circle class="bulb-halo" cx="100" cy="88" r="118" fill="url(#bulb-halo)"/>
    <path class="bulb-glass" d="${glassPath()}"/>
    <path class="bulb-lit" d="${glassPath()}" fill="url(#bulb-core)"/>
    ${inner}
    <path class="bulb-glass-edge" d="${glassPath()}"/>
    <path class="bulb-shine" d="M60 60c6-18 20-29 36-32"/>
    <rect class="bulb-collar" x="66" y="176" width="68" height="12" rx="3"/>
    <g class="bulb-thread" fill="url(#bulb-metal)">${threads}</g>
    <path class="bulb-tip" d="M84 222h32l-6 10h-20z"/>`;
}

export function drawBulb(host: HTMLElement, board: EmuBoard, onPinOut: (pin: string | null) => void): View {
  host.replaceChildren();
  const shape = filament(board.kind) ? "filament" : "globe";
  const wrap = document.createElement("div");
  wrap.className = "bulb";
  const stage = document.createElement("div");
  stage.className = "bulb-stage";
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", "-110 -20 420 270");
  svg.setAttribute("class", `bulb-svg ${shape}`);
  svg.setAttribute("role", "img");
  svg.innerHTML = drawSvg(shape);
  const label = document.createElement("p");
  label.className = "bulb-label";
  label.setAttribute("aria-live", "off");
  stage.append(svg, label);
  const side = document.createElement("div");
  side.className = "bulb-side";
  const head = document.createElement("p");
  head.className = "pins-sub";
  head.textContent = "PWM channels of the board";
  const list = document.createElement("ul");
  list.className = "bulb-chs";
  side.append(head, list);
  const note = document.createElement("p");
  note.className = "board-note";
  note.textContent = sourceNote(board);
  wrap.append(stage, side, note);
  host.append(wrap);

  let onPin = onPinOut;
  const chRows = rows(
    list,
    board.channels.map((c) => ({
      label: roleName(c, board),
      meta: `PWM${c.pwm}${c.invert ? "_N" : ""} on ${c.pin}${c.mireds ? `, ${kelvin(c.mireds)} K` : ""}`,
      colour: swatch(c),
      pin: c.pin,
    })),
    (pin) => onPin(pin),
  );
  let last = "";
  return {
    update(f: Frame) {
      const shares = sharesOf(board.channels, f.obs);
      const l = lightOf(board.channels, shares);
      const seen = encode(l.intensity) / 255;
      const key = `${l.rgb.join(",")}|${seen.toFixed(3)}|${shares.map((s) => s.toFixed(4)).join(",")}`;
      if (key === last) return;
      last = key;
      const glow = hexOf(l.rgb);
      const core = hexOf(l.rgb.map((v) => Math.round(v + (255 - v) * Math.min(0.75, 0.25 + 0.55 * seen))) as unknown as Rgb);
      svg.style.setProperty("--glow", glow);
      svg.style.setProperty("--core", core);
      svg.style.setProperty("--seen", seen.toFixed(3));
      svg.dataset.rgb = l.rgb.join(",");
      svg.dataset.shares = shares.map((v) => v.toFixed(4)).join(",");
      svg.dataset.intensity = l.intensity.toFixed(4);
      svg.dataset.kelvin = l.kelvin === null ? "" : String(l.kelvin);
      svg.classList.toggle("lit", l.intensity > 0);
      const text = describeLight(l);
      svg.setAttribute("aria-label", `${board.name}: ${text}`);
      label.textContent = l.intensity > 0 ? text.charAt(0).toUpperCase() + text.slice(1) : "Off";
      label.style.setProperty("--glow", l.intensity > 0 ? glow : "transparent");
      chRows.forEach((r, i) => {
        const s = shares[i] ?? 0;
        r.bar.style.width = `${(Math.min(1, s) * 100).toFixed(2)}%`;
        r.value.textContent = pct(s);
        r.el.classList.toggle("off", s <= 0);
      });
    },
    destroy() {
      host.replaceChildren();
    },
    highlight(pin) {
      for (const r of chRows) r.el.classList.toggle("hl", pin !== null && r.pin === pin);
    },
    onPin(cb) {
      onPin = cb;
    },
  };
}

// The six PWM channels alone, for an image of a board the page does not know.
export function drawBars(host: HTMLElement): View {
  host.replaceChildren();
  const wrap = document.createElement("div");
  wrap.className = "bulb bars-only";
  const list = document.createElement("ul");
  list.className = "bulb-chs";
  const note = document.createElement("p");
  note.className = "board-note";
  note.textContent = "The image names no board this page knows, so it cannot tell what each channel lights: the six PWM channels as the firmware drives them.";
  wrap.append(list, note);
  host.append(wrap);
  const chRows = rows(
    list,
    [0, 1, 2, 3, 4, 5].map((ch) => ({ label: `PWM${ch}`, meta: "", colour: "var(--accent)", pin: null })),
    () => {},
  );
  return {
    update(f) {
      chRows.forEach((r, ch) => {
        const s = f.obs[O.duty + ch] ?? 0;
        const on = ((f.obs[O.pwmEn] ?? 0) >> ch) & 1;
        r.bar.style.width = `${(Math.min(1, s) * 100).toFixed(2)}%`;
        r.value.textContent = on ? pct(s) : "off";
        r.el.classList.toggle("off", !on);
      });
    },
    destroy() {
      host.replaceChildren();
    },
  };
}
