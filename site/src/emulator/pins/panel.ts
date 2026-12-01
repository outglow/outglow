// The pins panel: the six PWM channels (period, frequency, duty, polarity)
// and a row per pin of the TLSR8258 with what it is on the board, its
// function in words, its level, its pull and the last 10 s of its level as a
// strip. An input can be held low or high from here; pointing at a row lights
// the pin on the board and the other way round.
import { FUNC, O } from "../protocol.ts";
import type { BoardData } from "../board/drawing.ts";
import type { Frame } from "../status.ts";
import { fmtHz, functionName, levelText, PIN_NAMES, PULL_NAMES, readPins, readPwm, roles, used, type PinRole, type PinState } from "./model.ts";

export const HISTORY_MS = 10_000;
const SAMPLES = 400;

interface Row {
  el: HTMLElement;
  role: HTMLElement;
  func: HTMLElement;
  level: HTMLElement;
  pull: HTMLElement;
  hold: HTMLElement;
  canvas: HTMLCanvasElement;
  t: Float64Array;
  v: Float32Array;
  n: number;
  head: number;
  moved: boolean;
  last: string;
}

interface Chan {
  el: HTMLElement;
  fill: HTMLElement;
  duty: HTMLElement;
  meta: HTMLElement;
  last: string;
}

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

export class PinsPanel {
  private rows: Row[] = [];
  private chans: Chan[] = [];
  private roles = new Map<string, PinRole>();
  private readonly list: HTMLElement;
  private readonly onlyUsed: HTMLInputElement;
  private hover: ((pin: string | null) => void) | null = null;
  private hold: ((pin: number, level: -1 | 0 | 1) => void) | null = null;
  private held = new Map<number, 0 | 1>();
  private lastFilter = "";

  constructor(host: HTMLElement, head: HTMLElement) {
    const filter = el("label", "check small");
    this.onlyUsed = el("input");
    this.onlyUsed.type = "checkbox";
    this.onlyUsed.checked = true;
    filter.append(this.onlyUsed, " Used pins only");
    head.append(filter);

    const pwm = el("div", "pwm-list");
    pwm.setAttribute("aria-label", "PWM channels");
    for (let ch = 0; ch < 6; ch++) {
      const row = el("div", "pwm-row off");
      const name = el("span", "pwm-name", `PWM${ch}`);
      const bar = el("span", "meter");
      const fill = el("i");
      bar.append(fill);
      const duty = el("span", "pwm-duty", "off");
      const meta = el("span", "pwm-meta", "");
      row.append(name, bar, duty, meta);
      pwm.append(row);
      this.chans.push({ el: row, fill, duty, meta, last: "" });
    }

    this.list = el("div", "pin-list");
    this.list.setAttribute("role", "table");
    this.list.setAttribute("aria-label", "Pins of the TLSR8258");
    const header = el("div", "pin-row pin-head");
    header.setAttribute("role", "row");
    for (const h of ["Pin", "On the board", "Function", "Level", "Pull", "Last 10 s"]) {
      const c = el("span", "", h);
      c.setAttribute("role", "columnheader");
      header.append(c);
    }
    this.list.append(header);
    for (let i = 0; i < 32; i++) this.rows.push(this.row(i));
    this.list.append(...this.rows.map((r) => r.el));
    this.onlyUsed.addEventListener("change", () => this.filter(true));
    host.replaceChildren(el("h3", "pins-sub", "PWM channels"), pwm, el("h3", "pins-sub", "Pins"), this.list);
  }

