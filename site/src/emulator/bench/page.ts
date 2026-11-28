// The page in its ?bench mode: in place of the emulation, the benchmark on the
// site's default image (the LILYGO T-Zigbee board with its manifest), a table
// filled run by run and the JSON to copy into the speed matrix. When it is
// done, document.body.dataset.bench is "done" and window.outglowBench holds
// the report (for the headless test); on a failure it is "failed".
import { parseCatalog } from "../catalog.ts";
import { parseManifest, place } from "../image.ts";
import { ALL_PHASES, BENCH_MS, type BenchRun, type RunResult } from "./bench.ts";
import { report } from "./options.ts";
import type { FromBench, ToBench } from "./worker.ts";

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

async function fetchBytes(path: string): Promise<Uint8Array<ArrayBuffer>> {
  const r = await fetch(new URL(`emulator/${path}`, location.href));
  if (!r.ok) throw new Error(`emulator/${path}: HTTP ${r.status}`);
  return new Uint8Array(await r.arrayBuffer());
}

const label = (r: BenchRun): string => `cpi ${r.cpi}, idle loop ${r.idleSkip ? "skipped" : "emulated"}${r.ble ? ", BLE" : ""}`;
const fmt = (v: number | null | undefined): string => (v == null ? "–" : `×${v.toFixed(2)}`);

// onIndex: the raw emulator/index.json, for the footer's source.
export async function runBenchPage(runs: BenchRun[], onIndex: (raw: unknown) => void): Promise<void> {
  const section = $("bench");
  const state = $("bench-state");
  const body = $<HTMLTableSectionElement>("bench-rows");
  const out = $<HTMLTextAreaElement>("bench-json");
  const copy = $<HTMLButtonElement>("bench-copy");
  document.body.classList.add("emu-bench-mode");
  section.hidden = false;
  document.body.dataset.bench = "running";
  const rows = runs.map((r) => {
    const tr = body.insertRow();
    tr.insertCell().textContent = label(r);
    for (let i = 0; i < ALL_PHASES.length + 2; i++) tr.insertCell().textContent = i < ALL_PHASES.length && !r.ble && i >= 4 ? "–" : "…";
    return tr;
  });
  const fill = (i: number, res: RunResult): void => {
    const cells = rows[i]?.cells;
    if (!cells) return;
    for (const p of res.phases) {
      const c = cells[ALL_PHASES.indexOf(p.phase) + 1];
      if (c) c.textContent = fmt(p.speed);
    }
    const all = cells[ALL_PHASES.length + 1];
    if (all) all.textContent = fmt(res.speed);
    const joined = cells[ALL_PHASES.length + 2];
    if (joined) joined.textContent = res.joinedAtMs == null ? "not joined" : `${(res.joinedAtMs / 1000).toFixed(1)} s`;
  };
  try {
    state.textContent = "Loading the image…";
    const r = await fetch(new URL("emulator/index.json", location.href));
    if (!r.ok) throw new Error(`emulator/index.json: HTTP ${r.status}`);
    const raw: unknown = await r.json();
    onIndex(raw);
    const catalog = parseCatalog(raw);
    const item = catalog.images.find((i) => i.id === catalog.default);
    if (!item) throw new Error("no image on this site to measure with");
    const [image, m] = await Promise.all([fetchBytes(item.bin), fetchBytes(item.manifest)]);
    const manifest = parseManifest(JSON.parse(new TextDecoder().decode(m)));
    const placement = (await place(image, { manifest }))!;
    const w = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
    const results = await new Promise<RunResult[]>((ok, no) => {
      w.onmessage = (e: MessageEvent<FromBench>) => {
        const msg = e.data;
        if (msg.type === "phase") state.textContent = `Run ${msg.run + 1} of ${runs.length} (${label(runs[msg.run]!)}): ${msg.phase}…`;
        else if (msg.type === "run") fill(msg.run, msg.result);
        else if (msg.type === "done") ok(msg.runs);
        else no(new Error(msg.text));
      };
      w.onerror = (e) => no(new Error(`the benchmark's worker failed: ${e.message}`));
      const wasmUrl = new URL(`emulator/${catalog.module}`, location.href).href;
      state.textContent = "Warming the module up…";
      const m2: ToBench = { type: "bench", wasmUrl, setup: { image, shift: placement.shift, idle: placement.idle }, runs };
      w.postMessage(m2);
    });
    w.terminate();
    const nav = navigator as Navigator & { deviceMemory?: number };
    const rep = report({
      runs: results,
      userAgent: navigator.userAgent,
      hardwareConcurrency: navigator.hardwareConcurrency ?? null,
      deviceMemory: nav.deviceMemory ?? null,
      image: { id: item.id, board: manifest.board, sha256: manifest.sha256, source_commit: manifest.source_commit },
      date: new Date(),
    });
    out.value = JSON.stringify(rep, null, 2);
    out.hidden = false;
    copy.hidden = false;
    copy.addEventListener("click", () => {
      out.select();
      void navigator.clipboard?.writeText(out.value).then(
        () => (copy.textContent = "Copied"),
        () => (copy.textContent = "Select and copy by hand"),
      );
    });
    state.textContent = `Done: ${results.length} runs of ${BENCH_MS / 1000} s of emulated time.`;
    (window as unknown as { outglowBench: object }).outglowBench = rep;
    document.body.dataset.bench = "done";
  } catch (e) {
    state.textContent = `The benchmark failed: ${e instanceof Error ? e.message : String(e)}`;
    document.body.dataset.bench = "failed";
  }
}
