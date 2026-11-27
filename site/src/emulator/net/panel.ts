// The card of the network: the ready layouts, the walls, adding and removing
// nodes, the map and a list of the nodes that says what the map draws in
// words (address, role, parent and the LQI it hears its parent at).
import { NODE_KIND, RADIO } from "../protocol.ts";
import { NetMap, type MapNames } from "./map.ts";
import { kindName, LAYOUTS, linksOf, nodesOf, parentOf, reachOf, type NetLink, type NetNode } from "./model.ts";

export interface NetElements {
  layout: HTMLSelectElement;
  walls: HTMLInputElement;
  wallsOut: HTMLOutputElement;
  addWhat: HTMLSelectElement;
  add: HTMLButtonElement;
  remove: HTMLButtonElement;
  map: HTMLElement;
  list: HTMLElement;
  note: HTMLElement;
  speed: HTMLElement;
}

export interface AddChoice {
  value: string;
  label: string;
}

const fmtShort = (n: number) => `0x${n.toString(16).padStart(4, "0")}`;

export class NetPanel {
  readonly map: NetMap;
  nodes: NetNode[] = [];
  links: NetLink[] = [];
  private rows = new Map<number, HTMLLIElement>();
  onLayout: (id: string) => void = () => {};
  onWalls: (db: number) => void = () => {};
  onAdd: (what: string) => void = () => {};
  onRemove: (id: number) => void = () => {};
  onSelect: (id: number) => void = () => {};

  constructor(
    private readonly e: NetElements,
    private readonly names: MapNames,
  ) {
    for (const l of LAYOUTS) e.layout.add(new Option(l.title, l.id));
    e.layout.addEventListener("change", () => this.onLayout(e.layout.value));
    e.walls.min = "0";
    e.walls.max = String(RADIO.maxWalls);
    e.walls.step = "0.5";
    e.walls.addEventListener("input", () => {
      this.showWalls();
      this.map.setWalls(Number(e.walls.value));
      this.onWalls(Number(e.walls.value));
    });
    e.add.addEventListener("click", () => this.onAdd(e.addWhat.value));
    e.remove.addEventListener("click", () => this.onRemove(this.map.selected));
    this.map = new NetMap(e.map, names);
    this.map.onSelect = (id) => this.onSelect(id);
  }

  get walls(): number {
    return Number(this.e.walls.value);
  }

  setLayout(id: string, walls: number): void {
    this.e.layout.value = id;
    this.e.walls.value = String(walls);
    this.showWalls();
    this.map.setWalls(walls);
    this.e.note.textContent = LAYOUTS.find((l) => l.id === id)?.note ?? "";
  }

  setChoices(list: readonly AddChoice[]): void {
    this.e.addWhat.replaceChildren(...list.map((c) => new Option(c.label, c.value)));
    this.e.add.disabled = !list.length;
  }

  private showWalls(): void {
    const w = Number(this.e.walls.value);
    const r = reachOf(w);
    this.e.wallsOut.value = `${w} dB/m, reach ${Math.round(r.far)} m`;
  }

  reset(): void {
    this.map.clearAll();
    this.rows.clear();
    this.e.list.replaceChildren();
    this.nodes = [];
    this.links = [];
  }

  select(id: number): void {
    this.map.selected = id;
    const n = this.nodes.find((m) => m.id === id);
    const chips = this.nodes.filter((m) => m.present && m.kind === NODE_KIND.device).length;
    this.e.remove.disabled = !n || n.kind === NODE_KIND.coord || !n.present || (n.kind === NODE_KIND.device && chips < 2);
    this.e.remove.textContent = n && n.kind !== NODE_KIND.coord ? `Remove ${this.names.name(id)}` : "Remove";
    for (const [k, li] of this.rows) li.classList.toggle("selected", k === id);
  }

  update(nodes: Float64Array, links: Float64Array, count: number, now: number): void {
    this.nodes = nodesOf(nodes, count);
    this.links = linksOf(links);
    this.map.update(this.nodes, this.links, now);
    this.list();
  }

  speed(chips: number, capacity: number, cpi: number): void {
    const behind = capacity > 0 && capacity < 1.05;
    this.e.speed.classList.toggle("warn", behind && chips > 1);
    this.e.speed.textContent =
      chips > 1
        ? `${chips} chips emulated in one worker, each in turn: this device runs them at ×${capacity.toFixed(1)} of real time at cpi ${cpi}.` +
          (behind ? " It cannot keep up: choose a higher cpi above, or take a chip out." : "")
        : "";
  }

  private link(a: number, b: number): NetLink | undefined {
    const [x, y] = a < b ? [a, b] : [b, a];
    return this.links.find((l) => l.a === x && l.b === y);
  }

  private list(): void {
    const shown = new Set<number>();
    for (const n of this.nodes) {
      if (!n.present) continue;
      shown.add(n.id);
      let li = this.rows.get(n.id);
      if (!li) {
        li = document.createElement("li");
        const b = document.createElement("button");
        b.type = "button";
        b.className = "net-row";
        b.addEventListener("click", () => this.onSelect(n.id));
        for (const c of ["net-name", "net-what", "net-state"]) {
          const s = document.createElement("span");
          s.className = c;
          b.append(s);
        }
        li.append(b);
        this.e.list.append(li);
        this.rows.set(n.id, li);
      }
      li.classList.toggle("selected", n.id === this.map.selected);
      li.classList.toggle("off", !n.power);
      const [name, what, state] = [...li.querySelectorAll("span")];
      const p = parentOf(this.nodes, n);
      const l = p ? this.link(n.id, p.id) : undefined;
      const role = n.router === null ? "" : n.router ? (n.kind === NODE_KIND.coord ? "" : "router") : "end device";
      const text = [
        this.names.name(n.id),
        [n.kind === NODE_KIND.device ? this.names.what(n.id) : kindName(n.kind), role].filter(Boolean).join(", "),
        !n.power
          ? "off"
          : n.kind === NODE_KIND.coord
            ? "0x0000, forms the network"
            : n.short === null
              ? "joining…"
              : `${fmtShort(n.short)}${p ? `, parent ${this.names.name(p.id)}${l ? ` at LQI ${l.lqi}` : ""}` : ""}${n.sleep >= 0 ? ", asleep" : ""}`,
      ];
      if (name!.textContent !== text[0]) name!.textContent = text[0]!;
      if (what!.textContent !== text[1]) what!.textContent = text[1]!;
      if (state!.textContent !== text[2]) state!.textContent = text[2]!;
    }
    for (const [id, li] of this.rows) {
      if (shown.has(id)) continue;
      li.remove();
      this.rows.delete(id);
    }
    this.select(this.map.selected);
  }
}
