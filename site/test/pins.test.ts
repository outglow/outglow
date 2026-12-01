// The pins panel's reading of the module's pin table, in words.
import { describe, expect, test } from "vitest";

import { LILYGO } from "../src/emulator/board/lilygo";
import { FUNC, PIN, PIN_STRIDE, PINS_LEN, PINS_PWM_AT, PULL, PWM, PWM_STRIDE } from "../src/emulator/protocol";
import { fmtHz, functionName, levelText, readPins, readPwm, roles, used } from "../src/emulator/pins/model";

function table(set: (t: Float64Array) => void): Float64Array {
  const t = new Float64Array(PINS_LEN);
  for (let i = 0; i < 32; i++) t[i * PIN_STRIDE + PIN.pwm] = -1;
  set(t);
  return t;
}

const pin = (t: Float64Array, i: number, k: keyof typeof PIN, v: number) => (t[i * PIN_STRIDE + PIN[k]] = v);

describe("the pin table", () => {
  test("names functions in words, PWM with its channel and polarity", () => {
    const t = table((t) => {
      pin(t, 0, "func", FUNC.pwm);
      pin(t, 0, "pwm", 0);
      pin(t, 0, "inverted", 1);
      pin(t, 9, "func", FUNC.other);
      pin(t, 9, "mux", 1);
      pin(t, 15, "func", FUNC.other);
      pin(t, 15, "mux", 1);
      pin(t, 7, "func", FUNC.other);
      pin(t, 28, "func", FUNC.gpioOut);
      pin(t, 12, "func", FUNC.other);
      pin(t, 12, "mux", 3);
    });
    const p = readPins(t);
    expect(p.map(functionName).filter((_, i) => [0, 7, 9, 15, 28, 12, 1].includes(i))).toEqual(["PWM0_N", "GPIO input", "SWS (debug and flashing)", "UART TX", "alternate function 3", "UART RX", "GPIO output"]);
    expect(p[9]!.name).toBe("PB1");
    expect(p[15]!.name).toBe("PB7");
  });

  test("tells the level, a floating pad and a PWM pin's share", () => {
    const t = table((t) => {
      pin(t, 1, "level", 1);
      pin(t, 2, "floating", 1);
      pin(t, 3, "func", FUNC.pwm);
      pin(t, 3, "pull", PULL.up10k);
    });
    const p = readPins(t);
    expect([levelText(p[0]!, 0), levelText(p[1]!, 1), levelText(p[2]!, 0), levelText(p[3]!, 0.063)]).toEqual(["low", "high", "floating", "6.3 %"]);
    expect(used(p[0]!, undefined, false)).toBe(false);
    expect(used(p[0]!, undefined, true)).toBe(true);
    expect(used(p[3]!, undefined, false)).toBe(true);
    expect(used({ ...p[0]!, func: FUNC.other }, undefined, false)).toBe(false);
    expect(used({ ...p[0]!, func: FUNC.gpioOut }, undefined, false)).toBe(true);
  });

  test("reads the PWM channels", () => {
    const t = table((t) => {
      const at = PINS_PWM_AT + 2 * PWM_STRIDE;
      t[at + PWM.enabled] = 1;
      t[at + PWM.max] = 24000;
      t[at + PWM.cmp] = 6000;
      t[at + PWM.hz] = 1000;
      t[at + PWM.duty] = 0.25;
    });
    expect(readPwm(t)[2]).toMatchObject({ ch: 2, enabled: true, max: 24000, cmp: 6000, hz: 1000, duty: 0.25, inverted: false });
    expect(readPwm(t)[0]!.enabled).toBe(false);
    expect([fmtHz(1000), fmtHz(24e6), fmtHz(500), fmtHz(16000)]).toEqual(["1.00 kHz", "24.00 MHz", "500 Hz", "16.0 kHz"]);
  });

  test("names each pin as the LILYGO board has it", () => {
    const r = roles(LILYGO);
    expect(r.get("PA0")).toMatchObject({ name: "green LED", part: true });
    expect(r.get("PD4")).toMatchObject({ name: "red LED", part: true });
    expect(r.get("PA7")).toMatchObject({ name: "pad SWM", part: true });
    expect(r.get("PB4")).toMatchObject({ name: "header TLB4", part: false });
    expect(r.get("PB1")?.name).toBe("UART TX");
    expect(r.get("PB7")?.name).toBe("UART RX");
    expect(r.get("PB6")).toMatchObject({ name: "not connected", part: false });
    expect(roles(null).size).toBe(0);
  });
});
