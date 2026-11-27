export * from "./protocol.gen.ts";

export type ToWorker =
  | { type: "load"; wasmUrl: string; image: ArrayBuffer; elf: ArrayBuffer | null; shift: number; idle: [number, number] | null; cpi: number; coordinator: boolean }
  | { type: "speed"; value: number }
  | { type: "pause"; paused: boolean }
  | { type: "hidden"; hidden: boolean }
  | { type: "coordinator"; present: boolean }
  | { type: "permit"; seconds: number }
  | { type: "zcl"; cluster: number; cmd: number; payload: number[] }
  | { type: "hold"; pin: number; level: -1 | 0 | 1 };

export type FromWorker =
  | { type: "state"; obs: Float64Array; pins: Float64Array; lines: LogLine[]; rate: number; capacity: number; paused: boolean; hidden: boolean }
  | { type: "error"; text: string };

export interface LogLine {
  t: number;
  kind: number;
  text: string;
}

export interface Exports {
  memory: WebAssembly.Memory;
  api_version(): number;
  image_buf(len: number): number;
  elf_buf(len: number): number;
  arg_buf(len: number): number;
  sim_new(cpi: number, channel: number, coordinator: number, logFrames: number, shift: number, idleLo: number, idleHi: number): number;
  sim_run(ms: number): number;
  sim_now(): number;
  sim_coordinator(present: number): number;
  sim_permit(seconds: number): number;
  sim_zcl(cluster: number, cmd: number): number;
  sim_ring(bytes: number): number;
  sim_records(): number;
  sim_observe(): number;
  sim_log(): number;
  sim_pins(): number;
  sim_pin_hold(pin: number, level: number): number;
  out_ptr(): number;
  out_len(): number;
  out_clear(): void;
  regs_ptr(): number;
  sram_ptr(): number;
}
