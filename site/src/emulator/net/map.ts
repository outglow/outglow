// The map of the network: every node where it stands, in metres, the links
// it has by the model of reach (solid in reach, dashed at its edge, bright
// when a frame crossed it lately), each child's parent as an arrow, a ring
// when a node sends, the reach of the chosen node and the LQI of its links.
// A node is dragged to move it, clicked or chosen with Enter to show it,
// and moved with the arrow keys a metre at a time.
import { NODE_COORD, NODE_KIND } from "../protocol.ts";
import { bounds, lastHeard, parentOf, reachOf, type NetLink, type NetNode } from "./model.ts";

const SVG = "http://www.w3.org/2000/svg";
const HEARD_MS = 20_000;
const PULSE_MS = 160;
const SNAP = 0.5;

function el<K extends keyof SVGElementTagNameMap>(name: K, attrs: Record<string, string | number> = {}, parent?: Element): SVGElementTagNameMap[K] {
  const e = document.createElementNS(SVG, name);
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
  parent?.appendChild(e);
  return e;
}

export interface MapNames {
  name(id: number): string;
  /** What the node is, for its tooltip: its image, or what kind of scripted node. */
  what(id: number): string;
  /** The letter on the node: what kind of device it is. */
  glyph(id: number): string;
}

interface Dot {
  g: SVGGElement;
  body: SVGElement;
  glyph: SVGTextElement;
  label: SVGTextElement;
  sub: SVGTextElement;
  title: SVGTitleElement;
  sent: number;
  pulsed: number;
  kind: number;
}

interface Edge {
  line: SVGLineElement;
  label: SVGGElement;
  text: SVGTextElement;
  box: SVGRectElement;
  title: SVGTitleElement;
}

const fmtShort = (n: number) => `0x${n.toString(16).padStart(4, "0")}`;

export class NetMap {
  readonly svg: SVGSVGElement;
  private readonly gGrid: SVGGElement;
  private readonly gReach: SVGGElement;
  private readonly gLinks: SVGGElement;
  private readonly gParents: SVGGElement;
  private readonly gLabels: SVGGElement;
  private readonly gNodes: SVGGElement;
  private readonly far: SVGCircleElement;
  private readonly clear: SVGCircleElement;
  private readonly scale: SVGGElement;
  private dots = new Map<number, Dot>();
  private edges = new Map<string, Edge>();
  private parents = new Map<number, { line: SVGLineElement; head: SVGPathElement }>();
  private nodes: NetNode[] = [];
  private links: NetLink[] = [];
  private view = { x: 0, y: 0, w: 24, h: 14 };
  private k = 0.04;
  private drag: { id: number; dx: number; dy: number; moved: boolean; x0: number; y0: number } | null = null;
  private lastPlace = 0;
  private walls = 2;
  selected = 0;
  onSelect: (id: number) => void = () => {};
  onMove: (id: number, x: number, y: number, done: boolean) => void = () => {};

  constructor(
    private readonly host: HTMLElement,
    private readonly names: MapNames,
  ) {
    this.svg = el("svg", { class: "net-map", role: "group", "aria-label": "Map of the network: drag a node to move it" });
    this.gGrid = el("g", { class: "net-grid" }, this.svg);
    this.gReach = el("g", { class: "net-reach" }, this.svg);
    this.clear = el("circle", { class: "net-reach-clear", r: 1 }, this.gReach);
    this.far = el("circle", { class: "net-reach-far", r: 1 }, this.gReach);
    this.gLinks = el("g", { class: "net-links" }, this.svg);
    this.gParents = el("g", { class: "net-parents" }, this.svg);
    this.gLabels = el("g", { class: "net-lqis" }, this.svg);
    this.gNodes = el("g", { class: "net-nodes" }, this.svg);
    this.scale = el("g", { class: "net-scale" }, this.svg);
    host.replaceChildren(this.svg);
    new ResizeObserver(() => this.layout()).observe(host);
    this.svg.addEventListener("pointermove", (e) => this.pointerMove(e));
    this.svg.addEventListener("pointerup", (e) => this.pointerUp(e));
    this.svg.addEventListener("pointercancel", (e) => this.pointerUp(e));
  }

  setWalls(db: number): void {
    this.walls = db;
    this.draw();
  }

  clearAll(): void {
    for (const d of this.dots.values()) d.g.remove();
    for (const e of this.edges.values()) {
      e.line.remove();
      e.label.remove();
    }
    for (const p of this.parents.values()) {
      p.line.remove();
      p.head.remove();
    }
    this.dots.clear();
    this.edges.clear();
    this.parents.clear();
    this.nodes = [];
    this.links = [];
  }

