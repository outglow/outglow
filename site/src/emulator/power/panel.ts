// The estimated current panel: the mean current of the TLSR8258 (and the
// board's LEDs) over the last second, the last minute and since the start,
// the charge in an hour and a day, a chart of the last 60 s, the share of
// each state with its source, the states left out for want of a figure, and
// how long a battery lasts only when nothing is left out.
import { pinIndex, type BoardData } from "../board/drawing.ts";
import { A, ACT_LEN } from "../protocol.ts";
import { fmtTime } from "../status.ts";
import { CURRENTS } from "./currents.gen.ts";
import { fmtShare, sleepShare } from "../sleep/model.ts";
import {
  batteryHours,
  currentText,
  delta,
  estimate,
  fmtCharge,
  fmtCurrent,
  fmtHours,
  fmtRange,
  meanMa,
  perDay,
  type Estimate,
  type Item,
  type Led,
} from "./estimate.ts";

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

const SVG = "http://www.w3.org/2000/svg";
const svg = <K extends keyof SVGElementTagNameMap>(tag: K, attrs: Record<string, string | number> = {}): SVGElementTagNameMap[K] => {
  const e = document.createElementNS(SVG, tag);
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
  return e;
};

export const KEEP_MS = 61_000;
export const THIN_MS = 100;
export const CHART_S = 60;
export const DRAW_MS = 250;

// The columns of the table of states; at phone width each row is a block
// with its state above and the other columns, each named, below it.
export const COLUMNS = ["State", "Time", "Share", "Current", "Charge"] as const;

export const NOTE =
  "An estimate from the emulator's times in each state and the currents the TLSR8258's datasheet and handbook print, " +
  "each as the interval its source gives. Without the board (its LDOs, the ESP32-C3, the charger) and without the time a crystal takes to start.";

// The totals of sim_activity as they came, thinned to one every THIN_MS of
// emulated time and kept for KEEP_MS, to take the last second, the last
// minute and the buckets of the chart from.
export class History {
  private samples: Float64Array[] = [];

  get latest(): Float64Array | null {
    return this.samples.at(-1) ?? null;
  }

  clear(): void {
    this.samples = [];
  }

  push(act: Float64Array): void {
    const t = act[A.t] ?? 0;
    const last = this.latest;
    if (last && t < (last[A.t] ?? 0)) this.samples = [];
    const prev = this.samples.at(-2);
    if (last && prev && t - (prev[A.t] ?? 0) < THIN_MS) this.samples.pop();
    this.samples.push(act);
    const from = t - KEEP_MS;
    while (this.samples.length > 2 && (this.samples[1]![A.t] ?? 0) <= from) this.samples.shift();
  }

  // The newest sample at or before t, null when the history starts later.
  at(t: number): Float64Array | null {
    let best: Float64Array | null = null;
    for (const s of this.samples) {
      if ((s[A.t] ?? 0) <= t) best = s;
      else break;
    }
    return best;
  }

  // The difference over the last ms, null until the history is that long.
  last(ms: number): Float64Array | null {
    const now = this.latest;
    if (!now) return null;
    const then = this.at((now[A.t] ?? 0) - ms);
    return then ? delta(now, then) : null;
  }

  // The differences of whole seconds of emulated time, the oldest first,
  // up to n of them; a second the history does not cover is null.
  seconds(n: number): (Float64Array | null)[] {
    const now = this.latest;
    if (!now) return [];
    const end = Math.floor((now[A.t] ?? 0) / 1000) * 1000;
    const out: (Float64Array | null)[] = [];
    for (let k = n - 1; k >= 0; k--) {
      const b = this.at(end - k * 1000);
      const a = this.at(end - (k + 1) * 1000);
      const ok = a && b && (b[A.t] ?? 0) - (a[A.t] ?? 0) > 0 && end - (k + 1) * 1000 >= 0;
      out.push(ok ? delta(b, a) : null);
    }
    return out;
  }
}

// The LEDs a board's TLSR8258 pins drive, as the drawing's data has them.
export function ledsOf(board: BoardData | null): Led[] {
  const out: Led[] = [];
  for (const p of board?.parts ?? []) {
    const pin = p.type === "led" && p.side === "tlsr" && p.pin ? pinIndex(p.pin) : null;
    if (pin !== null) out.push({ pin, label: `${p.color ? `${p.color[0]!.toUpperCase()}${p.color.slice(1)} ` : ""}LED (${p.pin})` });
  }
  return out;
}

