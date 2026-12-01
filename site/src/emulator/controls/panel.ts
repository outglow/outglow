// The coordinator's ZCL panel: once the device has joined, the coordinator
// asks it for its endpoints and their clusters (ZDO Active_EP and
// Simple_Desc), and the panel shows the commands of those it has: On/Off,
// Level, Color Control (colour temperature in the device's range, hue and
// saturation, xy, as its ColorCapabilities tell), Scenes, Groups, Identify, and Read Attributes of any
// cluster with the attributes it knows. A command goes to the endpoint chosen
// or to a group; the device's replies are listed in words, here and in the log.
import { whiteLinear, encode, hexOf, type Rgb } from "../bulb/model.ts";
import { O, type ToWorker } from "../protocol.ts";
import {
  activeEndpoints,
  announceCapability,
  attrName,
  ATTRS,
  clusterName,
  cmds,
  describeReply,
  fmtValue,
  isGeneral,
  isZdo,
  readAttributesResponse,
  reportAttributes,
  RX_ON_WHEN_IDLE,
  simpleDescriptor,
  type Cmd,
  type Read,
  type Reply,
  type SimpleDescriptor,
} from "./zcl.ts";

const HA = 0x0104;

export const SLEEPY_NOTE =
  "A sleepy end device: its receiver is off while it sleeps. The coordinator holds what it sends to it until the device polls (every 5 s, every 0.5 s for 3 minutes after the join), " +
  "so a command or a read is answered at its next poll.";
const SLEEPY_RETRY_MS = 12_000;
const RETRY_MS = 3000;
const MAX_REPLIES = 6;

export const SWATCHES: readonly { name: string; hue: number; sat: number }[] = [
  { name: "Red", hue: 0, sat: 254 },
  { name: "Orange", hue: 21, sat: 254 },
  { name: "Yellow", hue: 42, sat: 254 },
  { name: "Green", hue: 85, sat: 254 },
  { name: "Cyan", hue: 127, sat: 254 },
  { name: "Blue", hue: 169, sat: 254 },
  { name: "Purple", hue: 197, sat: 254 },
  { name: "Pink", hue: 226, sat: 150 },
];

// The colour a hue and saturation stand for (ZCL hue 0..254 is 0..360°), for
// the swatches and the sliders' tracks.
export function hsvHex(hue: number, sat: number): string {
  const h = ((hue / 254) * 360) % 360;
  const s = sat / 254;
  const f = (n: number): number => {
    const k = (n + h / 60) % 6;
    return 1 - s * Math.max(0, Math.min(k, 4 - k, 1));
  };
  return hexOf([f(5), f(3), f(1)].map((v) => Math.round(v * 255)) as unknown as Rgb);
}

const kelvinHex = (mireds: number): string => hexOf(whiteLinear(1e6 / mireds).map((v) => Math.round(encode(v))) as unknown as Rgb);

const h4 = (n: number): string => `0x${n.toString(16).padStart(4, "0")}`;

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> & { cls?: string; data?: Record<string, string> } = {}, ...kids: (Node | string)[]): HTMLElementTagNameMap[K] {
  const { cls, data, ...rest } = props;
  const e = Object.assign(document.createElement(tag), rest);
  if (cls) e.className = cls;
  for (const [k, v] of Object.entries(data ?? {})) e.dataset[k] = v;
  e.append(...kids);
  return e;
}

function slider(id: string, label: string, min: number, max: number, value: number, fmt: (v: number) => string): { wrap: HTMLElement; input: HTMLInputElement; out: HTMLOutputElement } {
  const input = el("input", { type: "range", id, min: String(min), max: String(max), value: String(value) });
  const out = el("output");
  out.setAttribute("for", id);
  out.id = `${id}-value`;
  out.value = fmt(value);
  input.addEventListener("input", () => (out.value = fmt(Number(input.value))));
  const wrap = el("label", { cls: "zcl-slider", htmlFor: id } as Partial<HTMLLabelElement>, el("span", {}, label), input, out);
  return { wrap, input, out };
}

function num(input: HTMLInputElement, max: number): number | null {
  const v = Number(input.value.trim());
  return Number.isInteger(v) && v >= 0 && v <= max ? v : null;
}

