// The worker of the ?bench mode: the module compiled once and warmed up (its
// code optimised past the browser's first, quick compiler), then every run
// on a fresh instance of it, one after the other, telling the page each phase
// as it starts.
import { instantiate } from "../webemu.ts";
import { runBench, warmUp, type BenchRun, type Phase, type RunResult, type Setup } from "./bench.ts";

export type ToBench = { type: "bench"; wasmUrl: string; setup: Setup; runs: BenchRun[] };
export type FromBench =
  | { type: "phase"; run: number; phase: Phase }
  | { type: "run"; run: number; result: RunResult }
  | { type: "done"; runs: RunResult[] }
  | { type: "error"; text: string };

interface Scope {
  postMessage(m: FromBench): void;
  onmessage: ((e: MessageEvent<ToBench>) => void) | null;
}

const scope = self as unknown as Scope;

async function bench(m: ToBench): Promise<void> {
  const module = await WebAssembly.compile(await (await fetch(m.wasmUrl)).arrayBuffer());
  warmUp(await instantiate(module), m.setup);
  const runs: RunResult[] = [];
  for (const [i, r] of m.runs.entries()) {
    const x = await instantiate(module);
    const result = runBench(x, m.setup, r, performance, (phase) => scope.postMessage({ type: "phase", run: i, phase }));
    runs.push(result);
    scope.postMessage({ type: "run", run: i, result });
  }
  scope.postMessage({ type: "done", runs });
}

scope.onmessage = (e) => {
  bench(e.data).catch((err: unknown) => scope.postMessage({ type: "error", text: err instanceof Error ? err.message : String(err) }));
};