  update(nodes: NetNode[], links: NetLink[], now: number): void {
    if (this.drag) {
      const d = this.drag;
      nodes = nodes.map((n) => (n.id === d.id ? { ...n, x: this.nodes.find((m) => m.id === d.id)?.x ?? n.x, y: this.nodes.find((m) => m.id === d.id)?.y ?? n.y } : n));
    }
    this.nodes = nodes;
    this.links = links;
    this.now = now;
    if (!this.drag) this.fit();
    this.draw();
  }

  private now = 0;

  private fit(): void {
    const b = bounds(this.nodes.filter((n) => n.present));
    if (Math.abs(b.x - this.view.x) + Math.abs(b.y - this.view.y) + Math.abs(b.w - this.view.w) + Math.abs(b.h - this.view.h) > 0.01) {
      this.view = b;
      this.layout();
    }
  }

  private layout(): void {
    const v = this.view;
    const px = Math.max(this.host.clientWidth, 200);
    const aspect = Math.max(px < 520 ? 0.6 : 0.42, Math.min(0.75, v.h / v.w));
    let { x, y, w, h } = v;
    // Keep the drawing's height in step with its width: widen the floor shown rather than squeeze it.
    if (h / w < aspect) {
      const nh = w * aspect;
      y -= (nh - h) / 2;
      h = nh;
    } else {
      const nw = h / aspect;
      x -= (nw - w) / 2;
      w = nw;
    }
    this.svg.setAttribute("viewBox", `${x} ${y} ${w} ${h}`);
    this.svg.style.aspectRatio = `${w} / ${h}`;
    // On a narrow screen the nodes and their words are drawn smaller, so that a floor of 20 m still fits.
    this.k = (w / px) * Math.max(0.72, Math.min(1, px / 720));
    this.drawGrid(x, y, w, h);
    this.draw();
  }

  private drawGrid(x: number, y: number, w: number, h: number): void {
    this.gGrid.replaceChildren();
    const step = w > 60 ? 10 : 5;
    for (let gx = Math.ceil(x / step) * step; gx <= x + w; gx += step) el("line", { x1: gx, y1: y, x2: gx, y2: y + h }, this.gGrid);
    for (let gy = Math.ceil(y / step) * step; gy <= y + h; gy += step) el("line", { x1: x, y1: gy, x2: x + w, y2: gy }, this.gGrid);
    this.scale.replaceChildren();
    const k = this.k;
    const sx = x + 14 * k;
    const sy = y + h - 14 * k;
    el("line", { x1: sx, y1: sy, x2: sx + step, y2: sy, class: "net-scale-bar" }, this.scale);
    for (const ex of [sx, sx + step]) el("line", { x1: ex, y1: sy - 4 * k, x2: ex, y2: sy + 4 * k, class: "net-scale-bar" }, this.scale);
    const t = el("text", { transform: `translate(${sx + step / 2} ${sy - 7 * k}) scale(${k})`, "text-anchor": "middle" }, this.scale);
    t.textContent = `${step} m`;
  }

  private dot(n: NetNode): Dot {
    let d = this.dots.get(n.id);
    if (d && d.kind === n.kind) return d;
    d?.g.remove();
    const g = el("g", { class: "net-node", tabindex: 0, role: "button" }, this.gNodes);
    const coord = n.kind === NODE_KIND.coord;
    const body: SVGElement = coord ? el("rect", { x: -15, y: -15, width: 30, height: 30, rx: 7, class: "net-body" }, g) : el("circle", { r: n.kind === NODE_KIND.device ? 14 : 11, class: "net-body" }, g);
    const glyph = el("text", { class: "net-glyph", y: 4.5, "text-anchor": "middle" }, g);
    const label = el("text", { class: "net-label", y: 30, "text-anchor": "middle" }, g);
    const sub = el("text", { class: "net-sub", y: 43, "text-anchor": "middle" }, g);
    const title = el("title", {}, g);
    g.addEventListener("pointerdown", (e) => this.pointerDown(e, n.id));
    g.addEventListener("keydown", (e) => this.key(e, n.id));
    d = { g, body, glyph, label, sub, title, sent: n.sent, pulsed: 0, kind: n.kind };
    this.dots.set(n.id, d);
    return d;
  }