export class ZclPanel {
  private short = -1;
  private eps: number[] = [];
  private desc = new Map<number, SimpleDescriptor>();
  private asked = { at: -Infinity, tries: 0, done: false };
  private now = 0;
  private caps: number | null = null;
  private readonly sections: HTMLElement[] = [];
  private readonly status: HTMLElement;
  private readonly epSel: HTMLSelectElement;
  private readonly toGroup: HTMLInputElement;
  private readonly group: HTMLInputElement;
  private readonly transition: HTMLSelectElement;
  private readonly level: HTMLInputElement;
  private readonly levelOut: HTMLOutputElement;
  private readonly ct: ReturnType<typeof slider>;
  private readonly hue: ReturnType<typeof slider>;
  private readonly sat: ReturnType<typeof slider>;
  private readonly x: HTMLInputElement;
  private readonly y: HTMLInputElement;
  private readonly sceneGroup: HTMLInputElement;
  private readonly scene: HTMLInputElement;
  private readonly readCluster: HTMLSelectElement;
  private readonly readAttr: HTMLSelectElement;
  private readonly replies: HTMLOListElement;
  private sleepy = false;
  private readonly values: HTMLDListElement;
  private readonly reported = new Map<string, { cluster: number; read: Read; t: number }>();

  constructor(
    private readonly host: HTMLElement,
    private readonly send: (m: ToWorker) => void,
    private readonly note: (text: string) => void,
  ) {
    host.replaceChildren();
    this.status = el("p", { cls: "zcl-status muted small" }, "Waiting for the device to join…");
    this.epSel = el("select", { id: "zcl-ep", disabled: true }, el("option", { value: "1" }, "1"));
    this.epSel.addEventListener("change", () => this.chosen());
    this.toGroup = el("input", { type: "checkbox", id: "zcl-to-group" });
    this.group = el("input", { type: "text", id: "zcl-group", value: "0x0001", inputMode: "text", size: 7, spellcheck: false });
    this.transition = el("select", { id: "zcl-transition" });
    for (const [t, label] of [[0, "instant"], [5, "0.5 s"], [10, "1 s"], [30, "3 s"]] as const) this.transition.add(new Option(label, String(t), false, t === 5));
    const target = el(
      "div",
      { cls: "zcl-target" },
      el("label", { cls: "field inline", htmlFor: "zcl-ep" } as Partial<HTMLLabelElement>, el("span", {}, "Endpoint"), this.epSel),
      el("label", { cls: "check" }, this.toGroup, "to group"),
      this.group,
      el("label", { cls: "field inline", htmlFor: "zcl-transition" } as Partial<HTMLLabelElement>, el("span", {}, "Transition"), this.transition),
      el("button", { type: "button", id: "permit", onclick: () => this.send({ type: "permit", seconds: 60 }) }, "Permit joining 60 s"),
    );

    const onoff = el(
      "div",
      { cls: "seg", role: "group" } as Partial<HTMLDivElement>,
      ...[cmds.on, cmds.off, cmds.toggle].map((c) => el("button", { type: "button", onclick: () => this.cmd(c()) }, c().name)),
    );
    onoff.setAttribute("aria-label", "On/Off");
    const effect = el("button", { type: "button", onclick: () => this.cmd(cmds.offWithEffect()) }, "Off with effect");

    const lv = slider("level", "Level", 1, 254, 254, String);
    this.level = lv.input;
    this.levelOut = lv.out;
    this.level.addEventListener("change", () => this.cmd(cmds.level(Number(this.level.value), this.tenths())));

    this.ct = slider("zcl-ct", "Colour temperature", 153, 454, 250, (m) => `${Math.round(1e6 / m / 10) * 10} K`);
    this.ct.input.addEventListener("change", () => this.cmd(cmds.ct(Number(this.ct.input.value), this.tenths())));
    this.hue = slider("zcl-hue", "Hue", 0, 254, 0, (h) => `${Math.round((h / 254) * 360)}°`);
    this.sat = slider("zcl-sat", "Saturation", 0, 254, 254, (s) => `${Math.round((s / 254) * 100)} %`);
    const hs = (): void => this.cmd(cmds.hueSat(Number(this.hue.input.value), Number(this.sat.input.value), this.tenths()));
    this.hue.input.addEventListener("change", hs);
    this.sat.input.addEventListener("change", hs);
    this.hue.input.addEventListener("input", () => this.paintSat());
    this.hue.input.classList.add("track-hue");
    this.sat.input.classList.add("track-sat");
    this.ct.input.classList.add("track-ct");
    const swatches = el(
      "div",
      { cls: "zcl-swatches", role: "group" } as Partial<HTMLDivElement>,
      ...SWATCHES.map((s) => {
        const b = el("button", { type: "button", cls: "swatch", title: `${s.name}: Move to Hue and Saturation ${s.hue}, ${s.sat}`, onclick: () => this.pick(s.hue, s.sat) }, el("i", { ariaHidden: "true" } as Partial<HTMLElement>), s.name);
        b.style.setProperty("--sw", hsvHex(s.hue, s.sat));
        b.dataset.hue = String(s.hue);
        return b;
      }),
    );
    swatches.setAttribute("aria-label", "Colours");
    this.x = el("input", { type: "number", id: "zcl-x", min: "0", max: "0.996", step: "0.001", value: "0.640" });
    this.y = el("input", { type: "number", id: "zcl-y", min: "0", max: "0.996", step: "0.001", value: "0.330" });
    const xy = el(
      "div",
      { cls: "zcl-row" },
      el("label", { cls: "field inline", htmlFor: "zcl-x" } as Partial<HTMLLabelElement>, el("span", {}, "x"), this.x),
      el("label", { cls: "field inline", htmlFor: "zcl-y" } as Partial<HTMLLabelElement>, el("span", {}, "y"), this.y),
      el("button", { type: "button", onclick: () => this.cmd(cmds.xy(Number(this.x.value), Number(this.y.value), this.tenths())) }, "Move to Color (xy)"),
    );

    this.sceneGroup = el("input", { type: "text", id: "zcl-scene-group", value: "0x0000", size: 7, spellcheck: false });
    this.scene = el("input", { type: "number", id: "zcl-scene", min: "0", max: "255", value: "1" });
    const scenes = el(
      "div",
      { cls: "zcl-row" },
      el("label", { cls: "field inline", htmlFor: "zcl-scene-group" } as Partial<HTMLLabelElement>, el("span", {}, "Group"), this.sceneGroup),
      el("label", { cls: "field inline", htmlFor: "zcl-scene" } as Partial<HTMLLabelElement>, el("span", {}, "Scene"), this.scene),
      el("button", { type: "button", onclick: () => this.scenes(cmds.storeScene) }, "Store"),
      el("button", { type: "button", onclick: () => this.scenes(cmds.recallScene) }, "Recall"),
    );
    const groups = el(
      "div",
      { cls: "zcl-row" },
      el("button", { type: "button", onclick: () => this.groups(cmds.addGroup) }, "Add to group"),
      el("button", { type: "button", onclick: () => this.groups(cmds.removeGroup) }, "Remove from group"),
      el("span", { cls: "muted small" }, "the group of “to group” above"),
    );
    const identify = el("button", { type: "button", onclick: () => this.cmd(cmds.identify(5)) }, "Identify 5 s");

    this.readCluster = el("select", { id: "zcl-read-cluster" });
    this.readAttr = el("select", { id: "zcl-read-attr" });
    this.readCluster.addEventListener("change", () => this.fillAttrs());
    const read = el(
      "div",
      { cls: "zcl-row" },
      this.readCluster,
      this.readAttr,
      el("button", { type: "button", id: "zcl-read", onclick: () => this.cmd(cmds.read(Number(this.readCluster.value), [Number(this.readAttr.value)])) }, "Read"),
    );
    this.replies = el("ol", { cls: "zcl-replies", id: "zcl-replies" });
    this.replies.setAttribute("aria-live", "polite");
    this.values = el("dl", { cls: "zcl-values", id: "zcl-values" });

    const sec = (title: string, needs: number | null, ...kids: Node[]): HTMLElement => {
      const s = el("div", { cls: "zcl-sec" }, el("h3", {}, title), el("div", { cls: "zcl-body" }, ...kids));
      if (needs !== null) s.dataset.needs = String(needs);
      if (title === "Colour") s.dataset.caps = String(0x01 | 0x08);
      if (title === "White") s.dataset.caps = String(0x10);
      if (title === "Reported values") s.dataset.sleepy = "1";
      this.sections.push(s);
      return s;
    };
    host.append(
      el("legend", { cls: "visually-hidden" }, "ZCL commands from the coordinator"),
      target,
      this.status,
      sec("On/Off", 0x0006, el("div", { cls: "zcl-row" }, onoff, effect)),
      sec("Level", 0x0008, lv.wrap),
      sec("Colour", 0x0300, swatches, this.hue.wrap, this.sat.wrap, xy),
      sec("White", 0x0300, this.ct.wrap),
      sec("Scenes", 0x0005, scenes),
      sec("Groups", 0x0004, groups),
      sec("Identify", 0x0003, identify),
      sec("Reported values", null, this.values, el("p", { cls: "muted small zcl-sleepy-note" }, SLEEPY_NOTE)),
      sec("Read attribute", null, read),
      sec("Replies", null, this.replies),
    );
    this.paintSat();
    this.paintCt();
    this.show(null);
  }

