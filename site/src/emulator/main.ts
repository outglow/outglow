// The emulator page: picks an image (ours from emulator/index.json, or the
// user's own files), places it in flash, runs it in a worker and draws what
// the worker reports, once per animation frame.
import { CPIS, SPEEDS, isSensor, parseCatalog, readState, titleOf, writeState, type Catalog, type CatalogImage, type PageState } from "./catalog.ts";
import type { FlashLayout } from "./boards.gen.ts";
import { boardOf, counterSector, describe, LAYOUT_NAMES, macSector, parseManifest, place, type Manifest, type Placement } from "./image.ts";
import { copyText } from "./log/clipboard.ts";
import { EntryBuilder, event, type Entry } from "./log/entries.ts";
import { Reorder } from "./log/order.ts";
import { LogPanel } from "./log/panel.ts";
import { FwPanel } from "./log/fwpanel.ts";
import { fwEntries, fwTextName, type FwEntry } from "./log/firmware.ts";
import { download, pcapName } from "./log/pcap.ts";
import { layersOf, parseBatch } from "./records.ts";
import { PinsPanel } from "./pins/panel.ts";
import { KIND, NODE_COORD, NODE_KIND, NWK_KEY, O, PCAP_FRAMES, type ChipImage, type FromWorker, type LogLine, type NodeSpec, type ToWorker } from "./protocol.ts";
import { NetPanel } from "./net/panel.ts";
import { freeSpot, imageFor, kindName, layoutOf, type Role } from "./net/model.ts";
import { MAX_FW_ENTRIES } from "./log/fwpanel.ts";
import { RADIO } from "./protocol.ts";
import { Status } from "./status.ts";
import { makeView, type ImageInfo, type View } from "./view.ts";
import { LILYGO } from "./board/lilygo.ts";
import { pinRoles } from "./bulb/model.ts";
import { ZclPanel } from "./controls/panel.ts";
import { PowerPanel } from "./controls/power.ts";
import { CurrentPanel, ledsOf } from "./power/panel.ts";
import { About } from "./about.ts";
import { benchRuns } from "./bench/options.ts";
import { runBenchPage } from "./bench/page.ts";
import { SpeedNotice } from "./bench/speed.ts";
import { SleepPanel } from "./sleep/panel.ts";
import { wakeOf } from "./sleep/model.ts";
import { isGeneral, isZdo } from "./controls/zcl.ts";
import { BlePanel } from "./ble/panel.ts";

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

const imageSel = $<HTMLSelectElement>("image-select");
const ownInput = $<HTMLInputElement>("own-files");
const whereEl = $("where");
const layoutAsk = $("layout-ask");
const layoutSel = $<HTMLSelectElement>("layout-select");
const startBtn = $<HTMLButtonElement>("start");
const pauseBtn = $<HTMLButtonElement>("pause");
const speedSel = $<HTMLSelectElement>("speed");
const cpiSel = $<HTMLSelectElement>("cpi");
const coordBox = $<HTMLInputElement>("coord");
const errorEl = $("error");
const controls = $<HTMLFieldSetElement>("controls");
const powerBox = $<HTMLFieldSetElement>("power");
const viewHost = $("view");
const viewTitle = $("view-title");
const viewNote = $("view-note");

