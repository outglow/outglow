// What the pins table of the module (sim_pins, protocol.gen.ts PIN and PWM)
// says, in words: the function of each pin, its level and pull, the PWM
// channels' period, frequency and duty, and what the pin is on the board.
import { FUNC, PIN, PIN_STRIDE, PINS_PWM_AT, PULL, PWM, PWM_STRIDE } from "../protocol.ts";
import type { BoardData, Mark } from "../board/drawing.ts";

export const PIN_NAMES = Array.from({ length: 32 }, (_, i) => `P${"ABCD"[i >> 3]}${i & 7}`);

export interface PinState {
  index: number;
  name: string;
  func: number;
  mux: number;
  outLevel: number;
  level: number;
  floating: boolean;
  pull: number;
  pwm: number;
  inverted: boolean;
}

export interface PwmChannel {
  ch: number;
  enabled: boolean;
  inverted: boolean;
  max: number;
  cmp: number;
  hz: number;
  duty: number;
  clockHz: number;
}

export function readPins(t: Float64Array): PinState[] {
  return PIN_NAMES.map((name, i) => {
    const f = (k: keyof typeof PIN): number => t[i * PIN_STRIDE + PIN[k]] ?? 0;
    return { index: i, name, func: f("func"), mux: f("mux"), outLevel: f("outLevel"), level: f("level"), floating: f("floating") === 1, pull: f("pull"), pwm: f("pwm"), inverted: f("inverted") === 1 };
  });
}

export function readPwm(t: Float64Array): PwmChannel[] {
  return Array.from({ length: 6 }, (_, ch) => {
    const f = (k: keyof typeof PWM): number => t[PINS_PWM_AT + ch * PWM_STRIDE + PWM[k]] ?? 0;
    return { ch, enabled: f("enabled") === 1, inverted: f("inverted") === 1, max: f("max"), cmp: f("cmp"), hz: f("hz"), duty: f("duty"), clockHz: f("clockHz") };
  });
}

// The functions behind each mux value other than GPIO and PWM, in the order
// of the pin's names in the schematic symbol (reference 3.1): inferred for
// the mux values the emulator's PWM table does not confirm.
const OTHER: Record<string, Record<number, string>> = {
  PA0: { 0: "DMIC data in", 2: "UART RX" },
  PA7: { 0: "SWS (debug and flashing)", 1: "UART RTS" },
  PB1: { 1: "UART TX" },
  PB7: { 0: "SPI DO", 1: "UART RX" },
  PD2: { 0: "SPI CN", 1: "I2S LR" },
  PD3: { 1: "I2S SDI", 2: "7816 TRX" },
  PD4: { 0: "SWM", 1: "I2S SDO" },
};

export function functionName(p: PinState): string {
  switch (p.func) {
    case FUNC.gpioIn:
      return "GPIO input";
    case FUNC.gpioOut:
      return "GPIO output";
    case FUNC.pwm:
      return `PWM${p.pwm}${p.inverted ? "_N" : ""}`;
    default:
      return OTHER[p.name]?.[p.mux] ?? `alternate function ${p.mux}`;
  }
}

export const PULL_NAMES: Record<number, string> = {
  [PULL.none]: "none",
  [PULL.up1M]: "up 1 M",
  [PULL.down100k]: "down 100 k",
  [PULL.up10k]: "up 10 k",
};

export function levelText(p: PinState, drive: number): string {
  if (p.func === FUNC.pwm) return `${(drive * 100).toFixed(drive < 0.1 && drive > 0 ? 1 : 0)} %`;
  if (p.floating) return "floating";
  return p.level ? "high" : "low";
}

export function fmtHz(hz: number): string {
  if (hz >= 1e6) return `${(hz / 1e6).toFixed(2)} MHz`;
  if (hz >= 1e3) return `${(hz / 1e3).toFixed(hz >= 1e4 ? 1 : 2)} kHz`;
  return `${hz.toFixed(0)} Hz`;
}

export interface PinRole {
  name: string;
  info: string;
  mark: Mark;
  part: boolean;
}

// What each pin is on the drawn board: an LED, a pad, a header pin or a net.
export function roles(d: BoardData | null): Map<string, PinRole> {
  const out = new Map<string, PinRole>();
  if (!d) return out;
  for (const p of d.parts) if (p.pin) out.set(p.pin, { name: `${p.color ?? ""} LED`.trim(), info: p.info, mark: p.mark, part: true });
  for (const p of d.pads.pins) if (p.pin && /^P[A-D]\d$/.test(p.pin) && !out.has(p.pin)) out.set(p.pin, { name: `pad ${p.name}`, info: p.info, mark: p.mark, part: true });
  for (const h of d.headers) for (const p of h.pins) if (p.pin && !out.has(p.pin)) out.set(p.pin, { name: `header ${p.silk}`, info: p.info, mark: p.mark, part: false });
  for (const [pin, n] of Object.entries(d.nets ?? {})) if (!out.has(pin)) out.set(pin, { name: n.name, info: n.info, mark: n.mark, part: n.part ?? true });
  return out;
}

// A pin worth showing with "used only": driven by the firmware (GPIO
// output or PWM), pulled, moving, or a part of the board (LED, pad, net);
// not an input or an alternate function left as the chip starts.
export function used(p: PinState, role: PinRole | undefined, moved: boolean): boolean {
  return p.func === FUNC.gpioOut || p.func === FUNC.pwm || p.pull !== PULL.none || moved || role?.part === true;
}