  // A new image: nothing known of the device yet.
  reset(): void {
    this.short = -1;
    this.eps = [];
    this.desc.clear();
    this.asked = { at: -Infinity, tries: 0, done: false };
    this.caps = null;
    this.replies.replaceChildren();
    this.sleepy = false;
    this.reported.clear();
    this.values.replaceChildren();
    this.status.textContent = "Waiting for the device to join…";
    this.show(null);
  }

  get clusters(): Set<number> {
    const ep = Number(this.epSel.value);
    return new Set(this.desc.get(ep)?.inputs ?? []);
  }

  private tenths(): number {
    return Number(this.transition.value);
  }

  private target(): { ep: number; group: number | null } | null {
    if (!this.toGroup.checked) return { ep: Number(this.epSel.value) || 1, group: null };
    const g = num(this.group, 0xffff);
    if (g === null) {
      this.note("the group is a number 0..0xffff, as 1 or 0x0001");
      return null;
    }
    return { ep: 1, group: g };
  }

  cmd(c: Cmd): void {
    const t = this.target();
    if (!t) return;
    this.send({ type: "zcl", cluster: c.cluster, cmd: c.cmd, payload: c.payload, ep: t.ep, group: t.group, general: c.general ?? false });
    this.note(`→ ${c.name} to ${t.group === null ? `endpoint ${t.ep}` : `group ${h4(t.group)}`}`);
  }

