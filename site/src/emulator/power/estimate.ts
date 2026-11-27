// The estimated current of the TLSR8258: the emulator's times in each state
// (sim_activity) by the currents of currents.gen.ts, which carry only what a
// source prints. Each figure is an interval, from the lowest value the source
// gives to the highest; a state that took time and has no current is left out
// of the sum and named. Nothing here knows the board beside the chip but its
// LEDs.
import { A, ACT_LEN, SLEEP } from "../protocol.ts";
import { CURRENTS, type Current } from "./currents.gen.ts";

export const MS_PER_HOUR = 3_600_000;

export type Group = "chip" | "board";

export interface Item {
  id: string;
  label: string;
  group: Group;
  ms: number;
  // mA; null when no source gives the state's current
  low: number | null;
  high: number | null;
  current: Current | null;
  note: string;
}

export interface Estimate {
  ms: number;
  items: Item[];
  // mA·ms of the items that have a current
  low: number;
  high: number;
  // items that took time and have no current, left out of low and high
  missing: Item[];
}

export interface Led {
  pin: number;
  label: string;
}

const UNIT_MA = { mA: 1, uA: 0.001, V: Number.NaN } as const;

export function lowOf(c: Current): number | null {
  const v = c.min ?? c.typ ?? c.max;
  return v === null ? null : v * UNIT_MA[c.unit];
}

export function highOf(c: Current): number | null {
  const v = c.max ?? c.typ ?? c.min;
  return v === null ? null : v * UNIT_MA[c.unit];
}

export function currentOf(state: string, level: number | null = null): Current | null {
  return CURRENTS.find((c) => c.state === state && (level === null || c.level === level)) ?? null;
}

function fromFile(id: string, label: string, group: Group, ms: number, c: Current | null, note = ""): Item {
  return { id, label, group, ms, low: c ? lowOf(c) : null, high: c ? highOf(c) : null, current: c, note };
}

// The state of currents.toml for each sleep kind of SLEEP, with pads alone
// and with the 32 k clock running. The handbook's suspend figure says nothing
// of the 32 k clock, so it stands for both.
const SLEEP_STATES: Record<keyof typeof SLEEP, readonly [string, string, string]> = {
  suspend: ["suspend", "suspend", "Suspend"],
  deep: ["deep", "deep_k32", "Deep sleep, nothing kept"],
  deep8k: ["deep_8k", "deep_8k_k32", "Deep sleep, 8 kB kept"],
  deep16k: ["deep_16k", "deep_16k_k32", "Deep sleep, 16 kB kept"],
  deep32k: ["deep_32k", "deep_32k_k32", "Deep sleep, 32 kB kept"],
};

export function delta(now: Float64Array, then: Float64Array | null): Float64Array {
  const d = new Float64Array(ACT_LEN);
  for (let i = 0; i < ACT_LEN; i++) d[i] = (now[i] ?? 0) - (then?.[i] ?? 0);
  d[A.txLevel] = now[A.txLevel] ?? 0;
  return d;
}

const hex = (v: number): string => `0x${v.toString(16).padStart(2, "0")}`;

// What the chip and the LEDs drew over d, a difference of two sim_activity
// totals (delta), the TX level being the one now.
export function items(d: Float64Array, leds: readonly Led[] = []): Item[] {
  const at = (i: number): number => Math.max(0, d[i] ?? 0);
  const rx = at(A.rxOnMs);
  const tx = at(A.txModeMs);
  const awake = at(A.awakeMs);
  const stall = at(A.stallMs);
  const radio = rx + tx;
  const cpuInRadio = Math.min(radio, awake);
  const stallInRadio = Math.min(radio - cpuInRadio, stall);
  const level = d[A.txLevel] ?? 0;
  const mcu = currentOf("mcu");
  const txAt = currentOf("tx", level);
  const out: Item[] = [
    fromFile("rx", "Receiving", "chip", rx, currentOf("rx")),
    fromFile("tx", `Transmitting, level ${hex(level)}`, "chip", tx, txAt, txAt ? "" : `no entry for TX level ${hex(level)} in currents.toml`),
    fromFile("mcu", "CPU running, radio idle", "chip", awake - cpuInRadio, mcu),
    {
      id: "mcu_radio",
      label: "CPU running beside the radio",
      group: "chip",
      ms: cpuInRadio,
      low: mcu ? 0 : null,
      high: mcu ? highOf(mcu) : null,
      current: mcu,
      note: "from nothing, if the datasheet's whole-chip RX and TX figures hold the CPU, to the CPU's own figure on top",
    },
    fromFile("stall", "CPU stalled", "chip", stall - stallInRadio, currentOf("stall")),
  ];
  for (const [name, kind] of Object.entries(SLEEP) as [keyof typeof SLEEP, number][]) {
    const [pad, k32, label] = SLEEP_STATES[name];
    out.push(fromFile(`${pad}_pad`, `${label}, pads alone`, "chip", at(A.slept + 2 * kind), currentOf(pad)));
    out.push(fromFile(`${k32}_timer`, `${label}, 32 k clock running`, "chip", at(A.slept + 2 * kind + 1), currentOf(k32)));
  }
  out.push(fromFile("flash_program", "Flash programming (on top)", "chip", at(A.flashProgramMs), currentOf("flash_program")));
  out.push(fromFile("flash_erase", "Flash erasing (on top)", "chip", at(A.flashEraseMs), currentOf("flash_erase")));
  out.push({ id: "off", label: "No supply", group: "chip", ms: at(A.offMs), low: 0, high: 0, current: null, note: "" });
  const led = currentOf("led");
  for (const l of leds) out.push(fromFile(`led_${l.pin}`, l.label, "board", at(A.pinDrivenMs + l.pin), led, "time times the level the pin is driven at"));
  return out;
}

