// The firmware log's pane, beside the frame log on the same time axis: rows in
// columns time / level / subsystem / what, only those in view in the
// document; a least level, a subsystem and words to find, with a count of the
// lines they hide; the lines shown copied or saved as text.
import { copyText } from "./clipboard.ts";
import { fmtT } from "./entries.ts";
import { FW_DEFAULT, fwLine, fwMatcher, LEVELS, SUBSYSTEMS, type FwEntry, type FwFilter, type Level, type Subsystem } from "./firmware.ts";

export const MAX_FW_ENTRIES = 20_000;
const TRIM = 1_000;
const OVERSCAN = 8;

export interface FwElements {
  view: HTMLElement;
  follow: HTMLInputElement;
  copy: HTMLButtonElement;
  save: HTMLButtonElement;
  clear: HTMLButtonElement;
  count: HTMLElement;
  level: HTMLSelectElement;
  sub: HTMLSelectElement;
  text: HTMLInputElement;
  hidden: HTMLElement;
}

const LEVEL_LABEL: Record<Level, string> = { error: "errors", warn: "warnings and worse", info: "info and worse", debug: "everything (debug)" };
const SUB_LABEL: Record<Subsystem, string> = {
  sys: "system",
  net: "network",
  nbr: "neighbours",
  route: "routes",
  child: "children",
  sec: "security",
  nv: "NV",
  zcl: "ZCL",
  light: "light",
  report: "reports",
  ota: "OTA",
  frame: "frame fates",
  mac: "MAC",
  flash: "flash",
  ble: "BLE",
};

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

export class FwPanel {
  private entries: FwEntry[] = [];
  private visible: FwEntry[] = [];
  private dropped = 0;
  private test: (e: FwEntry) => boolean = fwMatcher(FW_DEFAULT);
  private readonly space: HTMLElement;
  private rowH = 22;
  private pending = false;
  private programmatic = false;
  onSave: ((text: string) => void) | null = null;

  constructor(private readonly e: FwElements) {
    this.space = el("div", "log-space");
    e.view.replaceChildren(this.space);
    e.level.replaceChildren(...LEVELS.map((l) => new Option(LEVEL_LABEL[l], l, false, l === FW_DEFAULT.level)));
    e.sub.replaceChildren(new Option("any subsystem", ""), ...SUBSYSTEMS.map((s) => new Option(SUB_LABEL[s], s)));
    const onFilter = () => this.setFilter(this.readFilter());
    e.level.addEventListener("change", onFilter);
    e.sub.addEventListener("change", onFilter);
    e.text.addEventListener("input", onFilter);
    e.clear.addEventListener("click", () => this.clear());
    e.copy.addEventListener("click", () => void this.copy());
    e.save.addEventListener("click", () => this.onSave?.(this.text()));
    e.view.addEventListener("scroll", () => {
      if (this.programmatic) this.programmatic = false;
      else {
        const atEnd = e.view.scrollTop + e.view.clientHeight >= e.view.scrollHeight - this.rowH;
        if (e.follow.checked !== atEnd) e.follow.checked = atEnd;
      }
      this.schedule();
    });
    e.follow.addEventListener("change", () => {
      if (e.follow.checked) this.toEnd();
    });
    new ResizeObserver(() => {
      this.measure();
      this.schedule();
    }).observe(e.view);
    this.measure();
    this.updateCount();
  }

  private measure(): void {
    const probe = el("div", "log-row fw-row");
    probe.style.visibility = "hidden";
    probe.append(...["c-t", "c-level", "c-sub", "c-text"].map((c) => el("span", c, "0")));
    this.space.append(probe);
    const h = probe.getBoundingClientRect().height;
    probe.remove();
    if (h > 0) this.rowH = h;
  }

  private readFilter(): FwFilter {
    return { level: this.e.level.value as Level, sub: this.e.sub.value as Subsystem | "", text: this.e.text.value };
  }

  setFilter(f: FwFilter): void {
    this.test = fwMatcher(f);
    this.visible = this.entries.filter(this.test);
    this.updateCount();
    if (this.e.follow.checked) this.toEnd();
    this.schedule();
  }

  clear(): void {
    this.entries = [];
    this.visible = [];
    this.dropped = 0;
    this.updateCount();
    this.schedule();
  }

  add(list: readonly FwEntry[]): void {
    if (!list.length) return;
    for (const x of list) {
      this.entries.push(x);
      if (this.test(x)) this.visible.push(x);
    }
    if (this.entries.length > MAX_FW_ENTRIES + TRIM) {
      const n = this.entries.length - MAX_FW_ENTRIES;
      const gone = this.entries.splice(0, n);
      this.dropped += n;
      const last = gone[gone.length - 1]!;
      const k = this.visible.findIndex((v) => v.t > last.t || (v.t === last.t && v.seq > last.seq));
      this.visible.splice(0, k < 0 ? this.visible.length : k);
    }
    this.updateCount();
    if (this.e.follow.checked) this.toEnd();
    this.schedule();
  }

  get size(): number {
    return this.entries.length;
  }

  get shown(): number {
    return this.visible.length;
  }

  private updateCount(): void {
    const n = (v: number) => v.toLocaleString("en-US");
    const total = this.entries.length;
    const hidden = total - this.visible.length;
    this.e.count.textContent = total ? `${n(total)} line${total === 1 ? "" : "s"}${this.dropped ? `, the oldest ${n(this.dropped)} dropped` : ""}` : "";
    this.e.hidden.textContent = hidden ? `${n(hidden)} hidden` : "";
    this.e.hidden.dataset.count = String(hidden);
  }

  private toEnd(): void {
    this.programmatic = true;
    this.render();
    this.e.view.scrollTop = this.e.view.scrollHeight;
  }

  private schedule(): void {
    if (this.pending) return;
    this.pending = true;
    requestAnimationFrame(() => {
      this.pending = false;
      this.render();
    });
  }

  private render(): void {
    const view = this.e.view;
    const n = this.visible.length;
    this.space.style.height = `${n * this.rowH}px`;
    const first = Math.max(0, Math.floor(view.scrollTop / this.rowH) - OVERSCAN);
    const last = Math.min(n - 1, Math.floor((view.scrollTop + view.clientHeight) / this.rowH) + OVERSCAN);
    const rows: HTMLElement[] = [];
    for (let i = first; i <= last; i++) rows.push(this.row(this.visible[i]!, i * this.rowH));
    this.space.replaceChildren(...rows);
  }

  private row(x: FwEntry, y: number): HTMLElement {
    const r = el("div", `log-row fw-row fw-${x.level}`);
    r.setAttribute("role", "listitem");
    r.dataset.name = x.name;
    r.style.transform = `translateY(${y}px)`;
    r.append(el("span", "c-t", fmtT(x.t)), el("span", "c-level", x.level), el("span", "c-sub", x.sub), el("span", "c-text", x.text));
    r.title = `${x.name}: ${x.text}`;
    return r;
  }

  /** Every line shown, as text. */
  text(): string {
    return this.visible.map(fwLine).join("\n");
  }

  private async copy(): Promise<void> {
    const n = this.visible.length;
    const ok = n > 0 && (await copyText(this.text()));
    this.e.copy.textContent = ok ? `Copied ${n.toLocaleString("en-US")}` : "Not copied";
    setTimeout(() => (this.e.copy.textContent = "Copy"), 1500);
  }
}
