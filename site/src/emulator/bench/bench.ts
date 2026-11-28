// The speed benchmark: one fixed scenario run as fast as it goes by the same
// Runner as the page (slices of 12 ms, the state taken 60 times a second), in
// four phases as in the spike's table: boot (the first second, nobody on
// air), scan (to 5 s, still alone), join (the coordinator appears, until the
// image has joined) and idle (joined, to 30 s of emulated time). The speed of
// a phase is its emulated time over the wall time it took. A run with BLE
// (at cpi 3, the only one BLE stands) goes on with the page's central: connect
// (from 30 s until the app has logged in) and ble (the connection held to 45 s,
// the app's status request once a second, as the app's polling).
import { B, BLE_OP, BLE_STATE, O, type Exports } from "../protocol.ts";
import { Runner, type Clock } from "../runner.ts";
import { ble, check, observe, put } from "../webemu.ts";

export const BENCH_MS = 30_000;
export const BOOT_END_MS = 1_000;
export const SCAN_END_MS = 5_000;
export const JOIN_MAX_MS = 20_000;
export const WARM_UP_MS = 3_000;
export const PHASES = ["boot", "scan", "join", "idle"] as const;
export const BLE_PHASES = ["connect", "ble"] as const;
export const ALL_PHASES = [...PHASES, ...BLE_PHASES] as const;
export type Phase = (typeof ALL_PHASES)[number];
export const BLE_CONNECT_MAX_MS = 15_000;
export const BLE_HELD_MS = 15_000;
export const BLE_POLL_MS = 1_000;

export interface BenchRun {
  cpi: number;
  // whether the idle loop is skipped (the manifest's idle range, or the ELF)
  idleSkip: boolean;
  // whether the app's central connects after the idle phase (BLE_PHASES)
  ble?: boolean;
}

export interface Setup {
  image: Uint8Array;
  shift: number;
  idle: [number, number] | null;
}

export interface PhaseResult {
  phase: Phase;
  emulatedMs: number;
  wallMs: number;
  speed: number | null;
}

export interface RunResult extends BenchRun {
  phases: PhaseResult[];
  joinedAtMs: number | null;
  /** When the app had logged in, for a run with BLE; null when it did not. */
  bleReadyAtMs?: number | null;
  emulatedMs: number;
  wallMs: number;
  speed: number;
}

export const round = (v: number, d: number): number => Math.round(v * 10 ** d) / 10 ** d;

export function runBench(x: Exports, setup: Setup, run: BenchRun, clock: Clock = performance, onPhase?: (p: Phase) => void): RunResult {
  put(x, x.image_buf, setup.image);
  const idle = run.idleSkip ? setup.idle : null;
  check(x, x.sim_new(run.cpi, 11, 0, 0, setup.shift, idle?.[0] ?? 0, idle?.[1] ?? 0), "sim_new");
  let failed: string | null = null;
  const r = new Runner(x, (m) => {
    if (m.type === "error") failed = m.text;
  }, clock);
  r.speed = 0;
  const joined = (): boolean => observe(x)[O.joined] === 1;
  const phases: PhaseResult[] = [];
  let joinedAt: number | null = null;
  const phase = (name: Phase, done: () => boolean, each?: () => void): void => {
    onPhase?.(name);
    const s0 = x.sim_now();
    const w0 = clock.now();
    while (!done()) {
      if (r.step() === "stopped") throw new Error(`the benchmark stopped in ${name} at ${x.sim_now().toFixed(0)} ms: ${failed ?? "?"}`);
      if (joinedAt === null && joined()) joinedAt = x.sim_now();
      each?.();
    }
    const emulatedMs = x.sim_now() - s0;
    const wallMs = clock.now() - w0;
    phases.push({ phase: name, emulatedMs: round(emulatedMs, 1), wallMs: round(wallMs, 1), speed: emulatedMs > 0 && wallMs > 0 ? round(emulatedMs / wallMs, 2) : null });
  };
  const w0 = clock.now();
  phase("boot", () => x.sim_now() >= BOOT_END_MS);
  phase("scan", () => x.sim_now() >= SCAN_END_MS);
  r.handle({ type: "coordinator", present: true });
  phase("join", () => joinedAt !== null || x.sim_now() >= SCAN_END_MS + JOIN_MAX_MS);
  phase("idle", () => x.sim_now() >= BENCH_MS);
  let bleReadyAt: number | null = null;
  if (run.ble) {
    r.handle({ type: "bleConnect", node: 0 });
    const ready = (): boolean => ble(x)[B.state] === BLE_STATE.ready;
    phase("connect", () => ready() || x.sim_now() >= BENCH_MS + BLE_CONNECT_MAX_MS);
    if (ready()) bleReadyAt = x.sim_now();
    const end = x.sim_now() + BLE_HELD_MS;
    let poll = x.sim_now();
    phase(
      "ble",
      () => x.sim_now() >= end,
      () => {
        if (bleReadyAt === null || x.sim_now() < poll) return;
        poll += BLE_POLL_MS;
        r.handle({ type: "bleCommand", op: BLE_OP.status });
      },
    );
  }
  const emulatedMs = x.sim_now();
  const wallMs = clock.now() - w0;
  const out: RunResult = { ...run, phases, joinedAtMs: joinedAt === null ? null : round(joinedAt, 1), emulatedMs: round(emulatedMs, 1), wallMs: round(wallMs, 1), speed: round(emulatedMs / wallMs, 2) };
  if (run.ble) out.bleReadyAtMs = bleReadyAt === null ? null : round(bleReadyAt, 1);
  return out;
}

// A few seconds of emulation before the runs, not counted: a browser first
// runs a module's code from a quick compile and optimises the hot functions
// later, which would slow the first run's boot alone.
export function warmUp(x: Exports, setup: Setup, clock: Clock = performance): void {
  put(x, x.image_buf, setup.image);
  check(x, x.sim_new(3, 11, 1, 0, setup.shift, setup.idle?.[0] ?? 0, setup.idle?.[1] ?? 0), "sim_new");
  const r = new Runner(x, () => {}, clock);
  r.speed = 0;
  while (x.sim_now() < WARM_UP_MS) if (r.step() === "stopped") return;
}
