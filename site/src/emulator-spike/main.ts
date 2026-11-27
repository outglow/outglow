import wasmUrl from "../../../emulator/rs/web/pkg/webemu.wasm?url";
import { O, type FromWorker, type ToWorker } from "./protocol.ts";
import { describe, place } from "../emulator/image.ts";

const MAX_LINES = 3000;
const FRAME_LINE = /^\[\s*[\d.]+ ms\] ch\d+ /;

const $ = <T extends HTMLElement>(id: string): T => {
  const el = document.getElementById(id);
  if (!el) throw new Error(`#${id} missing`);
  return el as T;
};

const imageInput = $<HTMLInputElement>("image");
const elfInput = $<HTMLInputElement>("elf");
const coordBox = $<HTMLInputElement>("coord");
const cpiSel = $<HTMLSelectElement>("cpi");
const speedSel = $<HTMLSelectElement>("speed");
const startBtn = $<HTMLButtonElement>("start");
const pauseBtn = $<HTMLButtonElement>("pause");
const permitBtn = $<HTMLButtonElement>("permit");
const level = $<HTMLInputElement>("level");
const framesBox = $<HTMLInputElement>("frames");
const logEl = $<HTMLPreElement>("log");
const stats = $<HTMLDListElement>("stats");
const pinsEl = $<HTMLDivElement>("pins");
const barsEl = $<HTMLDivElement>("bars");
const glowGreen = $("glow-green");
const glowRed = $("glow-red");
const cmdButtons = [...document.querySelectorAll<HTMLButtonElement>("button.cmd")];

let worker: Worker | null = null;
let latest: Extract<FromWorker, { type: "state" }> | null = null;
let lines: string[] = [];
let logDirty = false;
let paused = false;

const pinCells: HTMLDivElement[] = [];
for (let port = 0; port < 4; port++) {
  const head = document.createElement("span");
  head.textContent = `P${"ABCD"[port]}`;
  pinsEl.append(head);
  for (let pin = 0; pin < 8; pin++) {
    const cell = document.createElement("div");
    cell.className = "pin";
    cell.title = `P${"ABCD"[port]}${pin}`;
    pinsEl.append(cell);
    pinCells.push(cell);
  }
}

const barFills: HTMLSpanElement[] = [];
const barValues: HTMLSpanElement[] = [];
for (let ch = 0; ch < 6; ch++) {
  const name = document.createElement("span");
  name.textContent = `PWM${ch}`;
  const bar = document.createElement("div");
  bar.className = "bar";
  const fill = document.createElement("span");
  fill.style.width = "0%";
  bar.append(fill);
  const value = document.createElement("span");
  value.textContent = "off";
  barsEl.append(name, bar, value);
  barFills.push(fill);
  barValues.push(value);
}

function send(m: ToWorker, transfer: Transferable[] = []): void {
  worker?.postMessage(m, transfer);
}

function setControls(on: boolean): void {
  pauseBtn.disabled = !on;
  permitBtn.disabled = !on;
  level.disabled = !on;
  for (const b of cmdButtons) b.disabled = !on;
}

function addLog(text: string): void {
  if (!text) return;
  const parts = text.split("\n");
  if (parts[parts.length - 1] === "") parts.pop();
  lines.push(...parts);
  if (lines.length > MAX_LINES) lines = lines.slice(lines.length - MAX_LINES);
  logDirty = true;
}

startBtn.addEventListener("click", async () => {
  const img = imageInput.files?.[0];
  const elfFile = elfInput.files?.[0];
  worker?.terminate();
  lines = [];
  latest = null;
  worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
  worker.onmessage = (e: MessageEvent<FromWorker>) => {
    const m = e.data;
    if (m.type === "state") {
      latest = m;
      addLog(m.log);
    } else {
      addLog(`error: ${m.text}`);
    }
  };
  const preset = async (name: string): Promise<ArrayBuffer | null> => {
    const r = await fetch(new URL(`images/${name}`, location.href));
    return r.ok ? r.arrayBuffer() : null;
  };
  const image = img ? await img.arrayBuffer() : await preset("lilygo_t_zigbee.bin");
  if (!image) {
    addLog("choose an image first");
    return;
  }
  const elf = elfFile ? await elfFile.arrayBuffer() : img ? null : await preset("lilygo_t_zigbee.elf");
  const where = await place(new Uint8Array(image), { elf: elf !== null });
  if (!where) {
    addLog("the image names no known board: load its .elf as well");
    return;
  }
  addLog(describe(where));
  const transfer = elf ? [image, elf] : [image];
  send({ type: "load", wasmUrl: new URL(wasmUrl, location.href).href, image, elf, shift: where.shift, idle: where.idle, cpi: Number(cpiSel.value), coordinator: coordBox.checked }, transfer);
  send({ type: "speed", value: Number(speedSel.value) });
  paused = false;
  pauseBtn.textContent = "Pause";
  setControls(true);
});

