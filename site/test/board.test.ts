// The drawing of the LILYGO T-Zigbee as data (board/lilygo-t-zigbee.json),
// held to reference/boards/lilygo-t-zigbee-v1.2.md: every TLSR8258 pin that
// reaches a header has its pin there, the headers in the order of section
// 3.4, the LEDs and pads of sections 1 and 3.4, and no picture of the vendor.
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, test } from "vitest";

import { BOARDS } from "../src/emulator/boards.gen";
import { pinIndex } from "../src/emulator/board/drawing";
import { LILYGO } from "../src/emulator/board/lilygo";

const site = join(dirname(fileURLToPath(import.meta.url)), "..");

// Section 3.4, from the ESP32 end to the USB end.
const ONE_SIDE = "3V3, RST, MTMS(GPIO4), MTDI(GPIO5), MTCK(GPIO6), MTDO(GPIO7), IO08, NC, NC, NC, TLB4, TLB5, TLC0, GND, TLC1, TLC2, TLC3, TLC4, 5V, NC, NC";
const OTHER_SIDE = "GND, IO01, IO02, TX(GPIO21), RX(GPIO20), NC, GND, NC, NC, NC, NC, NC, TLD7, TLA1, TLD2, TLD3, NC, NC, NC, NC, NC";
// Section 3.1: the TLSR8258 pins that reach a header.
const ON_HEADERS = ["PB4", "PB5", "PC0", "PC1", "PC2", "PC3", "PC4", "PD2", "PD3", "PD7", "PA1"];

describe("the LILYGO T-Zigbee drawing", () => {
  test("its headers are labelled as on the silkscreen, in the order of the reference", () => {
    const [one, other] = LILYGO.headers;
    expect(one!.pins.map((p) => p.name).join(", ")).toBe(ONE_SIDE);
    expect(other!.pins.map((p) => p.name).join(", ")).toBe(OTHER_SIDE);
  });

  test("every TLSR8258 pin that reaches a header has its element there, named TL<port><n>", () => {
    const tl = LILYGO.headers.flatMap((h) => h.pins).filter((p) => p.kind === "tlsr");
    expect(tl.map((p) => p.pin).sort()).toEqual([...ON_HEADERS].sort());
    for (const p of tl) expect(p.silk).toBe(`TL${p.pin!.slice(1)}`);
    for (const p of LILYGO.headers.flatMap((h) => h.pins)) {
      expect(p.kind === "tlsr").toBe(/^TL[A-D]\d$/.test(p.silk));
      if (p.kind === "esp") expect(p.esp, p.name).toBeTruthy();
    }
  });

  test("the LEDs, pads and chips of the reference", () => {
    const part = (id: string) => LILYGO.parts.find((p) => p.id === id)!;
    expect(part("led-green")).toMatchObject({ pin: "PA0", color: "green", side: "tlsr" });
    expect(part("led-green").info).toMatch(/PWM0_N.*1 k/);
    expect(part("led-red")).toMatchObject({ pin: "PD4", color: "red", side: "tlsr" });
    expect(part("led-blue")).toMatchObject({ color: "blue", side: "esp" });
    expect(part("esp")).toMatchObject({ side: "esp", sub: "not emulated" });
    expect(part("tlsr").side).toBe("tlsr");
    for (const id of ["btn-rst", "btn-key", "usb", "dip", "bat", "ant-esp", "ant-tlsr", "ufl-esp", "ufl-tlsr", "led-chg"]) expect(part(id), id).toBeTruthy();
    expect(LILYGO.pads.pins.map((p) => p.name)).toEqual(["+3.3V", "SWM", "GND", "TX", "RST"]);
    expect(LILYGO.pads.pins.find((p) => p.name === "SWM")!.pin).toBe("PA7");
    expect(part("dip").mark).toBe("I");
  });

  test("every element says what it is and where the fact comes from", () => {
    for (const p of [...LILYGO.parts, ...LILYGO.pads.pins, ...LILYGO.headers.flatMap((h) => h.pins)]) {
      expect(p.info.length, JSON.stringify(p)).toBeGreaterThan(5);
      expect(["E", "I"]).toContain(p.mark);
    }
    expect(LILYGO.note).toMatch(/not the manufacturer's artwork/);
  });

  test("fits the board's 75 × 29 mm and keeps its pins on it", () => {
    expect(LILYGO.size).toEqual([750, 290]);
    for (const h of LILYGO.headers) expect(h.x0 + (h.pins.length - 1) * h.pitch).toBeLessThan(750);
    for (const p of LILYGO.parts) {
      expect(p.x, p.id).toBeGreaterThanOrEqual(0);
      expect(p.y + (p.h ?? 0), p.id).toBeLessThanOrEqual(290);
    }
  });

  test("is the drawing the board table names for the LILYGO image", () => {
    expect(BOARDS.find((b) => b.name === LILYGO.board)?.devboard).toBe(LILYGO.id);
    expect(pinIndex("PA0")).toBe(0);
    expect(pinIndex("PD4")).toBe(28);
    expect(pinIndex("PA7")).toBe(7);
    expect(pinIndex("RESETB")).toBeNull();
  });

  test("no picture file comes with it", () => {
    const files = readdirSync(join(site, "src/emulator/board"));
    expect(files.filter((f) => /\.(png|jpe?g|webp|gif|svg)$/i.test(f))).toEqual([]);
    expect(readFileSync(join(site, "src/emulator/board/lilygo-t-zigbee.json"), "utf8")).not.toMatch(/https?:|data:image/);
  });
});
