// The log panel: a list of thousands of entries of which only the rows in
// view are in the document, in columns time / channel / sender → receiver /
// layer / what; filters with a count of what they hide; a row opens to its
// fields and bytes; rows are selected with a click (Shift for a range, Ctrl or
// ⌘ for one more) and copied as text. The view follows the end unless the
// reader scrolled up.
import { copyText } from "./clipboard.ts";
import { clusterName, event, fields, fmtT, h4, hexDump, LAYERS, lineOf, type Entry, type Layer } from "./entries.ts";
import { isEmpty, matcher, NO_FILTER, type Filter } from "./filter.ts";
import { fcsOk } from "./pcap.ts";

export const MAX_ENTRIES = 20_000;
const TRIM = 1_000;
const OVERSCAN = 8;

export interface LogElements {
  view: HTMLElement;
  follow: HTMLInputElement;
  clear: HTMLButtonElement;
  copy: HTMLButtonElement;
  count: HTMLElement;
  from: HTMLSelectElement;
  layer: HTMLSelectElement;
  cluster: HTMLSelectElement;
  noAck: HTMLInputElement;
  noLinkStatus: HTMLInputElement;
  text: HTMLInputElement;
  hidden: HTMLElement;
  reset: HTMLButtonElement;
}

const LAYER_LABEL: Record<Layer, string> = { MAC: "MAC", NWK: "NWK", APS: "APS", ZDO: "ZDO", ZCL: "ZCL", BLE: "BLE (phone)", event: "Events" };

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

function kindClass(e: Entry): string {
  if (e.layer !== "event") return `l-${e.layer.toLowerCase()}${e.ack ? " ack" : ""}`;
  return `l-event k${e.kind}`;
}

export class LogPanel {
  private entries: Entry[] = [];
  private base = 0;
  private dropped = 0;
  private visible: number[] = [];
  private test: (e: Entry) => boolean = matcher(NO_FILTER);
  private selected = new Set<number>();
  private anchor: number | null = null;
  private expanded: number | null = null;
  private detail: HTMLElement | null = null;
  private detailH = 0;
  private rowH = 22;
  private readonly space: HTMLElement;
  private senders = new Set<string>();
  private clusters = new Set<number>();
  private pending = false;
  private programmatic = false;
  private lastT = 0;
  private noteSeq = -1;

  constructor(private readonly e: LogElements) {
    this.space = el("div", "log-space");
    e.view.replaceChildren(this.space);
    e.layer.replaceChildren(new Option("any layer", ""), ...LAYERS.map((l) => new Option(LAYER_LABEL[l], l)));
    e.from.replaceChildren(new Option("anyone", ""));
    e.cluster.replaceChildren(new Option("any cluster", ""));
    const onFilter = () => this.setFilter(this.readFilter());
    for (const c of [e.from, e.layer, e.cluster, e.noAck, e.noLinkStatus]) c.addEventListener("change", onFilter);
    e.text.addEventListener("input", onFilter);
    e.reset.addEventListener("click", () => {
      e.from.value = e.layer.value = e.cluster.value = e.text.value = "";
      e.noAck.checked = e.noLinkStatus.checked = false;
      onFilter();
    });
    e.clear.addEventListener("click", () => this.clear());
    e.copy.addEventListener("click", () => void this.copy());
    e.view.addEventListener("scroll", () => {
      if (this.programmatic) {
        this.programmatic = false;
      } else {
        const atEnd = e.view.scrollTop + e.view.clientHeight >= e.view.scrollHeight - this.rowH;
        if (e.follow.checked !== atEnd) e.follow.checked = atEnd;
      }
      this.schedule();
    });
    e.follow.addEventListener("change", () => {
      if (e.follow.checked) this.toEnd();
    });
    e.view.addEventListener("click", (ev) => this.onClick(ev));
    e.view.addEventListener("keydown", (ev) => this.onKey(ev));
    new ResizeObserver(() => {
      this.measure();
      this.schedule();
    }).observe(e.view);
    this.measure();
    this.updateCount();
  }