  private pick(hue: number, sat: number): void {
    this.hue.input.value = String(hue);
    this.sat.input.value = String(sat);
    this.hue.input.dispatchEvent(new Event("input"));
    this.sat.input.dispatchEvent(new Event("input"));
    this.cmd(cmds.hueSat(hue, sat, this.tenths()));
  }

  private scenes(make: (g: number, s: number) => Cmd): void {
    const g = num(this.sceneGroup, 0xffff);
    const s = num(this.scene, 255);
    if (g === null || s === null) return this.note("a scene is a group 0..0xffff and a scene 0..255");
    this.cmd(make(g, s));
  }

  private groups(make: (g: number) => Cmd): void {
    const g = num(this.group, 0xffff);
    if (g === null) return this.note("the group is a number 0..0xffff, as 1 or 0x0001");
    const c = make(g);
    const ep = Number(this.epSel.value) || 1;
    this.send({ type: "zcl", cluster: c.cluster, cmd: c.cmd, payload: c.payload, ep, group: null });
    this.note(`→ ${c.name} to endpoint ${ep}`);
  }

  private paintSat(): void {
    const h = Number(this.hue.input.value);
    this.sat.input.style.setProperty("--to", hsvHex(h, 254));
  }

  private paintCt(): void {
    const lo = Number(this.ct.input.min);
    const hi = Number(this.ct.input.max);
    this.ct.input.style.setProperty("--cold", kelvinHex(lo));
    this.ct.input.style.setProperty("--warm", kelvinHex(hi));
  }