  private draw(): void {
    const k = this.k;
    const byId = new Map(this.nodes.map((n) => [n.id, n]));
    const sel = byId.get(this.selected);
    const reach = reachOf(this.walls);
    this.gReach.style.display = sel && sel.present ? "" : "none";
    if (sel) {
      for (const [c, r] of [[this.far, reach.far], [this.clear, reach.clear]] as const) {
        c.setAttribute("cx", String(sel.x));
        c.setAttribute("cy", String(sel.y));
        c.setAttribute("r", String(r));
      }
    }
    const seen = new Set<string>();
    for (const l of this.links) {
      const a = byId.get(l.a);
      const b = byId.get(l.b);
      if (!a || !b || l.reach === 0 || !a.present || !b.present) continue;
      const key = `${l.a}-${l.b}`;
      seen.add(key);
      let e = this.edges.get(key);
      if (!e) {
        const line = el("line", { class: "net-link" }, this.gLinks);
        const label = el("g", { class: "net-lqi" }, this.gLabels);
        const box = el("rect", { rx: 3 }, label);
        const text = el("text", { "text-anchor": "middle" }, label);
        const title = el("title", {}, label);
        e = { line, label, text, box, title };
        this.edges.set(key, e);
      }
      const heard = lastHeard(l);
      const live = heard >= 0 && this.now - heard < HEARD_MS && a.power && b.power;
      e.line.setAttribute("x1", String(a.x));
      e.line.setAttribute("y1", String(a.y));
      e.line.setAttribute("x2", String(b.x));
      e.line.setAttribute("y2", String(b.y));
      e.line.classList.toggle("edge", l.reach === 1);
      e.line.classList.toggle("live", live);
      e.line.classList.toggle("mine", l.a === this.selected || l.b === this.selected);
      const show = l.a === this.selected || l.b === this.selected;
      e.label.style.display = show ? "" : "none";
      if (show) {
        const text = `LQI ${l.lqi}${l.reach === 1 ? `, ${Math.round(l.loss * 100)} % lost` : ""}`;
        if (e.text.textContent !== text) e.text.textContent = text;
        const mx = (a.x + b.x) / 2;
        const my = (a.y + b.y) / 2;
        const w = text.length * 6.1 + 8;
        e.label.setAttribute("transform", `translate(${mx} ${my}) scale(${k})`);
        e.text.setAttribute("y", "3.8");
        e.box.setAttribute("x", String(-w / 2));
        e.box.setAttribute("y", "-8");
        e.box.setAttribute("width", String(w));
        e.box.setAttribute("height", "16");
        e.title.textContent = `${this.names.name(l.a)} – ${this.names.name(l.b)}: ${l.rssi} dBm, LQI ${l.lqi}; heard ${l.countAb} and ${l.countBa} frames`;
      }
    }
    for (const [key, e] of this.edges) {
      if (seen.has(key)) continue;
      e.line.remove();
      e.label.remove();
      this.edges.delete(key);
    }
    const children = new Set<number>();
    for (const n of this.nodes) {
      const p = n.present ? parentOf(this.nodes, n) : null;
      if (!p) continue;
      children.add(n.id);
      let pe = this.parents.get(n.id);
      if (!pe) {
        pe = { line: el("line", { class: "net-parent" }, this.gParents), head: el("path", { class: "net-arrow", d: "M0 0 L-11 -5.5 L-11 5.5 z" }, this.gParents) };
        this.parents.set(n.id, pe);
      }
      const line = pe.line;
      // From the child's edge to the parent's, so that the arrow's point shows.
      const dx = p.x - n.x;
      const dy = p.y - n.y;
      const d = Math.hypot(dx, dy) || 1;
      const r0 = 16 * k;
      const r1 = 18 * k;
      line.setAttribute("x1", String(n.x + (dx / d) * r0));
      line.setAttribute("y1", String(n.y + (dy / d) * r0));
      line.setAttribute("x2", String(p.x - (dx / d) * (r1 + 9 * k)));
      line.setAttribute("y2", String(p.y - (dy / d) * (r1 + 9 * k)));
      line.classList.toggle("lost", !p.power);
      const angle = (Math.atan2(dy, dx) * 180) / Math.PI;
      pe.head.setAttribute("transform", `translate(${p.x - (dx / d) * r1} ${p.y - (dy / d) * r1}) rotate(${angle}) scale(${k})`);
      pe.head.classList.toggle("lost", !p.power);
    }
    for (const [id, pe] of this.parents) {
      if (children.has(id)) continue;
      pe.line.remove();
      pe.head.remove();
      this.parents.delete(id);
    }
    const shown = new Set<number>();
    for (const n of this.nodes) {
      if (!n.present) continue;
      shown.add(n.id);
      const d = this.dot(n);
      d.g.setAttribute("transform", `translate(${n.x} ${n.y}) scale(${k})`);
      const g = d.g.classList;
      g.toggle("selected", n.id === this.selected);
      g.toggle("off", !n.power);
      g.toggle("joined", n.joined);
      g.toggle("coord", n.kind === NODE_KIND.coord);
      g.toggle("chip", n.kind === NODE_KIND.device);
      g.toggle("scripted", n.kind !== NODE_KIND.device && n.kind !== NODE_KIND.coord);
      g.toggle("end", n.router === false);
      g.toggle("asleep", n.sleep >= 0);
      d.g.setAttribute("aria-pressed", String(n.id === this.selected));
      const glyph = this.names.glyph(n.id);
      if (d.glyph.textContent !== glyph) d.glyph.textContent = glyph;
      const name = this.names.name(n.id);
      if (d.label.textContent !== name) d.label.textContent = name;
      const sub = !n.power ? "off" : n.kind === NODE_KIND.coord ? "0x0000" : n.short !== null ? fmtShort(n.short) : "joining…";
      if (d.sub.textContent !== sub) d.sub.textContent = sub;
      const role = n.router === null ? "" : n.router ? (n.kind === NODE_KIND.coord ? "" : ", router") : ", end device";
      const parent = parentOf(this.nodes, n);
      d.title.textContent = `${name}: ${this.names.what(n.id)}${role}${n.short !== null ? `, ${fmtShort(n.short)}` : ""}${parent ? `, parent ${this.names.name(parent.id)}` : ""}${n.kind === NODE_KIND.device ? `; ${n.sent} frames sent` : ""}`;
      d.g.setAttribute("aria-label", d.title.textContent);
      if (n.sent > d.sent && this.now - d.pulsed > PULSE_MS && n.power) {
        d.pulsed = this.now;
        const ring = el("circle", { r: 14, class: "net-pulse" }, d.g);
        d.g.insertBefore(ring, d.body);
        setTimeout(() => ring.remove(), 700);
      }
      d.sent = n.sent;
    }
    for (const [id, d] of this.dots) {
      if (shown.has(id)) continue;
      d.g.remove();
      this.dots.delete(id);
    }
    // The coordinator and the chosen node on top.
    const top = [this.dots.get(NODE_COORD), this.dots.get(this.selected)];
    for (const d of top) if (d && d.g.nextSibling) this.gNodes.appendChild(d.g);
  }

