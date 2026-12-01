// Generated from emulator/rs/power/currents.toml by its test currents_gen_ts_is_current;
// POWER_WRITE_TS=1 cargo test --manifest-path emulator/rs/Cargo.toml -p power rewrites it.

export type Part = "chip" | "board";
export type Unit = "mA" | "uA" | "V";

export interface Current {
  readonly part: Part;
  readonly state: string;
  readonly level: number | null;
  readonly min: number | null;
  readonly typ: number | null;
  readonly max: number | null;
  readonly unit: Unit;
  readonly condition: string;
  readonly source: string | null;
}

export const CURRENTS: readonly Current[] = [
  { part: "chip", state: "rx", level: null, min: null, typ: 5.3, max: null, unit: "mA", condition: "receiving, whole chip, 3.3 V, 25 C", source: "DS Table 15-3" },
  { part: "chip", state: "tx", level: 0xa9, min: null, typ: 4.8, max: null, unit: "mA", condition: "transmitting at 0 dBm (level 0xa9, +0.04 dBm in the vendor's power table), whole chip, with DCDC", source: "DS Table 15-3" },
  { part: "chip", state: "tx", level: 0x3f, min: null, typ: null, max: null, unit: "mA", condition: "transmitting at +10.46 dBm (level 0x3f, the vendor's and Outglow's default): not in the datasheet", source: null },
  { part: "chip", state: "mcu", level: null, min: 3, typ: null, max: 7, unit: "mA", condition: "MCU working, \"about 3 to 7 mA\"; not in the datasheet", source: "HB 4.1.1" },
  { part: "chip", state: "stall", level: null, min: null, typ: null, max: null, unit: "mA", condition: "MCU stalled until an interrupt (register 0x6f): not in the datasheet nor the handbook", source: null },
  { part: "chip", state: "suspend", level: null, min: 30, typ: null, max: 70, unit: "uA", condition: "suspend: \"about 60 to 70 uA\", and a later example assumes 30 uA; the two places disagree, say nothing of the 32 k clock, and the datasheet has no figure", source: "HB 4.1.1, HB 4.2.8.1" },
  { part: "chip", state: "deep", level: null, min: null, typ: 0.4, max: null, unit: "uA", condition: "deep sleep without retention, without the 32 k RC (pad wake)", source: "DS Table 15-3" },
  { part: "chip", state: "deep_8k", level: null, min: null, typ: 1, max: 3.1, unit: "uA", condition: "deep sleep keeping 8 kB, without the 32 k RC (pad wake)", source: "DS Table 15-3" },
  { part: "chip", state: "deep_16k", level: null, min: null, typ: 1.2, max: 3.3, unit: "uA", condition: "deep sleep keeping 16 kB, without the 32 k RC (pad wake)", source: "DS Table 15-3" },
  { part: "chip", state: "deep_32k", level: null, min: null, typ: 1.4, max: 3.5, unit: "uA", condition: "deep sleep keeping 32 kB, without the 32 k RC (pad wake)", source: "DS Table 15-3" },
  { part: "chip", state: "deep_k32", level: null, min: null, typ: null, max: null, unit: "uA", condition: "deep sleep with the 32 k RC running (timer wake): not in the datasheet; the handbook's \"less than 1 uA, 1 to 2 uA with flash standby\" names no condition", source: null },
  { part: "chip", state: "deep_8k_k32", level: null, min: null, typ: null, max: null, unit: "uA", condition: "deep sleep keeping 8 kB with the 32 k RC running (timer wake): not in the datasheet; the handbook says \"between 2 and 3 uA\" for retention, no size", source: null },
  { part: "chip", state: "deep_16k_k32", level: null, min: null, typ: null, max: null, unit: "uA", condition: "deep sleep keeping 16 kB with the 32 k RC running (timer wake): not in the datasheet; the handbook says \"between 2 and 3 uA\" for retention, no size", source: null },
  { part: "chip", state: "deep_32k_k32", level: null, min: null, typ: null, max: null, unit: "uA", condition: "deep sleep keeping 32 kB with the 32 k RC running (timer wake): not in the datasheet; the handbook says \"between 2 and 3 uA\" for retention, no size", source: null },
  { part: "chip", state: "flash_program", level: null, min: null, typ: 10, max: null, unit: "mA", condition: "flash page program, on top of the chip; one value in the table, typ or max not told apart", source: "DS Table 15-7" },
  { part: "chip", state: "flash_erase", level: null, min: null, typ: 10, max: null, unit: "mA", condition: "flash sector erase, on top of the chip; one value in the table, typ or max not told apart", source: "DS Table 15-7" },
  { part: "board", state: "led", level: null, min: 1, typ: null, max: 2, unit: "mA", condition: "the red (PD4) or green (PA0) LED driven high through its 1 k resistor, \"about 1-2 mA each\"; inferred from the schematic", source: "LILYGO T-Zigbee V1.0 schematic (R5, R6), Outglow lab board reference 2.4" },
  { part: "board", state: "ldo", level: null, min: null, typ: 2, max: null, unit: "uA", condition: "ground current of one RT9080-33 regulator at no load; the board has two, U4 for the TLSR8258 and U6 for the ESP32-C3, both on while the sensor runs (one part of the board's own current below, the rest of which no source gives)", source: "Richtek RT9080 product page, read in the Outglow lab board reference 2.2 and 2.4" },
  { part: "board", state: "led_drop", level: null, min: null, typ: null, max: null, unit: "V", condition: "the LEDs' forward voltage: the part is not named", source: null },
  { part: "board", state: "board", level: null, min: null, typ: null, max: null, unit: "mA", condition: "the rest of the board (two RT9080 LDOs, the ESP32-C3 and its flash, the AP5054 charger): no figure in any mode", source: null },
];