  private fillAttrs(): void {
    const c = Number(this.readCluster.value);
    this.readAttr.replaceChildren(...(ATTRS[c] ?? [{ id: 0, name: "0x0000" }]).map((a) => new Option(`${a.name} (${h4(a.id)})`, String(a.id))));
  }

  // Which sections show: before discovery only On/Off and Level, which every
  // image has; after it those of the clusters of the endpoint chosen.
  private show(have: Set<number> | null): void {
    for (const s of this.sections) {
      const needs = s.dataset.needs ? Number(s.dataset.needs) : null;
      const caps = s.dataset.caps ? Number(s.dataset.caps) : null;
      s.hidden = (needs !== null && (have ? !have.has(needs) : this.sleepy || (needs !== 0x0006 && needs !== 0x0008))) || (caps !== null && this.caps !== null && (this.caps & caps) === 0);
      if (s.dataset.sleepy) s.hidden = !this.sleepy;
    }
    this.host.dataset.sleepy = String(this.sleepy);
    const list = have ? [...have].sort((a, b) => a - b) : this.sleepy ? [] : [0x0006, 0x0008];
    const keep = this.readCluster.value;
    this.readCluster.replaceChildren(...list.map((c) => new Option(clusterName(c), String(c))));
    if (list.includes(Number(keep))) this.readCluster.value = keep;
    this.fillAttrs();
    this.host.dataset.clusters = have ? list.map(h4).join(" ") : "";
  }

  private ask(): void {
    if (this.short < 0) return;
    this.asked.at = this.now;
    this.asked.tries++;
    const addr = [this.short & 0xff, this.short >> 8];
    if (!this.eps.length) this.send({ type: "zdo", cluster: 0x0005, payload: addr });
    else for (const ep of this.eps) if (!this.desc.has(ep)) this.send({ type: "zdo", cluster: 0x0004, payload: [...addr, ep] });
  }

  private discovered(): void {
    this.asked.done = true;
    const eps = [...this.desc.values()].filter((d) => d.profile === HA).sort((a, b) => a.ep - b.ep);
    const light = eps.find((d) => d.inputs.includes(0x0006)) ?? eps[0];
    this.epSel.replaceChildren(...eps.map((d) => new Option(`${d.ep}${d.inputs.includes(0x0006) ? " (light)" : ""}`, String(d.ep))));
    if (light) this.epSel.value = String(light.ep);
    this.epSel.disabled = eps.length < 2;
    this.chosen();
    if (this.clusters.has(0x0300)) this.cmd(cmds.read(0x0300, [0x400a, 0x400b, 0x400c, 0x0007, 0x0000, 0x0001]));
  }

  private chosen(): void {
    this.status.textContent = `Endpoint ${this.epSel.value}: ${[...this.clusters].sort((a, b) => a - b).map(clusterName).join(", ")}.`;
    this.show(this.clusters);
  }

  private reply(r: Reply): void {
    const text = describeReply(r);
    const li = el("li", {}, el("span", { cls: "zcl-t" }, `${(r.t / 1000).toFixed(1)} s`), text);
    this.replies.prepend(li);
    while (this.replies.children.length > MAX_REPLIES) this.replies.lastElementChild?.remove();
    this.note(`← ${text}`);
  }

  // A sleepy end device, told by its Device_annce: no discovery, no commands,
  // the values it reports.
  private announced(r: Reply): void {
    const cap = announceCapability(r.payload);
    if (cap === null) return;
    const sleepy = (cap & RX_ON_WHEN_IDLE) === 0;
    if (sleepy === this.sleepy) return;
    this.sleepy = sleepy;
    if (sleepy && this.short >= 0 && !this.asked.done) this.status.textContent = this.sleepyStatus();
    this.show(this.asked.done ? this.clusters : null);
  }

  private sleepyStatus(): string {
    return `Joined as ${h4(this.short)}: a sleepy end device, its receiver off when idle. Asking for its endpoints and clusters, answered at its polls…`;
  }

