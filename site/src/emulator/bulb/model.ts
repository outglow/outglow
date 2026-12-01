// The light of a bulb from its PWM channels, as the page draws it: each
// channel's share of the period is the share of its LEDs' light (the
// firmware's curves are already in it, so the page puts no second curve on
// top), a white channel shines at its colour temperature from the board
// table, the red, green and blue LEDs as the sRGB primaries. The sum is the
// colour of the light. An approximation for the eye, not a measurement: the
// LEDs' real spectra and their relative power are not known.
import type { ChannelRole, EmuBoard, EmuChannel } from "../boards.gen.ts";
import { pinIndex } from "../board/drawing.ts";
import { O } from "../protocol.ts";

// A dimmable bulb's profile says nothing of its white: the page shows it at
// the warm white of a filament and says so.
export const DIMM_MIREDS = 370;

export type Rgb = readonly [number, number, number];

export interface Light {
  // the colour at full brightness, sRGB 0..255
  rgb: Rgb;
  // the light emitted, 0 (off) .. 1 (every channel's worth of one full white)
  intensity: number;
  // the correlated colour temperature when the light is near white, kelvin
  kelvin: number | null;
  // the channels' shares in the order of the board's table
  shares: number[];
}

// Planckian locus in CIE 1931 xy (Kim et al., 1667..25000 K).
export function planckXy(kelvin: number): [number, number] {
  const t = Math.min(25000, Math.max(1667, kelvin));
  const t1 = 1e3 / t;
  const x =
    t <= 4000 ? -0.2661239 * t1 ** 3 - 0.234358 * t1 ** 2 + 0.8776956 * t1 + 0.17991 : -3.0258469 * t1 ** 3 + 2.1070379 * t1 ** 2 + 0.2226347 * t1 + 0.24039;
  const y =
    t <= 2222
      ? -1.1063814 * x ** 3 - 1.3481102 * x ** 2 + 2.18555832 * x - 0.20219683
      : t <= 4000
        ? -0.9549476 * x ** 3 - 1.37418593 * x ** 2 + 2.09137015 * x - 0.16748867
        : 3.081758 * x ** 3 - 5.8733867 * x ** 2 + 3.75112997 * x - 0.37001483;
  return [x, y];
}

// CIE XYZ to linear sRGB (D65).
export function xyzToLinear([X, Y, Z]: Rgb): [number, number, number] {
  return [3.2406 * X - 1.5372 * Y - 0.4986 * Z, -0.9689 * X + 1.8758 * Y + 0.0415 * Z, 0.0557 * X - 0.204 * Y + 1.057 * Z];
}

export function linearToXyz([r, g, b]: Rgb): [number, number, number] {
  return [0.4124 * r + 0.3576 * g + 0.1805 * b, 0.2126 * r + 0.7152 * g + 0.0722 * b, 0.0193 * r + 0.1192 * g + 0.9505 * b];
}

// The linear sRGB of a white at a colour temperature, brightest primary 1.
export function whiteLinear(kelvin: number): [number, number, number] {
  const [x, y] = planckXy(kelvin);
  const rgb = xyzToLinear([x / y, 1, (1 - x - y) / y]).map((v) => Math.max(0, v));
  const m = Math.max(...rgb);
  return [rgb[0]! / m, rgb[1]! / m, rgb[2]! / m];
}

// McCamy's approximation of the correlated colour temperature from xy.
export function mccamy(x: number, y: number): number {
  const n = (x - 0.332) / (0.1858 - y);
  return 449 * n ** 3 + 3525 * n ** 2 + 6823.3 * n + 5520.33;
}

export function encode(v: number): number {
  const c = Math.min(1, Math.max(0, v));
  return 255 * (c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055);
}

export function channelLinear(c: EmuChannel): [number, number, number] {
  switch (c.role) {
    case "r":
      return [1, 0, 0];
    case "g":
      return [0, 1, 0];
    case "b":
      return [0, 0, 1];
    default:
      return whiteLinear(1e6 / (c.mireds ?? DIMM_MIREDS));
  }
}

// How far from the white curve a light may be and still have a colour
// temperature: the distance in xy, small enough that a mix of two whites
// passes and a tint of colour does not.
const WHITE_DUV = 0.02;

export function lightOf(channels: readonly EmuChannel[], shares: readonly number[]): Light {
  const sum = [0, 0, 0];
  channels.forEach((c, i) => {
    const s = Math.min(1, Math.max(0, shares[i] ?? 0));
    const v = channelLinear(c);
    for (let k = 0; k < 3; k++) sum[k]! += s * v[k]!;
  });
  const peak = Math.max(...sum);
  if (!(peak > 1e-6)) return { rgb: [0, 0, 0], intensity: 0, kelvin: null, shares: [...shares] };
  const rgb = sum.map((v) => Math.round(encode(v / peak))) as unknown as Rgb;
  const [X, Y, Z] = linearToXyz(sum as unknown as Rgb);
  const x = X / (X + Y + Z);
  const y = Y / (X + Y + Z);
  const k = mccamy(x, y);
  const [px, py] = planckXy(k);
  const near = k >= 1667 && k <= 25000 && Math.hypot(x - px, y - py) <= WHITE_DUV;
  return { rgb, intensity: Math.min(1, peak), kelvin: near ? Math.round(k) : null, shares: [...shares] };
}

// The share of each channel from the observation: the drive of the pin it
// reaches, so that an inverted output (PWM0_N) reads as it lights.
export function sharesOf(channels: readonly EmuChannel[], obs: Float64Array): number[] {
  return channels.map((c) => {
    const i = pinIndex(c.pin);
    return i === null ? (obs[O.duty + c.pwm] ?? 0) : (obs[O.pins + i] ?? 0);
  });
}

export const ROLE_NAMES: Record<ChannelRole, string> = { warm: "warm white", cold: "cold white", r: "red", g: "green", b: "blue" };

export function roleName(c: EmuChannel, board: EmuBoard): string {
  if (c.role !== "warm") return ROLE_NAMES[c.role];
  return board.channels.some((x) => x.role === "cold") ? "warm white" : "white";
}

export function hexOf(rgb: Rgb): string {
  return `#${rgb.map((v) => v.toString(16).padStart(2, "0")).join("")}`;
}

// A line for the page: what the light looks like in words.
export function describeLight(l: Light): string {
  if (l.intensity <= 0) return "off";
  const pct = `${(l.intensity * 100).toFixed(l.intensity < 0.1 ? 1 : 0)} %`;
  return l.kelvin !== null ? `white ≈ ${Math.round(l.kelvin / 50) * 50} K, ${pct}` : `colour ${hexOf(l.rgb)}, ${pct}`;
}

// The pins of a bulb board's LEDs, for the pins panel.
export function pinRoles(board: EmuBoard): Map<string, { name: string; info: string; mark: "E" | "I"; part: boolean }> {
  return new Map(
    board.channels.map((c) => [c.pin, { name: `${roleName(c, board)} LEDs`, info: `PWM${c.pwm} drives the ${roleName(c, board)} LEDs of ${board.name} (board table, from its profile)`, mark: "E", part: true }]),
  );
}