  private measure(): void {
    const probe = el("div", "log-row");
    probe.style.visibility = "hidden";
    probe.append(...["c-t", "c-ch", "c-who", "c-layer", "c-text"].map((c) => el("span", c, "0")));
    this.space.append(probe);
    const h = probe.getBoundingClientRect().height;
    probe.remove();
    if (h > 0) this.rowH = h;
  }

  private readFilter(): Filter {
    const c = this.e.cluster.value;
    return {
      from: this.e.from.value,
      layer: this.e.layer.value as Layer | "",
      cluster: c === "" ? null : Number(c),
      noAck: this.e.noAck.checked,
      noLinkStatus: this.e.noLinkStatus.checked,
      text: this.e.text.value,
    };
  }

  setFilter(f: Filter): void {
    this.test = matcher(f);
    this.visible = [];
    for (let i = 0; i < this.entries.length; i++) if (this.test(this.entries[i]!)) this.visible.push(this.base + i);
    this.e.reset.hidden = isEmpty(f);
    this.updateCount();
    if (this.e.follow.checked) this.toEnd();
    this.schedule();
  }

  clear(): void {
    this.base += this.entries.length;
    this.entries = [];
    this.visible = [];
    this.selected.clear();
    this.expanded = null;
    this.anchor = null;
    this.dropped = 0;
    this.updateCount();
    this.schedule();
  }

  /** A line of the page's own (a command sent, a reply in words), at the time of the last entry. */
  note(text: string): void {
    this.add([event(this.noteSeq--, this.lastT, 0, text)]);
  }

  add(list: readonly Entry[]): void {
    if (!list.length) return;
    for (const x of list) {
      const ord = this.base + this.entries.length;
      this.entries.push(x);
      this.lastT = Math.max(this.lastT, x.t);
      if (this.test(x)) this.visible.push(ord);
      if (x.layer !== "event" && !this.senders.has(x.from)) {
        this.senders.add(x.from);
        this.insertOption(this.e.from, x.from, x.from, (a, b) => a.localeCompare(b));
      }
      if (x.cluster !== null && !this.clusters.has(x.cluster)) {
        this.clusters.add(x.cluster);
        this.insertOption(this.e.cluster, String(x.cluster), `${h4(x.cluster)} ${clusterName(x.cluster)}`, (a, b) => Number(a) - Number(b));
      }
    }
    if (this.entries.length > MAX_ENTRIES + TRIM) this.trim(this.entries.length - MAX_ENTRIES);
    this.updateCount();
    if (this.e.follow.checked) this.toEnd();
    this.schedule();
  }

  private insertOption(sel: HTMLSelectElement, value: string, label: string, cmp: (a: string, b: string) => number): void {
    const opts = [...sel.options].slice(1);
    const next = opts.find((o) => cmp(o.value, value) > 0) ?? null;
    sel.add(new Option(label, value), next);
  }

  private trim(n: number): void {
    this.entries.splice(0, n);
    this.base += n;
    this.dropped += n;
    let k = 0;
    while (k < this.visible.length && this.visible[k]! < this.base) k++;
    this.visible.splice(0, k);
    for (const s of this.selected) if (s < this.base) this.selected.delete(s);
    if (this.expanded !== null && this.expanded < this.base) this.expanded = null;
  }

  get shown(): number {
    return this.visible.length;
  }

  get hiddenCount(): number {
    return this.entries.length - this.visible.length;
  }

  private updateCount(): void {
    const total = this.entries.length;
    const hidden = this.hiddenCount;
    const n = (v: number) => v.toLocaleString("en-US");
    this.e.count.textContent = total ? `${n(total)} line${total === 1 ? "" : "s"}${this.dropped ? `, the oldest ${n(this.dropped)} dropped` : ""}` : "";
    this.e.hidden.textContent = hidden ? `${n(hidden)} hidden` : "";
    this.e.hidden.dataset.count = String(hidden);
    this.e.copy.textContent = this.selected.size ? `Copy ${n(this.selected.size)}` : "Copy";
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

  private expandedIndex(): number {
    if (this.expanded === null) return -1;
    let lo = 0, hi = this.visible.length - 1;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      const v = this.visible[mid]!;
      if (v === this.expanded) return mid;
      if (v < this.expanded) lo = mid + 1;
      else hi = mid - 1;
    }
    return -1;
  }