  private keep(r: Reply, reads: Read[]): void {
    for (const a of reads) if (a.status === 0) this.reported.set(`${r.cluster}/${a.id}`, { cluster: r.cluster, read: a, t: r.t });
    if (!reads.length) return;
    const rows = [...this.reported.values()].sort((a, b) => a.cluster - b.cluster || a.read.id - b.read.id);
    this.values.replaceChildren(
      ...rows.map((v) => {
        const d = el("div", { cls: "zcl-value", data: { cluster: h4(v.cluster), attr: h4(v.read.id) } });
        d.append(el("dt", {}, `${clusterName(v.cluster)} · ${attrName(v.cluster, v.read.id)}`), el("dd", {}, el("strong", {}, fmtValue(v.cluster, v.read)), el("span", { cls: "muted small" }, ` at ${(v.t / 1000).toFixed(1)} s`)));
        return d;
      }),
    );
  }

  private learn(r: Reply): void {
    if (isGeneral(r) && r.cmd === 0x0a) this.keep(r, reportAttributes(r.payload));
    if (isGeneral(r) && r.cmd === 0x01) this.keep(r, readAttributesResponse(r.payload));
    if (!isGeneral(r) || r.cmd !== 0x01) return;
    for (const a of readAttributesResponse(r.payload)) {
      if (a.status !== 0 || typeof a.value !== "number") continue;
      const v = a.value;
      if (r.cluster === 0x0008 && a.id === 0x0000) {
        this.level.value = String(v);
        this.levelOut.value = String(v);
      }
      if (r.cluster !== 0x0300) continue;
      if (a.id === 0x400a) {
        this.caps = v;
        this.show(this.asked.done ? this.clusters : null);
      }
      if (a.id === 0x400b && v > 0) this.ct.input.min = String(v);
      if (a.id === 0x400c && v > 0) this.ct.input.max = String(v);
      if (a.id === 0x400b || a.id === 0x400c) this.paintCt();
      if (a.id === 0x0007) this.ct.input.value = String(v);
      if (a.id === 0x0000) this.hue.input.value = String(v);
      if (a.id === 0x0001) this.sat.input.value = String(v);
      for (const s of [this.ct, this.hue, this.sat]) s.input.dispatchEvent(new Event("input"));
    }
  }

  // Each state from the worker: the device's address, its replies.
  update(obs: Float64Array, replies: readonly Reply[]): void {
    this.now = obs[O.now] ?? 0;
    const short = obs[O.joined] === 1 ? (obs[O.short] ?? -1) : -1;
    if (short !== this.short) {
      this.short = short;
      this.eps = [];
      this.desc.clear();
      this.asked = { at: -Infinity, tries: 0, done: false };
      this.caps = null;
      this.status.textContent = short < 0 ? "Waiting for the device to join…" : this.sleepy ? this.sleepyStatus() : `Joined as ${h4(short)}: asking the device for its endpoints and clusters…`;
      this.show(null);
    }
    for (const r of replies) if (isZdo(r) && r.cluster === 0x0013) this.announced(r);
    for (const r of replies) {
      if (isZdo(r) && r.cluster === 0x0013) continue;
      if (isZdo(r) && r.cluster === 0x8005 && !this.eps.length) {
        this.eps = activeEndpoints(r.payload) ?? [];
        this.ask();
      } else if (isZdo(r) && r.cluster === 0x8004) {
        const d = simpleDescriptor(r.payload);
        if (d) this.desc.set(d.ep, d);
        if (!this.asked.done && this.eps.length && this.eps.every((e) => this.desc.has(e))) this.discovered();
      } else if (!isZdo(r)) {
        this.learn(r);
        this.reply(r);
      }
    }
    const retry = this.sleepy ? SLEEPY_RETRY_MS : RETRY_MS;
    if (this.short >= 0 && !this.asked.done && this.now - this.asked.at > retry && this.asked.tries < 4) this.ask();
    if (this.asked.tries >= 4 && !this.asked.done && this.now - this.asked.at > retry) this.status.textContent = "The device did not tell its clusters: the basic commands only.";
  }
}