const log = new LogPanel({
  view: $("emu-log"),
  follow: $<HTMLInputElement>("log-follow"),
  clear: $<HTMLButtonElement>("log-clear"),
  copy: $<HTMLButtonElement>("log-copy"),
  count: $("log-count"),
  from: $<HTMLSelectElement>("log-from"),
  layer: $<HTMLSelectElement>("log-layer"),
  cluster: $<HTMLSelectElement>("log-cluster"),
  noAck: $<HTMLInputElement>("log-no-ack"),
  noLinkStatus: $<HTMLInputElement>("log-no-ls"),
  text: $<HTMLInputElement>("log-text"),
  hidden: $("log-hidden"),
  reset: $<HTMLButtonElement>("log-reset"),
});
const fw = new FwPanel({
  view: $("fw-log"),
  follow: $<HTMLInputElement>("fw-follow"),
  copy: $<HTMLButtonElement>("fw-copy"),
  save: $<HTMLButtonElement>("fw-save"),
  clear: $<HTMLButtonElement>("fw-clear"),
  count: $("fw-count"),
  level: $<HTMLSelectElement>("fw-level"),
  sub: $<HTMLSelectElement>("fw-sub"),
  text: $<HTMLInputElement>("fw-text"),
  hidden: $("fw-hidden"),
});
fw.onSave = (text) => download(new TextEncoder().encode(`${text}\n`), fwTextName(new Date(), latestNow), "text/plain");
const fwBadge = $("fw-badge");
const fwNote = $("fw-note");
const fwNoteText = $("fw-note-text");
const fwTrace = $<HTMLButtonElement>("fw-trace");
const tabs = { frames: [$("tab-frames"), $("pane-frames")], fw: [$("tab-fw"), $("pane-fw")] } as const;
function showTab(which: keyof typeof tabs): void {
  for (const [k, [tab, pane]] of Object.entries(tabs)) {
    const on = k === which;
    tab.setAttribute("aria-selected", String(on));
    tab.tabIndex = on ? 0 : -1;
    pane.hidden = !on;
  }
}
for (const k of Object.keys(tabs) as (keyof typeof tabs)[]) {
  const tab = tabs[k][0];
  tab.addEventListener("click", () => showTab(k));
  tab.addEventListener("keydown", (e) => {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    const next = k === "frames" ? "fw" : "frames";
    showTab(next);
    tabs[next][0].focus();
  });
}
const pcapBtn = $<HTMLButtonElement>("pcap-download");
const pcapNote = $("pcap-note");
const keyCopy = $<HTMLButtonElement>("key-copy");
$("nwk-key").textContent = NWK_KEY;
pcapNote.textContent = `The last ${PCAP_FRAMES.toLocaleString("en-US")} frames on air, each with its FCS, for Wireshark or tshark.`;
let builder = new EntryBuilder();
const reorder = new Reorder<Entry>();
let noteSeq = -1;
const status = new Status();
const pins = new PinsPanel($("pins"), $("pins-head"));
pins.onHover((pin) => view?.highlight?.(pin));
pins.onHold((pin, level) => hold(pin, level));
const zcl = new ZclPanel(controls, (m) => send(m), (text) => log.note(text));
const power = new PowerPanel(powerBox, (m) => send(m));
const current = new CurrentPanel($("current"));
const sleep = new SleepPanel($("sleep"));
const about = new About();
// The nodes of the world as the page knows them: a chip with its image, the
// coordinator, a scripted node; by their number in the module.
interface PageNode {
  name: string;
  prepared: Prepared | null;
  kind: number;
  glyph: string;
}
let pageNodes = new Map<number, PageNode>();
const waitingAdd = new Map<string, PageNode>();
const fwLines = new Map<number, FwEntry[]>();
// The chip the board, pins, current, ZCL and firmware panels show.
let shown = 0;
const netPanel = new NetPanel(
  {
    layout: $<HTMLSelectElement>("net-layout"),
    walls: $<HTMLInputElement>("net-walls"),
    wallsOut: $<HTMLOutputElement>("net-walls-out"),
    addWhat: $<HTMLSelectElement>("net-add-what"),
    add: $<HTMLButtonElement>("net-add"),
    remove: $<HTMLButtonElement>("net-remove"),
    map: $("net-map"),
    list: $("net-list"),
    note: $("net-note"),
    speed: $("net-speed"),
  },
  {
    name: (id) => pageNodes.get(id)?.name ?? `node ${id}`,
    what: (id) => {
      const n = pageNodes.get(id);
      return n?.prepared ? n.prepared.title : kindName(n?.kind ?? -1);
    },
    glyph: (id) => pageNodes.get(id)?.glyph ?? "?",
  },
);
const blePanel = new BlePanel($("ble"), (m) => send(m), { name: (id) => pageNodes.get(id)?.name ?? `node ${id}` }, (cpi) => {
  cpiSel.value = String(cpi);
  setState({ cpi });
  void start();
});
let walls: number = RADIO.defaultWalls;
const speed = new SpeedNotice($("st-speed"), $("speed-note"), (cpi) => {
  cpiSel.value = String(cpi);
  setState({ cpi });
  void start();
});

