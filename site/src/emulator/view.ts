// What the page draws for the running image: the drawing of a development
// board when the image names one, otherwise a lamp lit by the PWM channels.
import { O } from "./protocol.ts";
import type { Frame } from "./status.ts";

export interface ImageInfo {
  board: string | null;
  kind: string;
  devboard: string | null;
  ours: boolean;
}

export interface View {
  update(f: Frame): void;
  destroy(): void;
  highlight?(pin: string | null): void;
  onPin?(cb: (pin: string | null) => void): void;
}

const SVG = "http://www.w3.org/2000/svg";

function lamp(host: HTMLElement): View {
  host.replaceChildren();
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", "0 0 300 200");
  svg.setAttribute("class", "lamp");
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", "A lamp lit as bright as the image drives its PWM channels");
  svg.innerHTML = `
    <defs><radialGradient id="lamp-glow"><stop offset="0" stop-color="#ffd58a"/><stop offset=".55" stop-color="#ffb347" stop-opacity=".55"/><stop offset="1" stop-color="#ffb347" stop-opacity="0"/></radialGradient></defs>
    <circle class="lamp-glow" cx="150" cy="92" r="88" fill="url(#lamp-glow)" opacity="0"/>
    <path class="lamp-glass" d="M150 30a52 52 0 0 1 30 94c-6 5-9 11-9 18v8h-42v-8c0-7-3-13-9-18a52 52 0 0 1 30-94z"/>
    <rect class="lamp-cap" x="128" y="152" width="44" height="22" rx="4"/>
    <text class="lamp-level" x="150" y="194" text-anchor="middle">off</text>`;
  host.append(svg);
  const glow = svg.querySelector(".lamp-glow")!;
  const glass = svg.querySelector<SVGPathElement>(".lamp-glass")!;
  const label = svg.querySelector(".lamp-level")!;
  return {
    update(f) {
      let v = 0;
      for (let ch = 0; ch < 6; ch++) v = Math.max(v, f.obs[O.duty + ch] ?? 0);
      glow.setAttribute("opacity", v.toFixed(3));
      glass.style.setProperty("--lit", v.toFixed(3));
      label.textContent = v > 0.001 ? `${(v * 100).toFixed(0)} %` : "off";
    },
    destroy() {
      host.replaceChildren();
    },
  };
}

export type ViewMaker = (host: HTMLElement, info: ImageInfo) => View;

const DRAWINGS: Record<string, ViewMaker> = {};

export function registerDrawing(name: string, make: ViewMaker): void {
  DRAWINGS[name] = make;
}

export function makeView(host: HTMLElement, info: ImageInfo): View {
  const make = info.devboard ? DRAWINGS[info.devboard] : undefined;
  return make ? make(host, info) : lamp(host);
}
