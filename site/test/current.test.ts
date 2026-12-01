// The estimated current on synthetic totals: the sum of time by current as an
// interval, its units, the states left out and named, the windows of the
// history, the chart's seconds and the texts of the panel.
import { describe, expect, test } from "vitest";

import { LILYGO } from "../src/emulator/board/lilygo";
import { A, ACT_LEN, SLEEP } from "../src/emulator/protocol";
import { CURRENTS } from "../src/emulator/power/currents.gen";
import { batteryHours, currentOf, currentText, delta, estimate, fmtCharge, fmtCurrent, fmtRange, highOf, items, lowOf, meanMa, perDay } from "../src/emulator/power/estimate";
import { boardText, History, ledsOf, missingText, niceTop, THIN_MS } from "../src/emulator/power/panel";

function act(set: Partial<Record<keyof typeof A, number>>, extra: [number, number][] = []): Float64Array {
  const a = new Float64Array(ACT_LEN);
  for (const [k, v] of Object.entries(set)) a[A[k as keyof typeof A]] = v;
  for (const [i, v] of extra) a[i] = v;
  return a;
}

const slept = (kind: number, k32: boolean): number => A.slept + 2 * kind + (k32 ? 1 : 0);
const close = (a: number, b: number): boolean => Math.abs(a - b) <= 1e-9 * Math.max(1, Math.abs(b));

describe("the currents of currents.gen.ts", () => {
  test("carry a source with every number and none without", () => {
    for (const c of CURRENTS) {
      const known = c.min !== null || c.typ !== null || c.max !== null;
      expect(c.source !== null, c.state).toBe(known);
    }
    expect([lowOf(currentOf("rx")!), highOf(currentOf("rx")!)]).toEqual([5.3, 5.3]);
    expect([lowOf(currentOf("suspend")!), highOf(currentOf("suspend")!)]).toEqual([0.03, 0.07]);
    expect(lowOf(currentOf("deep_8k")!)).toBe(0.001);
    expect(highOf(currentOf("deep_8k")!)).toBeCloseTo(0.0031, 12);
    expect(lowOf(currentOf("deep_8k_k32")!)).toBeNull();
    expect(currentOf("tx", 0xa9)?.typ).toBe(4.8);
    expect(currentOf("tx", 0x3f)?.typ).toBeNull();
    expect(currentOf("tx", 0x10)).toBeNull();
    expect(currentText(currentOf("mcu"))).toBe("3–7 mA");
    expect(currentText(currentOf("deep_16k"))).toBe("typ 1.2, max 3.3 µA");
    expect(currentText(currentOf("stall"))).toBe("no data");
  });
});