interface Own {
  bin: File;
  elf: File | null;
  manifest: File | null;
}

let catalog: Catalog | null = null;
let state: PageState = readState(location.search);
let own: Own | null = null;
let worker: Worker | null = null;
let view: View | null = null;
let latest: Extract<FromWorker, { type: "state" }> | null = null;
let latestNow = 0;
let paused = false;
let generation = 0;

for (const s of SPEEDS) speedSel.add(new Option(s.label, String(s.value), false, s.value === state.speed));
for (const c of CPIS) cpiSel.add(new Option(String(c), String(c), false, c === state.cpi));
for (const [k, name] of Object.entries(LAYOUT_NAMES)) layoutSel.add(new Option(name, k));

function showError(text: string | null): void {
  errorEl.hidden = !text;
  errorEl.textContent = text ?? "";
}

function send(m: ToWorker, transfer: Transferable[] = []): void {
  worker?.postMessage(m, transfer);
}

function hold(pin: number, level: -1 | 0 | 1): void {
  pins.showHold(pin, level);
  view?.showHold?.(pin, level);
  send({ type: "hold", pin, level });
}

function setState(next: Partial<PageState>): void {
  state = { ...state, ...next };
  history.replaceState(null, "", `${location.pathname}${writeState(state)}${location.hash}`);
}

async function fetchBytes(path: string): Promise<Uint8Array<ArrayBuffer>> {
  const r = await fetch(new URL(`emulator/${path}`, location.href));
  if (!r.ok) throw new Error(`emulator/${path}: HTTP ${r.status}`);
  return new Uint8Array(await r.arrayBuffer());
}

interface Prepared {
  image: Uint8Array<ArrayBuffer>;
  elf: Uint8Array<ArrayBuffer> | null;
  placement: Placement;
  info: ImageInfo;
  title: string;
  /** The address of the firmware's ring ZB_TRACE; null when the image has none, undefined when only its ELF can tell. */
  ring: number | null | undefined;
  trace: CatalogImage | null;
}

async function prepareCatalog(item: CatalogImage): Promise<Prepared> {
  const [image, m] = await Promise.all([fetchBytes(item.bin), fetchBytes(item.manifest)]);
  const manifest = parseManifest(JSON.parse(new TextDecoder().decode(m)));
  const placement = (await place(image, { manifest }))!;
  const trace = (item.trace && catalog?.images.find((i) => i.id === item.trace)) || null;
  return { image, elf: null, placement, info: infoOf(placement.board, manifest, true), title: titleOf(item), ring: manifest.symbols.ZB_TRACE ?? null, trace };
}

// The sensor image reads PD7 and PA1 as buttons to GND (bulb-tc32's sensor INPUTS).
const SENSOR_BUTTONS = ["PD7", "PA1"];

function infoOf(board: string | null, manifest: Manifest | null, ours: boolean): ImageInfo {
  const b = boardOf(board);
  const buttons = manifest && isSensor(manifest.variant) ? SENSOR_BUTTONS : [];
  return { board, kind: manifest?.kind ?? b?.kind ?? "", devboard: b?.devboard ?? null, ours, buttons };
}

async function prepareOwn(o: Own): Promise<Prepared | null> {
  const image = new Uint8Array(await o.bin.arrayBuffer());
  const elf = o.elf ? new Uint8Array(await o.elf.arrayBuffer()) : null;
  const manifest = o.manifest ? parseManifest(JSON.parse(await o.manifest.text())) : null;
  const layout = layoutAsk.hidden ? null : (layoutSel.value as FlashLayout);
  const placement = await place(image, { manifest, elf: elf !== null, layout });
  if (!placement) {
    layoutAsk.hidden = false;
    whereEl.textContent = "Choose the flash layout below, then Start. Without the ELF the idle loop is emulated in full, 2–4 times slower.";
    return null;
  }
  const ours = placement.board !== null && boardOf(placement.board) !== null;
  const ring = manifest?.symbols.ZB_TRACE ?? (elf ? undefined : null);
  return { image, elf, placement, info: infoOf(placement.board, manifest, ours), title: o.bin.name, ring, trace: null };
}