pauseBtn.addEventListener("click", () => {
  paused = !paused;
  pauseBtn.textContent = paused ? "Resume" : "Pause";
  send({ type: "pause", paused });
});

speedSel.addEventListener("change", () => send({ type: "speed", value: Number(speedSel.value) }));
coordBox.addEventListener("change", () => send({ type: "coordinator", present: coordBox.checked }));
permitBtn.addEventListener("click", () => send({ type: "permit", seconds: 60 }));
framesBox.addEventListener("change", () => (logDirty = true));
for (const b of cmdButtons) {
  b.addEventListener("click", () => send({ type: "zcl", cluster: Number(b.dataset.cluster), cmd: Number(b.dataset.cmd), payload: [] }));
}
level.addEventListener("change", () => send({ type: "zcl", cluster: 8, cmd: 4, payload: [Number(level.value), 5, 0] }));

function fmtMs(ms: number): string {
  const s = ms / 1000;
  return s < 120 ? `${s.toFixed(2)} s` : `${Math.floor(s / 60)} min ${(s % 60).toFixed(0)} s`;
}

function render(): void {
  const s = latest;
  if (s) {
    const o = s.obs;
    const pin = (i: number): number => o[O.pins + i] ?? 0;
    glowGreen.setAttribute("opacity", (pin(0) * 0.9).toFixed(3));
    glowRed.setAttribute("opacity", (pin(3 * 8 + 4) * 0.9).toFixed(3));
    for (let i = 0; i < 32; i++) {
      const v = pin(i);
      const cell = pinCells[i];
      if (cell) cell.style.background = `rgba(217, 164, 0, ${v.toFixed(3)})`;
    }
    const en = o[O.pwmEn] ?? 0;
    for (let ch = 0; ch < 6; ch++) {
      const d = o[O.duty + ch] ?? 0;
      const on = (en >> ch) & 1;
      const fill = barFills[ch];
      const value = barValues[ch];
      if (fill) fill.style.width = `${(d * 100).toFixed(1)}%`;
      if (value) value.textContent = on ? `${(d * 100).toFixed(1)}%` : "off";
    }
    const joined = o[O.joined] === 1;
    const short = o[O.short] ?? -1;
    const rows: [string, string][] = [
      ["emulated time", fmtMs(o[O.now] ?? 0)],
      ["speed", `x${s.rate.toFixed(2)} of real time${s.paused ? " (paused)" : ""}`],
      ["capacity", `x${s.capacity.toFixed(2)} (emulated ms per busy ms of the worker)`],
      ["network", joined ? `joined, short 0x${short.toString(16).padStart(4, "0")}` : "not joined"],
      ["frames on air", `${o[O.frames]} (bulb ${o[O.dutFrames]})`],
      ["receiver on", fmtMs(o[O.rxOnMs] ?? 0)],
      ["transmitting", `${(o[O.txMs] ?? 0).toFixed(1)} ms`],
      ["awake / sleep / stall", `${fmtMs(o[O.awakeMs] ?? 0)} / ${fmtMs(o[O.sleepMs] ?? 0)} / ${fmtMs(o[O.stallMs] ?? 0)}`],
      ["resets", String(o[O.resets])],
    ];
    stats.replaceChildren(
      ...rows.flatMap(([k, v]) => {
        const dt = document.createElement("dt");
        dt.textContent = k;
        const dd = document.createElement("dd");
        dd.textContent = v;
        return [dt, dd];
      }),
    );
    latest = null;
  }
  if (logDirty) {
    const atEnd = logEl.scrollTop + logEl.clientHeight >= logEl.scrollHeight - 4;
    const shown = framesBox.checked ? lines : lines.filter((l) => !FRAME_LINE.test(l));
    logEl.textContent = shown.join("\n");
    if (atEnd) logEl.scrollTop = logEl.scrollHeight;
    logDirty = false;
  }
  requestAnimationFrame(render);
}

requestAnimationFrame(render);