  private render(): void {
    const view = this.e.view;
    const rowH = this.rowH;
    const n = this.visible.length;
    const ei = this.expandedIndex();
    if (ei < 0 && this.detail) {
      this.detail.remove();
      this.detail = null;
      this.detailH = 0;
    }
    const extra = ei >= 0 ? this.detailH : 0;
    this.space.style.height = `${n * rowH + extra}px`;
    const at = (y: number) => (ei >= 0 && y >= (ei + 1) * rowH ? Math.max(ei + 1, Math.floor((y - extra) / rowH)) : Math.floor(y / rowH));
    const top = view.scrollTop;
    const first = Math.max(0, at(top) - OVERSCAN);
    const last = Math.min(n - 1, at(top + view.clientHeight) + OVERSCAN);
    const rows: HTMLElement[] = [];
    for (let i = first; i <= last; i++) {
      const ord = this.visible[i]!;
      const x = this.entries[ord - this.base]!;
      rows.push(this.row(x, ord, i * rowH + (ei >= 0 && i > ei ? extra : 0), i === ei));
    }
    if (ei >= 0) {
      const ord = this.visible[ei]!;
      if (!this.detail || this.detail.dataset.ord !== String(ord)) {
        this.detail?.remove();
        this.detail = this.details(this.entries[ord - this.base]!, ord);
      }
      this.detail.style.top = `${(ei + 1) * rowH}px`;
      rows.push(this.detail);
    }
    this.space.replaceChildren(...rows);
    if (this.detail && ei >= 0) {
      const h = this.detail.offsetHeight;
      if (h !== this.detailH) {
        this.detailH = h;
        this.schedule();
      }
    }
  }

  private row(x: Entry, ord: number, y: number, open: boolean): HTMLElement {
    const r = el("div", `log-row ${kindClass(x)}`);
    r.dataset.ord = String(ord);
    r.setAttribute("role", "option");
    r.setAttribute("aria-selected", String(this.selected.has(ord)));
    if (x.layer !== "event") r.setAttribute("aria-expanded", String(open));
    r.style.transform = `translateY(${y}px)`;
    const who = x.layer === "event" ? x.from : `${x.from} → ${x.to}`;
    r.append(
      el("span", "c-t", fmtT(x.t)),
      el("span", "c-ch", x.ch === null ? "" : String(x.ch)),
      el("span", "c-who", who),
      el("span", "c-layer", x.layer === "event" ? "" : x.layer),
      el("span", "c-text", x.text),
    );
    r.title = x.text;
    return r;
  }

  private details(x: Entry, ord: number): HTMLElement {
    const d = el("div", "log-detail");
    d.dataset.ord = String(ord);
    const f = x.frame;
    if (f) {
      const ok = fcsOk(f.psdu);
      d.append(el("p", "log-detail-head", `${fmtT(f.t0)}–${fmtT(f.t1)} s on channel ${f.ch}, ${f.psdu.length} B, FCS ${ok ? "good" : "bad"}`));
    }
    const groups = el("div", "log-groups");
    for (const [name, rows] of fields(x)) {
      const g = el("dl", "log-fields");
      g.append(el("dt", "log-layer-name", name), el("dd", "log-layer-name"));
      for (const [k, v] of rows) g.append(el("dt", "", k), el("dd", "", v));
      groups.append(g);
    }
    if (groups.childElementCount) d.append(groups);
    if (f) d.append(el("pre", "log-hex", hexDump(f.psdu)));
    if (!f) d.append(el("p", "", x.text));
    return d;
  }

  private ordOf(target: EventTarget | null): number | null {
    const r = (target as HTMLElement | null)?.closest?.<HTMLElement>(".log-row");
    return r?.dataset.ord ? Number(r.dataset.ord) : null;
  }