function stop(): void {
  worker?.terminate();
  worker = null;
  view?.destroy();
  view = null;
  latest = null;
  controls.disabled = true;
  powerBox.disabled = true;
  pauseBtn.disabled = true;
  pcapBtn.disabled = true;
}

function logState(m: Extract<FromWorker, { type: "state" }>): void {
  for (const bytes of m.records) {
    const batch = parseBatch(bytes);
    reorder.push(builder.add(batch));
    blePanel.records(batch.records);
    let shownFrame = -1;
    for (const r of batch.records) {
      if (r.kind === KIND.wake && r.node === shown) sleep.wake(wakeOf(r));
      else if (r.kind === KIND.frame) shownFrame = r.node === shown ? r.seq : -1;
      else if (r.kind === KIND.layers && shownFrame >= 0) {
        const l = layersOf(r);
        if (l.frame === shownFrame && l.macType === 3 && l.payload[0] === 0x04) sleep.poll(r.t);
      }
    }
    // The firmware log of every chip is kept, the one shown printed.
    for (const r of batch.records) {
      if (r.kind !== KIND.firmware) continue;
      const lines = fwEntries(r);
      const kept = fwLines.get(r.node) ?? [];
      kept.push(...lines);
      if (kept.length > MAX_FW_ENTRIES) kept.splice(0, kept.length - MAX_FW_ENTRIES);
      fwLines.set(r.node, kept);
      if (r.node !== shown) continue;
      fw.add(lines);
      fwBadge.textContent = fw.size.toLocaleString("en-US");
      if (!fwNote.hidden && fwNote.dataset.ring === "unknown") fwNote.hidden = true;
    }
  }
  reorder.push(m.notes.map((n: LogLine) => event(noteSeq--, n.t, n.kind, n.text)));
  const now = m.obs[O.now] ?? 0;
  log.add(reorder.take(now, m.paused || m.hidden));
}

function chipOf(p: Prepared): ChipImage {
  return {
    image: p.image.buffer,
    elf: p.elf?.buffer ?? null,
    shift: p.placement.shift,
    idle: p.placement.idle,
    counterAt: counterSector(p.placement),
    macAt: macSector(p.placement),
    fwlog: p.ring ?? null,
  };
}

function transferOf(c: ChipImage): Transferable[] {
  return c.elf ? [c.image, c.elf] : [c.image];
}

function glyphOf(name: string, p: Prepared | null, kind: number): string {
  if (kind === NODE_KIND.coord) return "C";
  if (kind === NODE_KIND.router) return "R";
  if (kind === NODE_KIND.endDevice) return "E";
  if (kind === NODE_KIND.sleepy) return "Z";
  const m = /^bulb ([A-Z])$/.exec(name);
  if (m) return m[1]!;
  if (p && p.info.buttons?.length) return "S";
  return p?.info.devboard ? "T" : "B";
}

// The chips of a layout and their images: the chosen image for "main", ours
// for the others by their role; a role without an image here is left out.
async function prepareLayout(roles: readonly { role: Role; name: string }[]): Promise<(Prepared | null)[]> {
  return Promise.all(
    roles.map(async ({ role }) => {
      if (role === "main") {
        const item = own ? null : catalog?.images.find((i) => i.id === imageSel.value);
        if (!own && !item) throw new Error("no image: build one (cargo xtask build --board LILYGO_T_ZigBee-1.00, then cargo xtask web --site) or open your own file");
        return own ? prepareOwn(own) : prepareCatalog(item!);
      }
      if (role === "router" || role === "endDevice" || role === "sleepy") return null;
      const item = imageFor(role, catalog?.images ?? []);
      return item ? prepareCatalog(item) : null;
    }),
  );
}

