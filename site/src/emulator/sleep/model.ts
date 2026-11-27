// The sleeps of the chip as the module reports them: the kind it is in now
// (sim_observe), each wake with the sleep it ended (a wake record), and the
// last 60 s of them as spans for a timeline.
import { A, SLEEP, WAKE, WAKE_BIT } from "../protocol.gen.ts";
import type { Rec } from "../records.ts";

export type SleepKind = keyof typeof SLEEP;

const KIND_OF: SleepKind[] = (Object.entries(SLEEP) as [SleepKind, number][]).sort((a, b) => a[1] - b[1]).map(([k]) => k);

export const SLEEP_LABEL: Record<SleepKind, string> = {
  suspend: "Suspend",
  deep: "Deep sleep, nothing kept",
  deep8k: "Deep sleep, 8 kB kept",
  deep16k: "Deep sleep, 16 kB kept",
  deep32k: "Deep sleep, 32 kB kept",
};

// The few words the drawing writes under the chip.
export const SLEEP_SHORT: Record<SleepKind, string> = {
  suspend: "suspend",
  deep: "deep sleep",
  deep8k: "deep sleep",
  deep16k: "deep sleep",
  deep32k: "deep sleep",
};

export const kindOf = (n: number): SleepKind | null => (n >= 0 ? (KIND_OF[n] ?? null) : null);

// What woke the chip, from its status bits (analog 0x44), in words.
export function wakeText(bits: number): string {
  const out: string[] = [];
  if (bits & WAKE_BIT.timer) out.push("32 k timer");
  if (bits & WAKE_BIT.pin) out.push("pin");
  if (bits & WAKE_BIT.comparator) out.push("comparator");
  if (bits & WAKE_BIT.core) out.push("core");
  return out.join(" and ") || "nothing told";
}

export interface Wake {
  t: number;
  from: number;
  source: number;
  sleep: SleepKind;
}

export function wakeOf(r: Rec): Wake {
  const v = new DataView(r.body.buffer, r.body.byteOffset, r.body.byteLength);
  return { t: r.t, from: v.getFloat64(WAKE.from.at, true), source: v.getUint8(WAKE.source.at), sleep: kindOf(v.getUint8(WAKE.sleep.at)) ?? "suspend" };
}

export interface Span {
  from: number;
  to: number;
  sleep: SleepKind;
}

export const WINDOW_MS = 60_000;

// The sleeps and wakes of the last WINDOW_MS: the wakes as they came, the
// sleep the chip is in now as an open span up to now.
export class Timeline {
  private wakes: Wake[] = [];
  private marks: { t: number; what: string }[] = [];
  counts = { all: 0, timer: 0, pin: 0 };

  clear(): void {
    this.wakes = [];
    this.marks = [];
    this.counts = { all: 0, timer: 0, pin: 0 };
  }

  add(w: Wake): void {
    this.wakes.push(w);
    this.counts.all++;
    if (w.source & WAKE_BIT.timer) this.counts.timer++;
    if (w.source & WAKE_BIT.pin) this.counts.pin++;
  }

  mark(t: number, what: string): void {
    this.marks.push({ t, what });
  }

  forget(now: number): void {
    const from = now - WINDOW_MS;
    while (this.wakes.length && this.wakes[0]!.t < from) this.wakes.shift();
    while (this.marks.length && this.marks[0]!.t < from) this.marks.shift();
  }

  // Spans of sleep inside [now - WINDOW_MS, now], cut to it.
  spans(now: number, sleep: SleepKind | null, since: number): Span[] {
    const from = now - WINDOW_MS;
    const out: Span[] = this.wakes.filter((w) => w.t > from).map((w) => ({ from: Math.max(from, w.from), to: w.t, sleep: w.sleep }));
    if (sleep && since >= 0) out.push({ from: Math.max(from, since), to: now, sleep });
    return out.filter((s) => s.to > s.from);
  }

  recent(now: number): Wake[] {
    return this.wakes.filter((w) => w.t > now - WINDOW_MS);
  }

  recentMarks(now: number): { t: number; what: string }[] {
    return this.marks.filter((m) => m.t > now - WINDOW_MS);
  }
}

// The share of the powered time spent asleep, of a sim_activity total.
export function sleepShare(act: ArrayLike<number>): number | null {
  let slept = 0;
  for (let i = 0; i < 2 * Object.keys(SLEEP).length; i++) slept += act[A.slept + i] ?? 0;
  const powered = (act[A.t] ?? 0) - (act[A.offMs] ?? 0);
  return powered > 0 ? slept / powered : null;
}

export function fmtShare(v: number): string {
  const p = v * 100;
  return `${p >= 99 && p < 100 ? p.toFixed(p >= 99.985 ? 3 : 2) : p.toFixed(p >= 10 ? 1 : 2)} %`;
}
