// The sleep of the chip under the drawing, for an image that sleeps: the
// state it is in now, the share of its time asleep, the last 60 s as a strip
// coloured by state with its wakes (32 k timer or pin) and its reports, and
// its polls of the parent (MAC Data Request). Hidden until the chip first
// sleeps.
import { O, WAKE_BIT } from "../protocol.ts";
import { fmtTime } from "../status.ts";
import { fmtShare, kindOf, SLEEP_LABEL, sleepShare, Timeline, WINDOW_MS, wakeText, type SleepKind, type Wake } from "./model.ts";

const SVG = "http://www.w3.org/2000/svg";
const DRAW_MS = 250;
const H = 46;
const ROW = { mark: 7, top: 15, bottom: 39 };

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

export const NOTE =
  "The sleep is the emulator's model of the TLSR8258's power management, from the vendor's library and handbook; it is not measured on a board yet.";

export class SleepPanel {
  private readonly line = new Timeline();
  private readonly state: HTMLElement;
  private readonly share: HTMLElement;
  private readonly svg: SVGSVGElement;
  private readonly facts: HTMLElement;
  private drawn = -Infinity;
  private width = 600;
  private seen = false;
  private now = 0;
  private sleep: SleepKind | null = null;
  private since = -1;
  private readonly ro: ResizeObserver;

  constructor(private readonly host: HTMLElement) {
    host.replaceChildren();
    host.hidden = true;
    const head = el("div", "sleep-head");
    this.state = el("span", "sleep-state", "–");
    this.share = el("span", "sleep-share", "");
    head.append(this.state, this.share);
    this.svg = document.createElementNS(SVG, "svg");
    this.svg.setAttribute("class", "sleep-strip");
    this.svg.setAttribute("role", "img");
    this.svg.setAttribute("aria-label", "The chip's state over the last 60 s: asleep or awake, its wakes and its reports");
    const axis = el("div", "sleep-axis");
    axis.append(el("span", "", "60 s ago"), el("span", "", "now"));
    const legend = el("ul", "sleep-legend");
    for (const [cls, text] of [
      ["deep", "deep sleep"],
      ["suspend", "suspend"],
      ["awake", "awake"],
      ["timer", "32 k timer wake"],
      ["pin", "pin wake"],
      ["poll", "poll of the parent"],
      ["report", "report sent"],
    ]) {
      const li = el("li", `lg-${cls}`);
      li.append(el("i"), text!);
      legend.append(li);
    }
    this.facts = el("p", "sleep-facts small");
    host.append(head, this.svg, axis, legend, this.facts, el("p", "sleep-note muted small", NOTE));
    this.ro = new ResizeObserver(() => {
      const w = Math.round(this.svg.clientWidth);
      if (w > 0 && w !== this.width) {
        this.width = w;
        this.draw(true);
      }
    });
    this.ro.observe(this.svg);
  }

  reset(): void {
    this.line.clear();
    this.polls = { n: 0, last: -1 };
    this.seen = false;
    this.drawn = -Infinity;
    this.host.hidden = true;
    this.host.dataset.state = "";
    this.svg.replaceChildren();
  }

  wake(w: Wake): void {
    this.line.add(w);
  }

  report(t: number): void {
    this.line.mark(t, "report");
  }

  private polls = { n: 0, last: -1 };

  poll(t: number): void {
    this.line.mark(t, "poll");
    this.polls.n++;
    this.polls.last = t;
  }