async function start(): Promise<void> {
  const gen = ++generation;
  stop();
  speed.reset();
  showError(null);
  log.clear();
  fw.clear();
  fwBadge.textContent = "";
  fwLines.clear();
  zcl.reset();
  blePanel.reset();
  reorder.clear();
  builder = new EntryBuilder();
  netPanel.reset();
  status.state("loading", "Loading the image…");
  const layout = layoutOf(own || !catalog ? null : state.net);
  netPanel.setLayout(layout.id, walls);
  let prepared: (Prepared | null)[];
  try {
    prepared = await prepareLayout(layout.nodes);
  } catch (e) {
    status.state("stopped", "Not started");
    showError(e instanceof Error ? e.message : String(e));
    return;
  }
  if (gen !== generation) return;
  const p = prepared[0];
  if (!p) {
    if (layout.id === "one") status.state("idle", "Waiting for the flash layout");
    else {
      status.state("stopped", "Not started");
      showError(`no image for ${layout.nodes[0]!.name} on this site`);
    }
    return;
  }
  whereEl.textContent = layout.id === "one" ? `${p.title}: ${describe(p.placement)}.` : `${layout.title}: ${layout.nodes.map((n, i) => `${n.name}, ${prepared[i]?.title ?? "not on this site"}`).join("; ")}.`;
  about.image(own ? null : imageSel.value);
  pageNodes = new Map();
  pageNodes.set(0, { name: layout.nodes[0]!.name, prepared: p, kind: NODE_KIND.device, glyph: glyphOf(layout.nodes[0]!.name, p, NODE_KIND.device) });
  pageNodes.set(NODE_COORD, { name: "coordinator", prepared: null, kind: NODE_KIND.coord, glyph: "C" });
  waitingAdd.clear();
  const rest: NodeSpec[] = [];
  const transfer: Transferable[] = [];
  layout.nodes.slice(1).forEach((spec, k) => {
    const q = prepared[k + 1];
    const kind = q ? NODE_KIND.device : spec.role === "router" || spec.role === "endDevice" || spec.role === "sleepy" ? NODE_KIND[spec.role] : -1;
    if (kind < 0) return;
    waitingAdd.set(spec.name, { name: spec.name, prepared: q ?? null, kind, glyph: glyphOf(spec.name, q ?? null, kind) });
    if (q) {
      const chip = chipOf(q);
      transfer.push(...transferOf(chip));
      rest.push({ kind: "chip", name: spec.name, x: spec.x, y: spec.y, chip });
    } else rest.push({ kind: spec.role as "router" | "endDevice" | "sleepy", name: spec.name, x: spec.x, y: spec.y });
  });
  if (layout.id !== "one") {
    builder.names.labels.set(0, layout.nodes[0]!.name);
    builder.names.labels.set(NODE_COORD, "coord");
  }
  const w = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
  worker = w;
  w.onmessage = (e: MessageEvent<FromWorker>) => {
    if (w !== worker) return;
    const m = e.data;
    if (m.type === "state") {
      latest = m;
      current.update(m.act);
      logState(m);
      for (const r of m.replies) if (!isZdo(r) && isGeneral(r) && r.cmd === 0x0a) sleep.report(r.t);
      sleep.update(m.obs, m.act);
      zcl.update(m.obs, m.replies);
      blePanel.update(m.ble, m.adverts, m.gatt, m.obs[O.now] ?? 0);
    } else if (m.type === "added") {
      const n = waitingAdd.get(m.name);
      waitingAdd.delete(m.name);
      if (n) pageNodes.set(m.node, n);
      if (layout.id !== "one" || pageNodes.size > 2) builder.names.labels.set(m.node, m.name);
    } else if (m.type === "pcap") {
      download(m.bytes as Uint8Array<ArrayBuffer>, pcapName(new Date(), latestNow));
      pcapNote.textContent = `${m.frames.toLocaleString("en-US")} frames saved: the last ${PCAP_FRAMES.toLocaleString("en-US")} on air at most, each with its FCS.`;
    } else if (m.text.startsWith("not added: ")) {
      showError(m.text);
    } else {
      log.add(reorder.take(Infinity, true));
      showError(m.text);
      status.state("stopped", "Stopped");
      controls.disabled = true;
      powerBox.disabled = true;
      pauseBtn.disabled = true;
    }
  };
  w.onerror = (e) => showError(`the emulator's worker failed: ${e.message}`);
  const wasmUrl = new URL(`emulator/${catalog?.module ?? "webemu.wasm"}`, location.href).href;
  const first = chipOf(p);
  const f = layout.nodes[0]!;
  send(
    {
      type: "load",
      wasmUrl,
      cpi: state.cpi,
      coordinator: coordBox.checked,
      ...first,
      world: { first: { name: f.name, x: f.x, y: f.y }, coord: layout.coord, walls, seed: 1, nodes: rest },
    },
    [...transferOf(first), ...transfer],
  );
  send({ type: "speed", value: state.speed });
  send({ type: "hidden", hidden: document.hidden });
  showNode(0);
  paused = false;
  pauseBtn.textContent = "Pause";
  pauseBtn.disabled = false;
  controls.disabled = false;
  pcapBtn.disabled = false;
  powerBox.disabled = false;
  startBtn.textContent = "Restart";
  status.state("loading", "Starting…");
}