  private row(i: number): Row {
    const name = PIN_NAMES[i]!;
    const r = el("div", "pin-row");
    r.setAttribute("role", "row");
    r.dataset.pin = name;
    const pin = el("span", "pin-name", name);
    const role = el("span", "pin-role");
    const func = el("span", "pin-func");
    const level = el("span", "pin-level");
    const pull = el("span", "pin-pull");
    const hist = el("span", "pin-hist");
    const canvas = el("canvas");
    canvas.width = 96;
    canvas.height = 18;
    canvas.setAttribute("aria-hidden", "true");
    hist.append(canvas);
    const hold = el("span", "pin-hold");
    for (const [label, lv, title] of [["·", -1, "let go"], ["0", 0, "hold low"], ["1", 1, "hold high"]] as const) {
      const b = el("button", "", label);
      b.type = "button";
      b.dataset.level = String(lv);
      b.title = `${name}: ${title}`;
      b.setAttribute("aria-label", `${name}: ${title}`);
      b.setAttribute("aria-pressed", String(lv === -1));
      b.addEventListener("click", () => {
        this.showHold(i, lv);
        this.hold?.(i, lv);
      });
      hold.append(b);
    }
    level.append(el("span", "pin-level-text"));
    pull.append(el("span", "pin-pull-text"), hold);
    for (const c of [pin, role, func, level, pull, hist]) c.setAttribute("role", "cell");
    r.append(pin, role, func, level, pull, hist);
    r.addEventListener("pointerenter", () => this.hover?.(name));
    r.addEventListener("pointerleave", () => this.hover?.(null));
    r.addEventListener("focusin", () => this.hover?.(name));
    r.addEventListener("focusout", () => this.hover?.(null));
    return { el: r, role, func, level: level.firstElementChild as HTMLElement, pull: pull.firstElementChild as HTMLElement, hold, canvas, t: new Float64Array(SAMPLES), v: new Float32Array(SAMPLES), n: 0, head: 0, moved: false, last: "" };
  }

  // A new image: the board's names of the pins, an empty history.
  reset(board: BoardData | null, extra?: ReadonlyMap<string, PinRole>): void {
    this.roles = roles(board);
    for (const [pin, r] of extra ?? []) if (!this.roles.has(pin)) this.roles.set(pin, r);
    this.held.clear();
    for (const r of this.rows) {
      const role = this.roles.get(r.el.dataset.pin!);
      r.role.textContent = role?.name ?? "–";
      r.role.title = role ? `${role.info} [${role.mark}]` : "";
      r.n = 0;
      r.head = 0;
      r.moved = false;
      r.last = "";
      for (const b of r.hold.querySelectorAll("button")) b.setAttribute("aria-pressed", String(b.dataset.level === "-1"));
    }
    this.lastFilter = "";
  }

  onHover(cb: (pin: string | null) => void): void {
    this.hover = cb;
  }

  onHold(cb: (pin: number, level: -1 | 0 | 1) => void): void {
    this.hold = cb;
  }

  // A pin held or let go here or elsewhere (the drawing of the board).
  showHold(i: number, level: -1 | 0 | 1): void {
    if (level === -1) this.held.delete(i);
    else this.held.set(i, level);
    const r = this.rows[i];
    if (r) for (const o of r.hold.querySelectorAll<HTMLButtonElement>("button")) o.setAttribute("aria-pressed", String(o.dataset.level === String(level)));
  }

  highlight(pin: string | null): void {
    for (const r of this.rows) r.el.classList.toggle("hl", r.el.dataset.pin === pin);
    if (pin) {
      const r = this.rows.find((x) => x.el.dataset.pin === pin);
      if (r && !r.el.hidden && r.el.scrollIntoView) r.el.scrollIntoView({ block: "nearest" });
    }
  }

  private filter(force: boolean, pins?: PinState[]): void {
    const only = this.onlyUsed.checked;
    const shown = this.rows.map((r, i) => !only || (pins ? used(pins[i]!, this.roles.get(r.el.dataset.pin!), r.moved) : true));
    const key = shown.map((s) => (s ? 1 : 0)).join("");
    if (!force && key === this.lastFilter) return;
    this.lastFilter = key;
    this.rows.forEach((r, i) => (r.el.hidden = !shown[i]));
  }

