// Bulb images in the WebAssembly module, placed by their manifest alone (no
// ELF), as the page runs them: the dimmable one follows Off, On and the
// level on PWM0, the colour one lights red after Move to Hue red, and the
// page's model of its light reads it as red.
import assert from "node:assert/strict";
import { test } from "node:test";

import { BOARDS } from "../src/emulator/boards.gen.ts";
import { lightOf, sharesOf } from "../src/emulator/bulb/model.ts";
import { O } from "../src/emulator/protocol.ts";
import { observe } from "../src/emulator/webemu.ts";
import { joinedBulb, skipFor, zcl } from "./bulbs.ts";

const DIMM = "ESMLFzm_w6_Dimm-4.63";
const RGBTW = "EGLO_ZM_RGB_TW-4.60";

test("the dimmable image with its manifest: PWM0 is 0 after Off, lit after On, dimmer at level 64 than at 254", { skip: skipFor(DIMM) }, async () => {
  const x = await joinedBulb(DIMM);
  const pwm0 = (): number => observe(x)[O.duty] ?? NaN;
  zcl(x, 6, 0, []);
  const off = pwm0();
  zcl(x, 6, 1, []);
  const on = pwm0();
  zcl(x, 8, 4, [254, 0, 0]);
  const hi = pwm0();
  zcl(x, 8, 4, [64, 0, 0]);
  const lo = pwm0();
  console.log(`${DIMM}: PWM0 off ${off}, on ${on.toFixed(4)}, level 254 ${hi.toFixed(4)}, level 64 ${lo.toFixed(4)}`);
  assert.equal(off, 0);
  assert.ok(on > 0);
  assert.ok(lo > 0 && lo < hi, `${lo} < ${hi}`);
});

test("the colour image: after Move to Hue red the bulb is red, its warm and cold whites dark", { skip: skipFor(RGBTW) }, async () => {
  const x = await joinedBulb(RGBTW);
  const b = BOARDS.find((v) => v.name === RGBTW)!;
  zcl(x, 6, 1, []);
  zcl(x, 8, 4, [254, 0, 0]);
  zcl(x, 0x0300, 0x06, [0, 254, 0, 0]);
  const shares = sharesOf(b.channels, observe(x));
  const l = lightOf(b.channels, shares);
  console.log(`${RGBTW} red: shares ${shares.map((s) => s.toFixed(4)).join(" ")}, light ${l.rgb.join(",")} at ${l.intensity.toFixed(3)}`);
  assert.deepEqual(shares.slice(0, 2), [0, 0]);
  assert.ok(shares[2]! > 0.99 && shares[3]! < 0.01 && shares[4]! < 0.01, shares.join(" "));
  assert.ok(l.rgb[0] === 255 && l.rgb[1] < 40 && l.rgb[2] < 40, l.rgb.join(","));
  zcl(x, 0x0300, 0x0a, [0x72, 0x01, 0, 0]);
  const warm = lightOf(b.channels, sharesOf(b.channels, observe(x)));
  assert.ok(warm.kelvin !== null && Math.abs(warm.kelvin - 1e6 / 370) < 100, `370 mireds: ${warm.kelvin} K`);
});