// The panels below the network follow the chip chosen on the map; the
// coordinator and a scripted node are only marked there.
function showNode(id: number): void {
  const n = pageNodes.get(id);
  netPanel.select(id);
  if (!n?.prepared) return;
  const p = n.prepared;
  const again = id === shown && view !== null;
  shown = id;
  send({ type: "select", node: id });
  if (again) return;
  firmwareNote(p);
  const several = pageNodes.size > 2;
  viewTitle.textContent = p.info.devboard ? "Board" : "Light";
  viewNote.textContent = [several ? n.name : "", p.info.devboard ? "" : (p.info.board ?? "")].filter(Boolean).join(" · ");
  view?.destroy();
  view = makeView(viewHost, p.info);
  view.onPin?.((pin) => pins.highlight(pin));
  view.onAction?.((a) => (a.type === "hold" ? hold(a.pin, a.level) : a.type === "power" ? power.power(a.on) : send(a)));
  power.reset(p.info.devboard !== null);
  current.reset(ledsOf(p.info.devboard === LILYGO.id ? LILYGO : null));
  sleep.reset();
  zcl.reset();
  const bulb = p.info.devboard ? null : boardOf(p.info.board);
  pins.reset(p.info.devboard === LILYGO.id ? LILYGO : null, bulb ? pinRoles(bulb) : undefined);
  fw.clear();
  const kept = fwLines.get(id) ?? [];
  if (kept.length) fw.add(kept);
  fwBadge.textContent = kept.length ? fw.size.toLocaleString("en-US") : "";
  latest = null;
}

let added = 0;

async function addNode(what: string): Promise<void> {
  if (!worker) return;
  const present = netPanel.nodes.filter((n) => n.present);
  const near = present.find((n) => n.id === shown) ?? present[0] ?? { x: 0, y: 0 };
  const at = freeSpot(present, near);
  added++;
  const scripted = what === "router" || what === "endDevice" || what === "sleepy";
  if (scripted) {
    const kind = NODE_KIND[what];
    const name = `${{ router: "router", endDevice: "end device", sleepy: "sleepy device" }[what]} ${added}`;
    waitingAdd.set(name, { name, prepared: null, kind, glyph: glyphOf(name, null, kind) });
    send({ type: "add", node: { kind: what, name, x: at.x, y: at.y } });
    return;
  }
  const item = catalog?.images.find((i) => `img:${i.id}` === what);
  if (!item) return;
  const w = worker;
  const p = await prepareCatalog(item);
  if (w !== worker) return;
  const letters = [...pageNodes.values(), ...waitingAdd.values()].map((n) => /^bulb ([A-Z])$/.exec(n.name)?.[1]).filter(Boolean);
  const next = String.fromCharCode(Math.max(64, ...letters.map((l) => l!.charCodeAt(0))) + 1);
  const name = p.info.buttons?.length ? `sensor ${added}` : p.info.devboard ? `board ${added}` : `bulb ${next}`;
  waitingAdd.set(name, { name, prepared: p, kind: NODE_KIND.device, glyph: glyphOf(name, p, NODE_KIND.device) });
  const chip = chipOf(p);
  send({ type: "add", node: { kind: "chip", name, x: at.x, y: at.y, chip } }, transferOf(chip));
}

