// The supply and reset in words: the factory reset's sequence with the
// firmware's times, its progress, what started the chip and the counter, and
// where each layout keeps the counter.
import { describe, expect, test } from "vitest";

import { LILYGO } from "../src/emulator/board/lilygo";
import { planText, sequenceText, startLine } from "../src/emulator/controls/power";
import { counterSector } from "../src/emulator/image";
import { CAUSE, FACTORY, KIND, NO_COUNTER, O, OBS_LEN, RESET } from "../src/emulator/protocol";
import { EntryBuilder, startText } from "../src/emulator/log/entries";
import { startOf, type Batch } from "../src/emulator/records";

function obs(set: Partial<Record<keyof typeof O, number>>): Float64Array {
  const o = new Float64Array(OBS_LEN);
  o[O.power] = 1;
  o[O.counter] = -1;
  for (const [k, v] of Object.entries(set)) o[O[k as keyof typeof O]] = v;
  return o;
}

describe("the factory reset", () => {
  test("is the stock sequence with the firmware's times: three short power-ons, two long, the sixth resets", () => {
    expect(FACTORY.sequence).toEqual([false, false, false, true, true]);
    expect([FACTORY.longMs, FACTORY.commitMs]).toEqual([6000, 30000]);
    expect(FACTORY.shortOnMs).toBeLessThan(FACTORY.longMs);
    expect(FACTORY.longOnMs).toBeGreaterThan(FACTORY.longMs);
    expect(FACTORY.longOnMs).toBeLessThan(FACTORY.commitMs);
    expect(FACTORY.planMs).toBe(6 * FACTORY.cutMs + 3 * FACTORY.shortOnMs + 2 * FACTORY.longOnMs);
    expect(sequenceText()).toBe(
      "The stock sequence, with the firmware's times: 3 power-ons shorter than 6 s (here 1 s), 2 between 6 s and 30 s (here 7.5 s), 1 s off between them; the power-on after them resets. A power-on of 30 s or more ends the sequence.",
    );
  });

  test("says what it does, waiting first for the power-on in progress to be counted", () => {
    expect(planText(obs({}))).toBeNull();
    expect(planText(obs({ planMs: 24000, planSteps: 6, counter: 1 }))).toBe("Waiting for this power-on to count as one that lasted (the counter reads 1), at most 30.5 s…");
    expect(planText(obs({ planMs: 24000, planSteps: 6, planStep: 2, planDoneMs: 3500 }))).toBe("Power-on 2 of 6 · 3.5 s of 24 s");
    expect(planText(obs({ planMs: 24000, planSteps: 6, planStep: 4, planDoneMs: 15000, power: 0 }))).toBe("Off, 4 of 6 power-ons done · 15 s of 24 s");
  });
});

describe("the start of the chip", () => {
  test("is told with its cause and the power-on counter", () => {
    expect(startLine(obs({ cause: CAUSE.powerOn, upMs: 12_300, counter: 1, resets: 2 }))).toBe("Started by power-on, 12.3 s ago · power-on counter 1 · 2 restarts");
    expect(startLine(obs({ cause: CAUSE.resetb, counter: 0 }))).toContain("Started by RESETB, 0.0 s ago · power-on counter 0 (none open)");
    expect(startLine(obs({ cause: CAUSE.watchdog }))).toContain("power-on counter unknown");
    expect(startLine(obs({ power: 0 }))).toBe("No power: the chip stands still, its RAM is lost, its flash keeps the network.");
  });

  test("goes into the log from the module's record", () => {
    const body = (resets: number, cause: number, counter: number) => {
      const b = new Uint8Array(6);
      new DataView(b.buffer).setUint32(RESET.resets.at, resets, true);
      b[RESET.cause.at] = cause;
      b[RESET.counter.at] = counter;
      return b;
    };
    const b: Batch = {
      count: 3,
      dropped: 0,
      firstSeq: 0,
      records: [
        { kind: KIND.reset, node: 0, seq: 0, t: 0, body: body(0, CAUSE.powerOn, 1) },
        { kind: KIND.reset, node: 0, seq: 1, t: 12_000, body: body(1, CAUSE.watchdog, NO_COUNTER) },
        { kind: KIND.reset, node: 0, seq: 2, t: 13_000, body: body(2, CAUSE.software, 0) },
      ],
    };
    expect(startOf(b.records[1]!)).toEqual({ resets: 1, cause: CAUSE.watchdog, counter: null });
    expect(new EntryBuilder().add(b).map((e) => [e.t, e.layer, e.text])).toEqual([
      [0, "event", "start: power-on, power-on counter 1"],
      [12_000, "event", "restart #1: watchdog"],
      [13_000, "event", "restart #2: software reset, power-on counter 0"],
    ]);
    expect(startText({ resets: 3, cause: CAUSE.resetb, counter: 2 })).toBe("restart #3: RESETB, power-on counter 2");
  });

  test("finds the counter where the board's layout keeps it, or the layout chosen", () => {
    expect(counterSector({ shift: 0, idle: null, board: LILYGO.board, source: "manifest" })).toBe(0x7f000);
    expect(counterSector({ shift: 0x6a000, idle: null, board: "EGLO_ZM_RGB_TW-4.60", source: "manifest" })).toBe(0xcf000);
    expect(counterSector({ shift: 0x6a000, idle: null, board: null, source: "layout", layout: "AWOX_1M" })).toBe(0xcf000);
    expect(counterSector({ shift: -1, idle: null, board: null, source: "elf" })).toBe(-1);
  });
});

describe("the drawing of the LILYGO T-Zigbee", () => {
  test("has GPIO0 as the switch of the TLSR8258's supply beside U4, and RST as RESETB", () => {
    const sw = LILYGO.parts.find((p) => p.id === "gpio0")!;
    expect(sw).toMatchObject({ type: "switch", side: "power", mark: "E" });
    expect(sw.info).toMatch(/GPIO0.*U4/);
    expect(LILYGO.parts.find((p) => p.id === "u4")!.info).toMatch(/GPIO0/);
    expect(LILYGO.pads.pins.find((p) => p.name === "RST")).toMatchObject({ pin: "RESETB" });
  });
});
