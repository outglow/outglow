// The emulator page: picks an image (ours from emulator/index.json, or the
// user's own files), places it in flash, runs it in a worker and draws what
// the worker reports, once per animation frame.
import { CPIS, SPEEDS, isSensor, parseCatalog, readState, titleOf, writeState, type Catalog, type CatalogImage, type PageState } from "./catalog.ts";
import type { FlashLayout } from "./boards.gen.ts";
import { boardOf, counterSector, describe, LAYOUT_NAMES, parseManifest, place, type Manifest, type Placement } from "./image.ts";
import { copyText } from "./log/clipboard.ts";
import { EntryBuilder, event, type Entry } from "./log/entries.ts";
import { Reorder } from "./log/order.ts";
import { LogPanel } from "./log/panel.ts";
import { FwPanel } from "./log/fwpanel.ts";
import { fwEntries, fwTextName } from "./log/firmware.ts";
import { download, pcapName } from "./log/pcap.ts";
import { frameOf, layersOf, parseBatch } from "./records.ts";
import { PinsPanel } from "./pins/panel.ts";
import { KIND, NWK_KEY, O, PCAP_FRAMES, WHO, type FromWorker, type LogLine, type ToWorker } from "./protocol.ts";
import { Status, type Frame } from "./status.ts";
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
let latest: Frame | null = null;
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
    let dutFrame = -1;
    for (const r of batch.records) {
      if (r.kind === KIND.wake) sleep.wake(wakeOf(r));
      else if (r.kind === KIND.frame) dutFrame = frameOf(r).who === WHO.dut ? r.seq : -1;
      else if (r.kind === KIND.layers && dutFrame >= 0) {
        const l = layersOf(r);
        if (l.frame === dutFrame && l.macType === 3 && l.payload[0] === 0x04) sleep.poll(r.t);
      }
    }
    const lines = batch.records.filter((r) => r.kind === KIND.firmware).flatMap(fwEntries);
    if (lines.length) {
      fw.add(lines);
      fwBadge.textContent = fw.size.toLocaleString("en-US");
      if (!fwNote.hidden && fwNote.dataset.ring === "unknown") fwNote.hidden = true;
    }
  }
  reorder.push(m.notes.map((n: LogLine) => event(noteSeq--, n.t, n.kind, n.text)));
  const now = m.obs[O.now] ?? 0;
  log.add(reorder.take(now, m.paused || m.hidden));
}

async function start(): Promise<void> {
  const gen = ++generation;
  stop();
  speed.reset();
  showError(null);
  log.clear();
  fw.clear();
  fwBadge.textContent = "";
  zcl.reset();
  reorder.clear();
  builder = new EntryBuilder();
  status.state("loading", "Loading the image…");
  let p: Prepared | null;
  try {
    const item = own ? null : catalog?.images.find((i) => i.id === imageSel.value);
    if (!own && !item) throw new Error("no image: build one (cargo xtask build --board LILYGO_T_ZigBee-1.00, then cargo xtask web --site) or open your own file");
    p = own ? await prepareOwn(own) : await prepareCatalog(item!);
  } catch (e) {
    status.state("stopped", "Not started");
    showError(e instanceof Error ? e.message : String(e));
    return;
  }
  if (gen !== generation) return;
  if (!p) {
    status.state("idle", "Waiting for the flash layout");
    return;
  }
  whereEl.textContent = `${p.title}: ${describe(p.placement)}.`;
  firmwareNote(p);
  about.image(own ? null : imageSel.value);
  viewTitle.textContent = p.info.devboard ? "Board" : "Light";
  viewNote.textContent = p.info.devboard ? "" : p.info.board ?? "";
  view = makeView(viewHost, p.info);
  view.onPin?.((pin) => pins.highlight(pin));
  view.onAction?.((a) => (a.type === "hold" ? hold(a.pin, a.level) : a.type === "power" ? power.power(a.on) : send(a)));
  power.reset(p.info.devboard !== null);
  current.reset(ledsOf(p.info.devboard === LILYGO.id ? LILYGO : null));
  sleep.reset();
  const bulb = p.info.devboard ? null : boardOf(p.info.board);
  pins.reset(p.info.devboard === LILYGO.id ? LILYGO : null, bulb ? pinRoles(bulb) : undefined);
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
    } else if (m.type === "pcap") {
      download(m.bytes as Uint8Array<ArrayBuffer>, pcapName(new Date(), latestNow));
      pcapNote.textContent = `${m.frames.toLocaleString("en-US")} frames saved: the last ${PCAP_FRAMES.toLocaleString("en-US")} on air at most, each with its FCS.`;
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
  const transfer: Transferable[] = [p.image.buffer];
  if (p.elf) transfer.push(p.elf.buffer);
  send(
    {
      type: "load",
      wasmUrl,
      image: p.image.buffer,
      elf: p.elf?.buffer ?? null,
      shift: p.placement.shift,
      idle: p.placement.idle,
      cpi: state.cpi,
      coordinator: coordBox.checked,
      counterAt: counterSector(p.placement),
      fwlog: p.ring ?? null,
    },
    transfer,
  );
  send({ type: "speed", value: state.speed });
  send({ type: "hidden", hidden: document.hidden });
  paused = false;
  pauseBtn.textContent = "Pause";
  pauseBtn.disabled = false;
  controls.disabled = false;
  pcapBtn.disabled = false;
  powerBox.disabled = false;
  startBtn.textContent = "Restart";
  status.state("loading", "Starting…");
}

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
  setState({ image: null });
  void start();
}

imageSel.addEventListener("change", () => {
  if (imageSel.value === "__own__") return;
  own = null;
  imageSel.querySelector("option[data-own]")?.remove();
  layoutAsk.hidden = true;
  setState({ image: imageSel.value === catalog?.default ? null : imageSel.value });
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
    speed.update(f, state.cpi, state.speed);
    view?.update(f);
    pins.update(f);
    power.update(f.obs);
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