function removeNode(id: number): void {
  const n = pageNodes.get(id);
  if (!n || n.kind === NODE_KIND.coord) return;
  send({ type: "remove", node: id });
  if (id !== shown) return;
  const next = [...pageNodes.entries()].find(([k, m]) => k !== id && m.prepared && netPanel.nodes.find((x) => x.id === k)?.present);
  if (next) showNode(next[0]);
}

function addChoices(): void {
  const images = (catalog?.images ?? []).filter((i) => !i.variant.includes("trace"));
  netPanel.setChoices([
    ...images.map((i) => ({ value: `img:${i.id}`, label: titleOf(i) })),
    { value: "router", label: "Scripted router" },
    { value: "endDevice", label: "Scripted end device" },
    { value: "sleepy", label: "Scripted sleepy end device" },
  ]);
}

netPanel.onSelect = (id) => showNode(id);
netPanel.onLayout = (id) => {
  setState({ net: id === "one" ? null : id });
  void start();
};
netPanel.onWalls = (db) => {
  walls = db;
  send({ type: "walls", db });
};
netPanel.onAdd = (what) => void addNode(what).catch((e: unknown) => showError(e instanceof Error ? e.message : String(e)));
netPanel.onRemove = (id) => removeNode(id);
netPanel.map.onMove = (id, x, y) => send({ type: "place", node: id, x, y });

function firmwareNote(p: Prepared): void {
  fwTrace.hidden = true;
  fwNote.dataset.ring = p.ring === undefined ? "unknown" : p.ring === null ? "none" : "ring";
  if (p.ring) {
    fwNote.hidden = true;
    return;
  }
  fwNote.hidden = false;
  if (p.ring === undefined) {
    fwNoteText.textContent = "If this build is a trace build, what its firmware does appears here as it runs; an image without the ring ZB_TRACE has no firmware log.";
  } else if (p.trace) {
    fwNoteText.textContent = `This image has no firmware log: it is built without the trace ring, as every bulb is. Its trace build (${titleOf(p.trace)}) writes one.`;
    fwTrace.hidden = false;
    fwTrace.onclick = () => {
      imageSel.value = p.trace!.id;
      imageSel.dispatchEvent(new Event("change"));
      showTab("fw");
    };
  } else {
    fwNoteText.textContent = "This image has no firmware log: it is built without the trace ring, as every bulb is, and no trace build of it is published here. Build one with cargo xtask build --profile bulb-trace (and --board for another board), then open its .bin with its .elf or .emu.json.";
  }
}

function chooseOwn(files: FileList | File[]): void {
  const list = [...files];
  const bin = list.find((f) => /\.bin$/i.test(f.name));
  if (!bin) {
    showError("no .bin among the files: the image itself is needed, its .elf or .emu.json only beside it");
    return;
  }
  own = {
    bin,
    elf: list.find((f) => /\.elf$/i.test(f.name)) ?? null,
    manifest: list.find((f) => /\.json$/i.test(f.name)) ?? null,
  };
  layoutAsk.hidden = true;
  let opt = imageSel.querySelector<HTMLOptionElement>("option[data-own]");
  if (!opt) {
    opt = new Option("", "__own__");
    opt.dataset.own = "1";
    imageSel.add(opt, 0);
  }
  opt.textContent = `Your file: ${bin.name}${own.elf ? " + .elf" : ""}${own.manifest ? " + manifest" : ""}`;
  imageSel.value = "__own__";
  imageSel.disabled = false;
  setState({ image: null, net: null });
  void start();
}