export function missingText(e: Estimate): string {
  if (!e.missing.length) return "";
  const what = e.missing.map((m) => `${m.label[0]!.toLowerCase()}${m.label.slice(1)} (${fmtTime(m.ms)}${m.note ? `, ${m.note}` : m.current ? `: ${m.current.condition}` : ""})`);
  return `Left out of the sum, no source gives its current: ${what.join("; ")}. The figures above are lower than the chip's.`;
}

// Why no battery time is given: the states left out, the longest first, with
// their share of the time.
export function batteryGap(e: Estimate): string {
  const top = [...e.missing].sort((a, b) => b.ms - a.ms);
  const what = top.map((m) => `${m.label[0]!.toLowerCase()}${m.label.slice(1)} (${shareOf(m, e)} of the time)`);
  return `No battery time while a state is left out: it needs a sourced current for ${what.join(" and ")}.`;
}

export function boardText(): string {
  const b = CURRENTS.find((c) => c.state === "board");
  return `Not in the estimate: ${b ? b.condition : "the board"}. Nothing here says how long the board runs from a battery.`;
}

function shareOf(it: Item, e: Estimate): string {
  return e.ms > 0 ? `${((it.ms / e.ms) * 100).toFixed(it.ms / e.ms >= 0.1 ? 0 : it.ms / e.ms >= 0.001 ? 1 : 3)} %` : "–";
}

function chargeOf(it: Item): string {
  if (it.low === null || it.high === null) return "no data";
  return fmtRange([(it.low * it.ms) / 3_600_000, (it.high * it.ms) / 3_600_000], fmtCharge);
}

export class CurrentPanel {
  private readonly history = new History();
  private readonly stats: Record<"second" | "minute" | "start" | "hour" | "day" | "asleep", HTMLElement>;
  private readonly missing: HTMLElement;
  private readonly chart: SVGSVGElement;
  private readonly band: SVGPathElement;
  private readonly top: HTMLElement;
  private readonly chartBox: HTMLElement;
  private readonly rows: HTMLTableSectionElement;
  private readonly battery: HTMLInputElement;
  private readonly batteryOut: HTMLElement;
  private readonly boardEl: HTMLElement;
  private leds: Led[] = [];
  private drawn = -Infinity;

  constructor(private readonly host: HTMLElement) {
    host.replaceChildren();
    host.append(el("p", "current-note muted small", NOTE));
    const dl = el("dl", "current-stats");
    const stat = (label: string): HTMLElement => {
      const d = el("div");
      const dd = el("dd", "", "–");
      d.append(el("dt", "", label), dd);
      dl.append(d);
      return dd;
    };
    this.stats = { second: stat("Last second"), minute: stat("Last minute"), start: stat("Since the start"), hour: stat("In an hour"), day: stat("In a day"), asleep: stat("Asleep") };
    this.missing = el("p", "current-missing small");
    this.missing.setAttribute("role", "status");
    this.missing.hidden = true;
    this.chart = svg("svg", { class: "current-chart", viewBox: "0 0 600 150", preserveAspectRatio: "none", role: "img", "aria-label": "The estimated current of the last 60 s" });
    this.band = svg("path", { class: "current-band" });
    this.chart.append(svg("line", { x1: 0, y1: 134, x2: 600, y2: 134, class: "current-grid" }), this.band);
    this.top = el("span", "current-axis top");
    this.chartBox = el("div", "current-chart-box");
    this.chartBox.append(this.chart, this.top, el("span", "current-axis ago", "60 s ago"), el("span", "current-axis now", "now"));
    const table = el("table", "current-table");
    const head = el("thead");
    const hr = el("tr");
    for (const h of COLUMNS) hr.append(el("th", "", h));
    head.append(hr);
    this.rows = el("tbody");
    table.append(head, this.rows);
    const tableWrap = el("div", "table-wrap current-table-wrap");
    tableWrap.append(table);
    const bat = el("div", "current-battery");
    const label = el("label", "field inline");
    label.htmlFor = "current-battery";
    label.append(el("span", "", "Battery, mAh"));
    this.battery = el("input");
    this.battery.type = "number";
    this.battery.id = "current-battery";
    this.battery.min = "1";
    this.battery.step = "1";
    this.battery.value = "1000";
    this.battery.addEventListener("input", () => this.draw(true));
    label.append(this.battery);
    this.batteryOut = el("span", "small", "");
    this.batteryOut.id = "current-battery-out";
    bat.append(label, this.batteryOut);
    this.boardEl = el("p", "current-board muted small", boardText());
    const left2 = el("div", "current-main");
    left2.append(dl, this.missing, this.chartBox, bat);
    const grid = el("div", "current-grid-wrap");
    grid.append(left2, tableWrap);
    host.append(grid, this.boardEl);
    host.dataset.state = "idle";
  }