  update(obs: Float64Array, act: Float64Array | undefined): void {
    this.now = obs[O.now] ?? 0;
    const on = (obs[O.power] ?? 1) === 1;
    this.sleep = on ? kindOf(obs[O.sleep] ?? -1) : null;
    this.since = obs[O.sleepSince] ?? -1;
    if (!this.seen && (this.sleep !== null || (obs[O.wakes] ?? 0) > 0)) {
      this.seen = true;
      this.host.hidden = false;
    }
    if (!this.seen) return;
    this.host.dataset.state = !on ? "off" : (this.sleep ?? "awake");
    this.state.textContent = !on ? "No power" : this.sleep ? SLEEP_LABEL[this.sleep] : "Awake";
    const s = act ? sleepShare(act) : null;
    if (s !== null) {
      this.share.textContent = `asleep ${fmtShare(s)} of the time`;
      this.host.dataset.share = String(s);
    }
    const c = this.line.counts;
    const last = obs[O.wakeAt] ?? -1;
    const parts = [`${c.all} ${c.all === 1 ? "wake" : "wakes"}: ${c.timer} by the 32 k timer, ${c.pin} by a pin${c.all - c.timer - c.pin > 0 ? `, ${c.all - c.timer - c.pin} by another source` : ""}.`];
    if (last >= 0) parts.push(`The last ${fmtTime(Math.max(0, this.now - last))} ago, by the ${wakeText(obs[O.wakeSource] ?? 0)}.`);
    const p = this.polls;
    parts.push(p.n ? `${p.n} ${p.n === 1 ? "poll" : "polls"} of its parent (MAC Data Request), the last ${fmtTime(Math.max(0, this.now - p.last))} ago.` : "No poll of its parent yet.");
    this.facts.textContent = parts.join(" ");
    this.draw(false);
  }

  private draw(force: boolean): void {
    const wall = performance.now();
    if (!force && wall - this.drawn < DRAW_MS) return;
    this.drawn = wall;
    const now = this.now;
    this.line.forget(now);
    const W = this.width;
    const x = (t: number): number => ((t - (now - WINDOW_MS)) / WINDOW_MS) * W;
    const parts: string[] = [];
    const x0 = Math.max(0, x(0));
    parts.push(`<rect class="st-none" x="0" y="${ROW.top}" width="${W}" height="${ROW.bottom - ROW.top}" rx="3"/>`);
    if (W - x0 > 0) parts.push(`<rect class="st-awake" x="${x0.toFixed(1)}" y="${ROW.top}" width="${(W - x0).toFixed(1)}" height="${ROW.bottom - ROW.top}"/>`);
    for (const sp of this.line.spans(now, this.sleep, this.since)) {
      const a = x(sp.from);
      const b = x(sp.to);
      parts.push(`<rect class="st-${sp.sleep === "suspend" ? "suspend" : "deep"}" x="${a.toFixed(2)}" y="${ROW.top}" width="${Math.max(0.6, b - a).toFixed(2)}" height="${ROW.bottom - ROW.top}"/>`);
    }
    for (const w of this.line.recent(now)) {
      const xx = x(w.t).toFixed(1);
      const pin = (w.source & WAKE_BIT.pin) !== 0;
      parts.push(`<line class="wk ${pin ? "wk-pin" : "wk-timer"}" x1="${xx}" x2="${xx}" y1="${ROW.top - 3}" y2="${ROW.bottom + 3}"/>`);
      if (pin) parts.push(`<circle class="wk-pin-dot" cx="${xx}" cy="${ROW.bottom + 4}" r="3"/>`);
    }
    const marks = this.line.recentMarks(now);
    for (const m of marks) if (m.what === "poll") parts.push(`<rect class="mk-poll" x="${(x(m.t) - 1.5).toFixed(1)}" y="${ROW.mark - 3}" width="3" height="6" rx="1"/>`);
    for (const m of marks) if (m.what === "report") parts.push(`<circle class="mk-report" cx="${x(m.t).toFixed(1)}" cy="${ROW.mark}" r="4"/>`);
    this.svg.setAttribute("viewBox", `0 0 ${W} ${H}`);
    this.svg.innerHTML = parts.join("");
    this.host.dataset.wakes = String(this.line.recent(now).length);
    this.host.dataset.reports = String(marks.filter((m) => m.what === "report").length);
    this.host.dataset.polls = String(marks.filter((m) => m.what === "poll").length);
  }

  destroy(): void {
    this.ro.disconnect();
  }
}