describe("the estimate", () => {
  test("sums time by current as an interval in mA·ms, the CPU beside the radio from nothing to its own figure on top", () => {
    const d = act({ t: 10_000, awakeMs: 10_000, rxOnMs: 9_000, txModeMs: 0, txLevel: 0xa9 });
    const e = estimate(d);
    expect(e.missing).toEqual([]);
    expect(close(e.low, 9000 * 5.3 + 1000 * 3)).toBe(true);
    expect(close(e.high, 9000 * 5.3 + 9000 * 7 + 1000 * 7)).toBe(true);
    const [lo, hi] = meanMa(e)!;
    expect(close(lo, 5.07) && close(hi, 11.77)).toBe(true);
    const by = Object.fromEntries(e.items.map((i) => [i.id, i.ms]));
    expect([by.rx, by.mcu, by.mcu_radio]).toEqual([9000, 1000, 9000]);
    expect(fmtRange(meanMa(e))).toBe("5.07 mA – 11.77 mA");
    expect(perDay(e)!.map((v) => Math.round(v * 100) / 100)).toEqual([121.68, 282.48]);
  });

  test("puts micro-amperes and milli-amperes on one scale: an hour in suspend is 30 to 70 µAh", () => {
    const e = estimate(act({ t: 3_600_000 }, [[slept(SLEEP.suspend, true), 3_600_000]]));
    expect(close(e.low / 3_600_000, 0.03) && close(e.high / 3_600_000, 0.07)).toBe(true);
    expect(fmtRange([e.low / 3_600_000, e.high / 3_600_000], fmtCharge)).toBe("30 µAh – 70 µAh");
    const pad = estimate(act({ t: 1000 }, [[slept(SLEEP.deep32k, false), 1000]]));
    expect(meanMa(pad)!.map(fmtCurrent)).toEqual(["1.40 µA", "3.50 µA"]);
  });

  test("leaves a state with time and no current out of the sum and names it, but not one that took no time", () => {
    const d = act({ t: 2000, awakeMs: 1000, rxOnMs: 900, txModeMs: 100, stallMs: 0, txLevel: 0x3f }, [[slept(SLEEP.deep8k, true), 1000]]);
    const e = estimate(d);
    expect(e.missing.map((m) => m.id)).toEqual(["tx", "deep_8k_k32_timer"]);
    expect(close(e.low, 900 * 5.3)).toBe(true);
    expect(close(e.high, 900 * 5.3 + 1000 * 7)).toBe(true);
    expect(missingText(e)).toBe(
      "Left out of the sum, no source gives its current: transmitting, level 0x3f (0.1 s: transmitting at +10.46 dBm (level 0x3f, the vendor's and Outglow's default): not in the datasheet); " +
        "deep sleep, 8 kB kept, 32 k clock running (1.0 s: deep sleep keeping 8 kB with the 32 k RC running (timer wake): not in the datasheet; " +
        "the handbook says \"between 2 and 3 uA\" for retention, no size). The figures above are lower than the chip's.",
    );
    expect(batteryHours(e, 1000)).toBeNull();
    expect(missingText(estimate(act({ t: 1, awakeMs: 1 })))).toBe("");
  });

  test("counts the flash on top of the chip, no supply as nothing and the LEDs by the time and level their pins are driven", () => {
    const leds = ledsOf(LILYGO);
    expect(leds).toEqual([
      { pin: 0, label: "Green LED (PA0)" },
      { pin: 28, label: "Red LED (PD4)" },
    ]);
    const d = act({ t: 3000, awakeMs: 1000, offMs: 2000, flashProgramMs: 10, flashEraseMs: 150, txLevel: 0xa9 }, [[A.pinDrivenMs, 500]]);
    const e = estimate(d, leds);
    expect(close(e.low, 1000 * 3 + 160 * 10 + 500 * 1)).toBe(true);
    expect(close(e.high, 1000 * 7 + 160 * 10 + 500 * 2)).toBe(true);
    const led = e.items.find((i) => i.id === "led_0")!;
    expect([led.group, led.ms, led.low, led.high]).toEqual(["board", 500, 1, 2]);
    expect(e.items.find((i) => i.id === "led_28")!.ms).toBe(0);
    expect(e.items.find((i) => i.id === "off")!.ms).toBe(2000);
    const [lo, hi] = batteryHours(e, 1000)!;
    expect(close(lo, 1000 / (e.low / 3000)) && close(hi, 1000 / (e.high / 3000))).toBe(true);
    expect(batteryHours(e, 0)).toBeNull();
  });

  test("a stall beside the radio is the radio's; the rest of the stall has no current", () => {
    const it = items(act({ t: 100, awakeMs: 20, stallMs: 80, rxOnMs: 50, txLevel: 0xa9 }));
    const by = Object.fromEntries(it.map((i) => [i.id, i.ms]));
    expect([by.mcu, by.mcu_radio, by.stall, by.rx]).toEqual([0, 20, 50, 50]);
  });

  test("a difference of totals keeps the TX level of now", () => {
    const d = delta(act({ t: 5000, rxOnMs: 4000, txLevel: 0xa9 }), act({ t: 1000, rxOnMs: 1000, txLevel: 0x3f }));
    expect([d[A.t], d[A.rxOnMs], d[A.txLevel]]).toEqual([4000, 3000, 0xa9]);
  });

  test("formats currents and charges by their size", () => {
    expect([5.3, 0.07, 0.0014, 0.0000004, 0].map(fmtCurrent)).toEqual(["5.30 mA", "70.0 µA", "1.40 µA", "0 nA", "0"]);
    expect([150, 5.31, 0.07, 0.0012, 0].map(fmtCharge)).toEqual(["150 mAh", "5.3 mAh", "70 µAh", "1.2 µAh", "0"]);
    expect(fmtRange(null)).toBe("–");
    expect(fmtRange([1, 1])).toBe("1.00 mA");
    expect([0.4, 3, 12, 0.07].map(niceTop)).toEqual([0.5, 5, 20, 0.1]);
  });
});

describe("the history", () => {
  const at = (t: number, rx = t): Float64Array => act({ t, awakeMs: t, rxOnMs: rx, txLevel: 0xa9 });

  test("keeps a sample every 100 ms of emulated time for 61 s and gives the last second and minute", () => {
    const h = new History();
    for (let t = 0; t <= 120_000; t += 16) h.push(at(t));
    expect(h.latest![A.t]).toBe(120_000);
    const sec = h.last(1000)!;
    expect(sec[A.t]).toBeGreaterThanOrEqual(1000);
    expect(sec[A.t]).toBeLessThan(1000 + THIN_MS + 16);
    const min = h.last(60_000)!;
    expect(min[A.t]).toBeGreaterThanOrEqual(60_000);
    expect(h.last(62_000)).toBeNull();
    const s = h.seconds(60);
    expect(s.length).toBe(60);
    expect(s.every((d) => d !== null && (d[A.t] ?? 0) > 900 && (d[A.t] ?? 0) <= 1100)).toBe(true);
  });

  test("starts again when the totals go back, as after a restart of the emulation", () => {
    const h = new History();
    for (let t = 0; t <= 5000; t += 100) h.push(at(t));
    h.push(at(200));
    expect(h.latest![A.t]).toBe(200);
    expect(h.last(100)).toBeNull();
    const s = h.seconds(60);
    expect(s.filter((d) => d !== null).length).toBe(0);
  });

  test("the chart's seconds before the start are empty", () => {
    const h = new History();
    for (let t = 0; t <= 3500; t += 50) h.push(at(t));
    const s = h.seconds(60);
    expect(s.slice(0, 57).every((d) => d === null)).toBe(true);
    expect(s.slice(57).every((d) => d !== null)).toBe(true);
  });
});

describe("the texts", () => {
  test("say the board is not in the estimate and no battery time of it is given", () => {
    expect(boardText()).toMatch(/^Not in the estimate: the rest of the board \(two RT9080 LDOs, the ESP32-C3 and its flash, the AP5054 charger\): no figure in any mode\./);
    expect(boardText()).toMatch(/Nothing here says how long the board runs from a battery\.$/);
  });
});