export function estimate(d: Float64Array, leds: readonly Led[] = []): Estimate {
  const all = items(d, leds);
  let low = 0;
  let high = 0;
  const missing: Item[] = [];
  for (const it of all) {
    if (it.ms <= 0) continue;
    if (it.low === null || it.high === null) missing.push(it);
    else {
      low += it.low * it.ms;
      high += it.high * it.ms;
    }
  }
  return { ms: Math.max(0, d[A.t] ?? 0), items: all, low, high, missing };
}

// The mean current over the estimate's time, mA, as an interval.
export function meanMa(e: Estimate): [number, number] | null {
  return e.ms > 0 ? [e.low / e.ms, e.high / e.ms] : null;
}

// mAh in an hour and in a day at the estimate's mean.
export function perHour(e: Estimate): [number, number] | null {
  return meanMa(e);
}

export function perDay(e: Estimate): [number, number] | null {
  const m = meanMa(e);
  return m ? [m[0] * 24, m[1] * 24] : null;
}

// Hours a battery of mAh lasts at the estimate's mean, longest first, or
// null while a state is missing or nothing drew current.
export function batteryHours(e: Estimate, mAh: number): [number, number] | null {
  const m = meanMa(e);
  if (!m || e.missing.length || !(mAh > 0) || m[0] <= 0) return null;
  return [mAh / m[0], mAh / m[1]];
}

export function fmtCurrent(mA: number): string {
  if (mA === 0) return "0";
  if (mA >= 1) return `${mA.toFixed(mA >= 100 ? 0 : 2)} mA`;
  const uA = mA * 1000;
  if (uA >= 1) return `${uA.toFixed(uA >= 100 ? 0 : uA >= 10 ? 1 : 2)} µA`;
  return `${(uA * 1000).toFixed(0)} nA`;
}

export function fmtRange(r: [number, number] | null, fmt: (v: number) => string = fmtCurrent): string {
  if (!r) return "–";
  const [a, b] = r;
  return fmt(a) === fmt(b) ? fmt(a) : `${fmt(a)} – ${fmt(b)}`;
}

export function fmtCharge(mAh: number): string {
  if (mAh === 0) return "0";
  if (mAh >= 100) return `${mAh.toFixed(0)} mAh`;
  if (mAh >= 1) return `${mAh.toFixed(1)} mAh`;
  return `${(mAh * 1000).toFixed(mAh * 1000 >= 10 ? 0 : 1)} µAh`;
}

export function fmtHours(h: number): string {
  if (h >= 24 * 365) return `${(h / 24 / 365).toFixed(1)} years`;
  if (h >= 48) return `${(h / 24).toFixed(0)} days`;
  return `${h.toFixed(h >= 10 ? 0 : 1)} h`;
}

// The figure of a current as its source prints it.
export function currentText(c: Current | null): string {
  if (!c) return "";
  const u = c.unit === "uA" ? "µA" : c.unit;
  const parts = [c.min !== null ? `min ${c.min}` : "", c.typ !== null ? `typ ${c.typ}` : "", c.max !== null ? `max ${c.max}` : ""].filter(Boolean);
  if (c.min !== null && c.max !== null && c.typ === null) return `${c.min}–${c.max} ${u}`;
  return parts.length ? `${parts.join(", ")} ${u}` : "no data";
}
