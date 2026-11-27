// The bulb of the emulator page: the light computed from the PWM channels
// with the board table, and a view for every board.
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, test } from "vitest";

import "../src/emulator/board/lilygo";
import { BOARDS, type EmuBoard } from "../src/emulator/boards.gen";
import { DIMM_MIREDS, describeLight, lightOf, planckXy, sharesOf, whiteLinear } from "../src/emulator/bulb/model";
import { O, OBS_LEN } from "../src/emulator/protocol";
import { viewKind } from "../src/emulator/view";

const site = join(dirname(fileURLToPath(import.meta.url)), "..");
const board = (name: string): EmuBoard => BOARDS.find((b) => b.name === name)!;
const tw = board("EGLO_ZM_TW-4.60");
const rgbtw = board("EGLO_ZM_RGB_TW-4.60");

describe("the light of a bulb from its channels", () => {
  test("tunable white: the warm channel alone is the warm end of the profile, the cold one the cold end, half and half between", () => {
    expect(tw.channels.map((c) => [c.role, c.mireds])).toEqual([["warm", tw.ct[1]], ["cold", tw.ct[0]]]);
    const warm = lightOf(tw.channels, [1, 0]);
    const cold = lightOf(tw.channels, [0, 1]);
    const mid = lightOf(tw.channels, [0.5, 0.5]);
    expect(Math.abs(warm.kelvin! - 1e6 / tw.ct[1]) / (1e6 / tw.ct[1])).toBeLessThan(0.02);
    expect(Math.abs(cold.kelvin! - 1e6 / tw.ct[0]) / (1e6 / tw.ct[0])).toBeLessThan(0.02);
    expect(mid.kelvin!).toBeGreaterThan(warm.kelvin! + 500);
    expect(mid.kelvin!).toBeLessThan(cold.kelvin! - 500);
    expect(warm.rgb[0] / warm.rgb[2]).toBeGreaterThan(cold.rgb[0] / cold.rgb[2]);
    expect([warm.intensity, cold.intensity, mid.intensity]).toEqual([1, 1, expect.closeTo(1, 2)]);
    expect(lightOf(tw.channels, [0.25, 0.25]).intensity).toBeCloseTo(0.5, 2);
  });

  test("RGB (1, 0, 0) is red, and no white", () => {
    const red = lightOf(rgbtw.channels, [0, 0, 1, 0, 0]);
    expect(red.rgb).toEqual([255, 0, 0]);
    expect(red.kelvin).toBeNull();
    expect(describeLight(red)).toBe("colour #ff0000, 100 %");
    expect(lightOf(rgbtw.channels, [0, 0, 0, 1, 0]).rgb).toEqual([0, 255, 0]);
    expect(lightOf(rgbtw.channels, [0, 0, 0, 0, 0.25]).rgb).toEqual([0, 0, 255]);
    expect(lightOf(rgbtw.channels, [0, 0, 0, 0, 0.25]).intensity).toBeCloseTo(0.25);
    const white = lightOf(rgbtw.channels, [0, 0, 1, 1, 1]);
    expect(white.rgb).toEqual([255, 255, 255]);
    expect(white.kelvin).toBeGreaterThan(6000);
  });

  test("a dim light keeps its colour, an unlit one is off", () => {
    expect(lightOf(rgbtw.channels, [0, 0, 0.02, 0.01, 0]).rgb).toEqual(lightOf(rgbtw.channels, [0, 0, 1, 0.5, 0]).rgb);
    expect(describeLight(lightOf(rgbtw.channels, [0, 0, 0, 0, 0]))).toBe("off");
  });

  test("a dimmable bulb's white is the assumed warm white of a filament", () => {
    const d = board("ESMLFzm_w6_Dimm-4.63");
    expect(d.channels).toEqual([{ role: "warm", pwm: 0, pin: "PC1", invert: false }]);
    expect(lightOf(d.channels, [1]).kelvin).toBeCloseTo(1e6 / DIMM_MIREDS, -2);
  });

  test("the white curve and its colours are those of the Planckian locus", () => {
    const [x, y] = planckXy(6504);
    expect(x).toBeCloseTo(0.3135, 3);
    expect(y).toBeCloseTo(0.3237, 2);
    const w = whiteLinear(2700);
    expect(w[0]).toBe(1);
    expect(w[2]).toBeLessThan(0.5);
  });

  test("a channel's share is the drive of its pin, so an inverted output reads as it lights", () => {
    const obs = new Float64Array(OBS_LEN);
    obs[O.pins + 18] = 0.75; // PC2, the cold white of EGLO_ZM_RGB_TW-4.60
    obs[O.duty + 0] = 0.25;
    expect(sharesOf(rgbtw.channels, obs)).toEqual([0, 0.75, 0, 0, 0]);
  });
});

describe("a view for every board", () => {
  test("each board of the table has a drawing or a bulb, a board the page does not know the bars", () => {
    for (const b of BOARDS) {
      const kind = viewKind({ board: b.name, devboard: b.devboard });
      expect(kind, b.name).toBe(b.devboard ? "drawing" : "bulb");
      expect(b.channels.length, b.name).toBeGreaterThan(0);
      for (const c of b.channels) expect(c.pin, b.name).toMatch(/^P[A-D][0-7]$/);
    }
    expect(viewKind({ board: "SOMEONE_ELSES-1.0", devboard: null })).toBe("bars");
    expect(viewKind({ board: null, devboard: null })).toBe("bars");
    expect(viewKind({ board: "X", devboard: "unknown-devboard" })).toBe("bars");
  });

  test("site/public/boards.json lists the same channels as the emulator's table", () => {
    const json = JSON.parse(readFileSync(join(site, "public/boards.json"), "utf8")) as { name: string; channels: unknown[]; ct_min?: number; ct_max?: number }[];
    expect(json.length).toBe(21);
    for (const j of json) {
      const b = board(j.name);
      expect(j.channels, j.name).toEqual(b.channels);
      if (b.channels.length > 1) expect([j.ct_min, j.ct_max], j.name).toEqual(b.ct);
    }
    const kinds = new Set(json.map((j) => (j.channels as { role: string }[]).map((c) => c.role).join(" ")));
    expect([...kinds].sort()).toEqual(["warm", "warm cold", "warm cold r g b", "warm r g b"]);
  });
});
