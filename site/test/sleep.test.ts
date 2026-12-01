// The sleep of the chip as the page reads it (sleep/model.ts): the wake
// records of webemu's API 9, the spans of the strip, the share asleep, and
// the ZCL texts of a sleepy sensor (controls/zcl.ts, log/entries.ts).
import { describe, expect, test } from "vitest";

import { A, ACT_LEN, SLEEP, WAKE, WAKE_BIT, WAKE_LEN } from "../src/emulator/protocol";
import { fmtShare, kindOf, sleepShare, Timeline, wakeOf, wakeText, WINDOW_MS } from "../src/emulator/sleep/model";
import { announceCapability, battery, celsius, describeReply, reportAttributes, RX_ON_WHEN_IDLE, type Reply } from "../src/emulator/controls/zcl";
import { batteryGap } from "../src/emulator/power/panel";
import { estimate } from "../src/emulator/power/estimate";

function wakeRec(t: number, from: number, source: number, sleep: number) {
  const body = new Uint8Array(WAKE_LEN);
  const v = new DataView(body.buffer);
  v.setUint8(WAKE.source.at, source);
  v.setUint8(WAKE.sleep.at, sleep);
  v.setFloat64(WAKE.from.at, from, true);
  return { kind: 10, node: 0, seq: 0, t, body };
}

describe("the sleep of the chip", () => {
  test("a wake record reads back its source, its sleep and when that began", () => {
    expect(wakeOf(wakeRec(30_020, 30_001.5, WAKE_BIT.timer, SLEEP.suspend))).toEqual({ t: 30_020, from: 30_001.5, source: WAKE_BIT.timer, sleep: "suspend" });
    expect(kindOf(-1)).toBe(null);
    expect(kindOf(SLEEP.deep32k)).toBe("deep32k");
    expect(wakeText(WAKE_BIT.timer)).toBe("32 k timer");
    expect(wakeText(WAKE_BIT.pin | WAKE_BIT.timer)).toBe("32 k timer and pin");
  });

  test("the strip has the sleeps of the last 60 s, cut to it, and the one it is in up to now", () => {
    const line = new Timeline();
    line.add(wakeOf(wakeRec(10_000, 0, WAKE_BIT.timer, SLEEP.deep32k)));
    line.add(wakeOf(wakeRec(70_000, 40_000, WAKE_BIT.pin, SLEEP.deep32k)));
    line.mark(70_003, "report");
    expect(line.counts).toEqual({ all: 2, timer: 1, pin: 1 });
    const now = 80_000;
    expect(line.spans(now, "deep32k", 70_010)).toEqual([
      { from: 40_000, to: 70_000, sleep: "deep32k" },
      { from: 70_010, to: now, sleep: "deep32k" },
    ]);
    expect(line.spans(100_000, null, -1)).toEqual([{ from: 40_000, to: 70_000, sleep: "deep32k" }]);
    expect(line.spans(100_000, "suspend", 70_000 + 25_000)).toHaveLength(2);
    line.forget(now);
    expect(line.recent(now).map((w) => w.t)).toEqual([70_000]);
    expect(line.recentMarks(now + WINDOW_MS)).toEqual([]);
  });

  test("the share asleep is of the powered time, said to the hundredth near 100 %", () => {
    const a = new Float64Array(ACT_LEN);
    a[A.t] = 100_000;
    a[A.offMs] = 10_000;
    a[A.slept + 2 * SLEEP.deep32k + 1] = 89_800;
    a[A.slept + 2 * SLEEP.suspend + 1] = 20;
    expect(sleepShare(a)).toBeCloseTo(0.998, 6);
    expect(fmtShare(0.998)).toBe("99.80 %");
    expect(fmtShare(0.9999)).toBe("99.990 %");
    expect(fmtShare(0.5)).toBe("50.0 %");
    expect(sleepShare(new Float64Array(ACT_LEN))).toBe(null);
  });

  test("without a sourced current for deep sleep with the 32 k timer no battery time, and the text says what is missing", () => {
    const d = new Float64Array(ACT_LEN);
    d[A.t] = 60_000;
    d[A.awakeMs] = 10;
    d[A.slept + 2 * SLEEP.deep32k + 1] = 59_990;
    const text = batteryGap(estimate(d));
    expect(text).toMatch(/^No battery time while a state is left out: it needs a sourced current for deep sleep, 32 kB kept, 32 k clock running \(100 % of the time\)\.$/);
  });
});

describe("the ZCL of a sleepy sensor", () => {
  const reply = (cmd: number, payload: number[]): Reply => ({ t: 0, src: 0x7a21, srcEp: 1, dstEp: 1, cluster: 0x0402, profile: 0x0104, fc: 0x18, seq: 1, cmd, mfg: 0, payload: new Uint8Array(payload) });

  test("a report of MeasuredValue is read in degrees", () => {
    expect(reportAttributes(new Uint8Array([0x00, 0x00, 0x29, 0x35, 0x08]))).toEqual([{ id: 0, status: 0, type: 0x29, value: 2101 }]);
    expect(describeReply(reply(0x0a, [0x00, 0x00, 0x29, 0x35, 0x08]))).toBe("Temperature Measurement: Report Attributes: MeasuredValue = 21.01 °C");
    expect(describeReply(reply(0x01, [0x00, 0x00, 0x00, 0x29, 0xce, 0xff]))).toBe("Temperature Measurement: MeasuredValue = -0.50 °C");
    expect(celsius(-0x8000)).toBe("unknown");
  });

  test("the battery of Power Configuration is read in volts and percent, 0xff as unknown", () => {
    const power = (payload: number[]): Reply => ({ ...reply(0x01, payload), cluster: 0x0001 });
    expect(describeReply(power([0x20, 0x00, 0x00, 0x20, 28, 0x21, 0x00, 0x00, 0x20, 161]))).toBe("Power Configuration: BatteryVoltage = 2.8 V, BatteryPercentageRemaining = 80.5 %");
    expect(battery(0x0021, 0xff)).toBe("unknown");
    expect(battery(0x0034, 30)).toBe("3.0 V");
    expect(battery(0x0033, 2)).toBe(null);
  });

  test("the capability of a Device_annce tells a device that sleeps from one that listens", () => {
    const annce = (cap: number) => new Uint8Array([0x97, 0x21, 0x7a, 0x0f, 0x41, 0xbb, 0x6c, 0xa4, 0x38, 0xc1, 0xa4, cap]);
    expect((announceCapability(annce(0x80))! & RX_ON_WHEN_IDLE) === 0).toBe(true);
    expect((announceCapability(annce(0x8e))! & RX_ON_WHEN_IDLE) === 0).toBe(false);
    expect(announceCapability(new Uint8Array(5))).toBe(null);
  });
});
