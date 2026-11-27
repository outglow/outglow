// The strip of numbers under the controls, and the state pill beside the title.
import { O } from "./protocol.ts";

export interface Frame {
  obs: Float64Array;
  pins: Float64Array;
  act?: Float64Array;
  rate: number;
  capacity: number;
  paused: boolean;
  hidden: boolean;
}

export function fmtTime(ms: number): string {
  const s = ms / 1000;
  if (s < 60) return `${s.toFixed(1)} s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m} min ${Math.floor(s % 60).toString().padStart(2, "0")} s`;
  return `${Math.floor(m / 60)} h ${(m % 60).toString().padStart(2, "0")} min`;
}

export const hex4 = (n: number): string => `0x${n.toString(16).padStart(4, "0")}`;

const $ = (id: string): HTMLElement => document.getElementById(id)!;

export class Status {
  private readonly cells = {
    time: $("st-time"),
    speed: $("st-speed"),
    capacity: $("st-capacity"),
    network: $("st-network"),
    frames: $("st-frames"),
    resets: $("st-resets"),
  };
  private readonly pill = $("run-state");
  private readonly strip = $("stats");

  state(kind: "idle" | "loading" | "running" | "paused" | "hidden" | "stopped", text: string): void {
    this.pill.className = `pill ${kind}`;
    this.pill.lastElementChild!.textContent = text;
  }

  update(f: Frame, cpi: number): void {
    const o = f.obs;
    const joined = o[O.joined] === 1;
    this.strip.dataset.now = String(o[O.now] ?? 0);
    this.cells.time.textContent = fmtTime(o[O.now] ?? 0);
    this.cells.speed.textContent = f.paused || f.hidden ? "paused" : `×${f.rate.toFixed(2)}`;
    this.cells.capacity.textContent = `×${f.capacity.toFixed(1)} at cpi ${cpi}`;
    this.cells.network.textContent = joined ? `joined, ${hex4(o[O.short] ?? 0)}` : "not joined";
    this.cells.network.classList.toggle("good", joined);
    this.cells.frames.textContent = `${o[O.frames] ?? 0} (${o[O.dutFrames] ?? 0} sent)`;
    this.cells.resets.textContent = String(o[O.resets] ?? 0);
    if (f.hidden) this.state("hidden", "Paused while the tab is hidden");
    else if (f.paused) this.state("paused", "Paused");
    else this.state("running", joined ? "Running, joined" : "Running, joining…");
  }
}