  update(f: Frame): void {
    const pins = readPins(f.pins);
    const now = f.obs[O.now] ?? 0;
    const css = getComputedStyle(this.list);
    const colours = { bg: css.getPropertyValue("--hist-bg").trim() || "#8882", fg: css.getPropertyValue("--hist-fg").trim() || "#c2610c" };
    pins.forEach((p, i) => {
      const r = this.rows[i]!;
      const drive = f.obs[O.pins + i] ?? 0;
      const prev = r.n ? r.v[(r.head + SAMPLES - 1) % SAMPLES]! : drive;
      if (r.n && Math.abs(prev - drive) > 1e-6) r.moved = true;
      if (!r.n || now - r.t[(r.head + SAMPLES - 1) % SAMPLES]! >= HISTORY_MS / SAMPLES || Math.abs(prev - drive) > 1e-6) {
        r.t[r.head] = now;
        r.v[r.head] = drive;
        r.head = (r.head + 1) % SAMPLES;
        r.n = Math.min(SAMPLES, r.n + 1);
      }
      const input = p.func === FUNC.gpioIn;
      const key = `${p.func}|${p.mux}|${p.pwm}|${p.inverted}|${p.level}|${p.floating}|${p.pull}|${p.func === FUNC.pwm ? drive.toFixed(3) : ""}`;
      if (key !== r.last) {
        r.last = key;
        r.func.textContent = functionName(p);
        r.func.dataset.func = String(p.func);
        r.func.title = p.func === FUNC.other ? `mux ${p.mux}: the name follows the order of the pin's functions in the schematic symbol (inferred)` : "";
        r.level.textContent = levelText(p, drive);
        r.level.dataset.state = p.func === FUNC.pwm ? "pwm" : p.floating ? "z" : p.level ? "1" : "0";
        r.pull.textContent = PULL_NAMES[p.pull] ?? String(p.pull);
        r.hold.hidden = !input;
      }
      if (!r.el.hidden) this.draw(r, now, colours);
    });
    this.filter(false, pins);
    readPwm(f.pins).forEach((c, ch) => {
      const x = this.chans[ch]!;
      const outs = pins.filter((p) => p.func === FUNC.pwm && p.pwm === ch).map((p) => (p.inverted ? `${p.name} (inverted, ${((1 - c.duty) * 100).toFixed(1)} %)` : p.name));
      const key = `${c.enabled}|${c.max}|${c.cmp}|${c.inverted}|${outs.join()}`;
      if (key === x.last) return;
      x.last = key;
      x.el.classList.toggle("off", !c.enabled);
      x.fill.style.width = `${(c.enabled ? c.duty * 100 : 0).toFixed(1)}%`;
      x.duty.textContent = c.enabled ? `${(c.duty * 100).toFixed(1)} %` : "off";
      x.meta.textContent = c.enabled
        ? `${fmtHz(c.hz)} · period ${c.max} · compare ${c.cmp}${c.inverted ? " · polarity inverted" : ""}${outs.length ? ` · on ${outs.join(", ")}` : " · on no pin"}`
        : outs.length
          ? `on ${outs.join(", ")}`
          : "";
    });
  }

  private draw(r: Row, now: number, colours: { bg: string; fg: string }): void {
    const c = r.canvas;
    const g = c.getContext("2d");
    if (!g) return;
    const w = c.width;
    const h = c.height;
    g.clearRect(0, 0, w, h);
    g.fillStyle = colours.bg;
    g.fillRect(0, 0, w, h);
    if (!r.n) return;
    g.fillStyle = colours.fg;
    const x = (t: number): number => w - ((now - t) / HISTORY_MS) * w;
    for (let k = 0; k < r.n; k++) {
      const a = (r.head - r.n + k + SAMPLES) % SAMPLES;
      const b = k + 1 < r.n ? r.t[(a + 1) % SAMPLES]! : now;
      const x0 = Math.max(0, x(r.t[a]!));
      const x1 = Math.min(w, x(b));
      if (x1 <= 0 || x1 <= x0) continue;
      const v = r.v[a]!;
      const top = h - 2 - v * (h - 4);
      g.fillRect(x0, top, Math.max(1, x1 - x0), h - 2 - top || 1);
    }
  }
}