  reset(leds: Led[]): void {
    this.leds = leds;
    this.history.clear();
    this.drawn = -Infinity;
    for (const d of Object.values(this.stats)) d.textContent = "–";
    this.rows.replaceChildren();
    this.missing.hidden = true;
    this.band.setAttribute("d", "");
    this.top.textContent = "";
    this.batteryOut.textContent = "";
    this.host.dataset.state = "idle";
  }

  update(act: Float64Array | undefined): void {
    if (!act || act.length < ACT_LEN) return;
    this.history.push(act);
    this.draw(false);
  }

  private draw(force: boolean): void {
    const now = this.history.latest;
    if (!now) return;
    const t = now[A.t] ?? 0;
    if (!force && t - this.drawn < DRAW_MS && t >= this.drawn) return;
    this.drawn = t;
    const all = estimate(delta(now, null), this.leds);
    const sec = this.history.last(1000);
    const min = this.history.last(60_000);
    this.stats.second.textContent = sec ? fmtRange(meanMa(estimate(sec, this.leds))) : "–";
    this.stats.minute.textContent = min ? fmtRange(meanMa(estimate(min, this.leds))) : `after ${fmtTime(60_000)}`;
    this.stats.start.textContent = fmtRange(meanMa(all));
    this.stats.hour.textContent = fmtRange(meanMa(all), fmtCharge);
    this.stats.day.textContent = fmtRange(perDay(all), fmtCharge);
    const share = sleepShare(now);
    this.stats.asleep.textContent = share === null ? "–" : fmtShare(share);
    this.stats.asleep.title = "of the powered time since the start, in any sleep";
    const text = missingText(all);
    this.missing.hidden = !text;
    this.missing.textContent = text;
    this.host.dataset.state = all.missing.length ? "missing" : "complete";
    this.host.dataset.mean = JSON.stringify(meanMa(all));
    this.drawChart();
    this.drawRows(all);
    const mAh = Number(this.battery.value);
    const h = batteryHours(all, mAh);
    this.batteryOut.textContent = h
      ? `the TLSR8258${this.leds.length ? " and the LEDs" : ""} alone: ${fmtRange(h, fmtHours)} at the mean since the start`
      : all.missing.length
        ? batteryGap(all)
        : "";
  }

  private drawChart(): void {
    const buckets = this.history.seconds(CHART_S).map((d) => (d ? meanMa(estimate(d, this.leds)) : null));
    const peak = Math.max(0, ...buckets.map((b) => b?.[1] ?? 0));
    if (peak <= 0) {
      this.band.setAttribute("d", "");
      this.top.textContent = "";
      return;
    }
    const scale = niceTop(peak);
    const w = 600 / CHART_S;
    const y = (v: number): number => 134 - (v / scale) * 116;
    let d = "";
    buckets.forEach((b, i) => {
      if (!b) return;
      const x0 = i * w;
      const [lo, hi] = b;
      const h = Math.max(1.5, y(lo) - y(hi));
      d += `M${x0.toFixed(1)} ${y(hi).toFixed(1)}h${(w - 1).toFixed(1)}v${h.toFixed(1)}h${(-(w - 1)).toFixed(1)}z`;
    });
    this.band.setAttribute("d", d);
    this.top.textContent = fmtCurrent(scale);
  }

  private drawRows(e: Estimate): void {
    const rows: HTMLTableRowElement[] = [];
    for (const it of e.items) {
      if (it.ms <= 0) continue;
      const tr = el("tr");
      const known = it.low !== null && it.high !== null;
      if (!known) tr.className = "current-gap";
      if (it.group === "board") tr.classList.add("current-board-row");
      const name = el("td", "", it.label);
      const cur = el("td");
      cur.textContent = it.id === "mcu_radio" ? `0–${it.current?.max ?? "?"} mA` : it.current ? currentText(it.current) : it.id === "off" ? "0" : "no data";
      const why = [it.current?.condition, it.current?.source ? `Source: ${it.current.source}` : "", it.note].filter(Boolean).join(". ");
      if (why) tr.title = why;
      const cells = [name, el("td", "", fmtTime(it.ms)), el("td", "", shareOf(it, e)), cur, el("td", "", it.id === "off" ? "0" : chargeOf(it))];
      cells.forEach((td, i) => (td.dataset.label = COLUMNS[i]));
      tr.append(...cells);
      rows.push(tr);
    }
    this.rows.replaceChildren(...rows);
  }
}

export function niceTop(v: number): number {
  const p = 10 ** Math.floor(Math.log10(v));
  for (const m of [1, 2, 5, 10]) if (m * p >= v) return m * p;
  return 10 * p;
}