imageSel.addEventListener("change", () => {
  if (imageSel.value === "__own__") return;
  own = null;
  imageSel.querySelector("option[data-own]")?.remove();
  layoutAsk.hidden = true;
  setState({ image: imageSel.value === catalog?.default ? null : imageSel.value, net: null });
  void start();
});
ownInput.addEventListener("change", () => {
  if (ownInput.files?.length) chooseOwn(ownInput.files);
  ownInput.value = "";
});
document.addEventListener("dragover", (e) => {
  if (e.dataTransfer?.types.includes("Files")) {
    e.preventDefault();
    document.body.classList.add("dragging");
  }
});
document.addEventListener("dragleave", (e) => {
  if (!e.relatedTarget) document.body.classList.remove("dragging");
});
document.addEventListener("drop", (e) => {
  document.body.classList.remove("dragging");
  if (!e.dataTransfer?.files.length) return;
  e.preventDefault();
  chooseOwn(e.dataTransfer.files);
});
startBtn.addEventListener("click", () => void start());
pauseBtn.addEventListener("click", () => {
  paused = !paused;
  pauseBtn.textContent = paused ? "Resume" : "Pause";
  send({ type: "pause", paused });
});
speedSel.addEventListener("change", () => {
  setState({ speed: Number(speedSel.value) });
  send({ type: "speed", value: state.speed });
});
cpiSel.addEventListener("change", () => {
  setState({ cpi: Number(cpiSel.value) });
  if (worker) void start();
});
coordBox.addEventListener("change", () => send({ type: "coordinator", present: coordBox.checked }));
pcapBtn.addEventListener("click", () => send({ type: "pcap" }));
keyCopy.addEventListener("click", () => {
  void copyText(NWK_KEY).then((ok) => {
    keyCopy.textContent = ok ? "Copied" : "Not copied";
    setTimeout(() => (keyCopy.textContent = "Copy"), 1500);
  });
});
document.addEventListener("visibilitychange", () => send({ type: "hidden", hidden: document.hidden }));

function render(): void {
  const f = latest;
  if (f) {
    latest = null;
    latestNow = f.obs[O.now] ?? latestNow;
    status.update(f, state.cpi);
    // A BLE connection keeps the cpi it was made at (3): no other is offered or chosen while it holds.
    const holding = blePanel.holding;
    speed.update(f, state.cpi, state.speed, holding);
    cpiSel.disabled = holding;
    cpiSel.title = holding ? "A BLE connection holds: its events need cpi 3, so the cpi stays until it is closed" : "";
    view?.update(f);
    pins.update(f);
    power.update(f.obs);
    {
      netPanel.update(f.nodes, f.links, f.obs[O.nodes] ?? 2, latestNow);
      netPanel.speed(netPanel.nodes.filter((n) => n.present && n.kind === NODE_KIND.device).length, f.capacity, state.cpi);
    }
  }
  requestAnimationFrame(render);
}

async function init(): Promise<void> {
  const bench = benchRuns(location.search);
  if (bench) return runBenchPage(bench, (raw) => about.index(raw));
  try {
    const r = await fetch(new URL("emulator/index.json", location.href));
    if (!r.ok) throw new Error(`HTTP ${r.status}`);
    const raw: unknown = await r.json();
    about.index(raw);
    catalog = parseCatalog(raw);
  } catch (e) {
    about.index(null);
    catalog = null;
    whereEl.textContent = `No images are published with this copy of the site (emulator/index.json: ${e instanceof Error ? e.message : String(e)}). Open your own build.`;
  }
  imageSel.replaceChildren();
  for (const i of catalog?.images ?? []) imageSel.add(new Option(titleOf(i), i.id));
  imageSel.disabled = !catalog?.images.length;
  addChoices();
  if (!catalog?.images.length) {
    imageSel.add(new Option("No images on this site", ""));
    status.state("idle", "Open an image");
    return;
  }
  const want = state.image && catalog.images.some((i) => i.id === state.image) ? state.image : catalog.default;
  imageSel.value = want ?? "";
  await start();
}

requestAnimationFrame(render);
void init();