  private point(e: PointerEvent): { x: number; y: number } {
    const m = this.svg.getScreenCTM();
    if (!m) return { x: 0, y: 0 };
    const p = new DOMPoint(e.clientX, e.clientY).matrixTransform(m.inverse());
    return { x: p.x, y: p.y };
  }

  private pointerDown(e: PointerEvent, id: number): void {
    const n = this.nodes.find((m) => m.id === id);
    if (!n) return;
    e.preventDefault();
    const p = this.point(e);
    this.drag = { id, dx: n.x - p.x, dy: n.y - p.y, moved: false, x0: e.clientX, y0: e.clientY };
    try {
      this.svg.setPointerCapture(e.pointerId);
    } catch {
      // a pointer the browser does not know (a test's): the moves come to the drawing anyway
    }
  }

  private pointerMove(e: PointerEvent): void {
    const d = this.drag;
    if (!d) return;
    if (!d.moved && Math.hypot(e.clientX - d.x0, e.clientY - d.y0) < 4) return;
    d.moved = true;
    const p = this.point(e);
    const x = Math.round((p.x + d.dx) / SNAP) * SNAP;
    const y = Math.round((p.y + d.dy) / SNAP) * SNAP;
    const n = this.nodes.find((m) => m.id === d.id);
    if (!n || (n.x === x && n.y === y)) return;
    n.x = x;
    n.y = y;
    this.draw();
    const t = performance.now();
    if (t - this.lastPlace > 60) {
      this.lastPlace = t;
      this.onMove(d.id, x, y, false);
    }
  }

  private pointerUp(e: PointerEvent): void {
    const d = this.drag;
    if (!d) return;
    this.drag = null;
    if (this.svg.hasPointerCapture(e.pointerId)) this.svg.releasePointerCapture(e.pointerId);
    const n = this.nodes.find((m) => m.id === d.id);
    if (d.moved && n) this.onMove(d.id, n.x, n.y, true);
    else this.onSelect(d.id);
    this.fit();
  }

  private key(e: KeyboardEvent, id: number): void {
    const n = this.nodes.find((m) => m.id === id);
    if (!n) return;
    const step: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      this.onSelect(id);
    } else if (step[e.key]) {
      e.preventDefault();
      n.x += step[e.key]![0];
      n.y += step[e.key]![1];
      this.onMove(id, n.x, n.y, true);
      this.fit();
      this.draw();
    }
  }
}