  private select(ord: number, how: "one" | "range" | "toggle"): void {
    if (how === "range" && this.anchor !== null) {
      const a = this.visible.indexOf(this.anchor), b = this.visible.indexOf(ord);
      if (a >= 0 && b >= 0) {
        this.selected.clear();
        for (let i = Math.min(a, b); i <= Math.max(a, b); i++) this.selected.add(this.visible[i]!);
      }
    } else if (how === "toggle") {
      if (!this.selected.delete(ord)) this.selected.add(ord);
      this.anchor = ord;
    } else {
      this.selected.clear();
      this.selected.add(ord);
      this.anchor = ord;
    }
    this.updateCount();
    this.schedule();
  }

  private toggle(ord: number): void {
    const x = this.entries[ord - this.base];
    if (!x || x.layer === "event") return;
    this.expanded = this.expanded === ord ? null : ord;
    this.detailH = this.expanded === null ? 0 : this.detailH;
    if (this.expanded !== null) this.e.follow.checked = false;
    this.schedule();
  }

  private onClick(ev: MouseEvent): void {
    if ((ev.target as HTMLElement).closest(".log-detail")) return;
    const ord = this.ordOf(ev.target);
    if (ord === null) return;
    if (ev.shiftKey) this.select(ord, "range");
    else if (ev.ctrlKey || ev.metaKey) this.select(ord, "toggle");
    else {
      this.select(ord, "one");
      this.toggle(ord);
    }
  }

  private onKey(ev: KeyboardEvent): void {
    if ((ev.ctrlKey || ev.metaKey) && ev.key === "c" && this.selected.size && !String(getSelection() ?? "")) {
      ev.preventDefault();
      void this.copy();
      return;
    }
    if ((ev.ctrlKey || ev.metaKey) && ev.key === "a") {
      ev.preventDefault();
      this.selected = new Set(this.visible);
      this.updateCount();
      this.schedule();
      return;
    }
    if (ev.key === "Escape") {
      this.selected.clear();
      this.expanded = null;
      this.updateCount();
      this.schedule();
      return;
    }
    if (ev.key !== "ArrowDown" && ev.key !== "ArrowUp" && ev.key !== "Enter") return;
    if (!this.visible.length) return;
    ev.preventDefault();
    let i = this.anchor === null ? -1 : this.visible.indexOf(this.anchor);
    if (ev.key === "Enter") {
      if (i >= 0) this.toggle(this.visible[i]!);
      return;
    }
    i = i < 0 ? this.visible.length - 1 : Math.max(0, Math.min(this.visible.length - 1, i + (ev.key === "ArrowDown" ? 1 : -1)));
    const ord = this.visible[i]!;
    this.select(ord, ev.shiftKey ? "range" : "one");
    if (ev.shiftKey) this.anchor = this.anchor ?? ord;
    this.e.follow.checked = false;
    this.scrollTo(i);
  }

  private scrollTo(i: number): void {
    const ei = this.expandedIndex();
    const y = i * this.rowH + (ei >= 0 && i > ei ? this.detailH : 0);
    const v = this.e.view;
    if (y < v.scrollTop) v.scrollTop = y;
    else if (y + this.rowH > v.scrollTop + v.clientHeight) v.scrollTop = y + this.rowH - v.clientHeight;
  }

  /** The selected lines as text, or every line shown when none is selected. */
  text(): string {
    const ords = this.selected.size ? this.visible.filter((o) => this.selected.has(o)) : this.visible;
    return ords.map((o) => lineOf(this.entries[o - this.base]!)).join("\n");
  }

  private async copy(): Promise<void> {
    const n = this.selected.size || this.visible.length;
    const ok = n > 0 && (await copyText(this.text()));
    const label = this.e.copy.textContent;
    this.e.copy.textContent = ok ? `Copied ${n.toLocaleString("en-US")}` : "Not copied";
    setTimeout(() => {
      if (this.e.copy.textContent !== label) this.updateCount();
    }, 1500);
  }
}
