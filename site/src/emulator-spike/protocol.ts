export const OBS_LEN = 64;
export const OBS_PINS = 32;

export const O = {
  now: 0,
  cycles: 1,
  resets: 2,
  frames: 3,
  joined: 4,
  short: 5,
  awakeMs: 6,
  sleepMs: 7,
  stallMs: 8,
  rxOnMs: 9,
  txMs: 10,
  pads: 11,
  duty: 15,
  pwmEn: 21,
  dutFrames: 22,
  pc: 24,
  pins: OBS_LEN - OBS_PINS,
} as const;

export type ToWorker =
  | { type: "load"; wasmUrl: string; image: ArrayBuffer; elf: ArrayBuffer | null; cpi: number; coordinator: boolean }
  | { type: "speed"; value: number }
  | { type: "pause"; paused: boolean }
  | { type: "coordinator"; present: boolean }
  | { type: "permit"; seconds: number }
  | { type: "zcl"; cluster: number; cmd: number; payload: number[] };

export type FromWorker =
  | { type: "state"; obs: Float64Array; log: string; rate: number; capacity: number; paused: boolean }
  | { type: "error"; text: string };

export interface Exports {
  memory: WebAssembly.Memory;
  image_buf(len: number): number;
  elf_buf(len: number): number;
  arg_buf(len: number): number;
  sim_new(cpi: number, channel: number, coordinator: number, logFrames: number): number;
  sim_run(ms: number): number;
  sim_now(): number;
  sim_coordinator(present: number): void;
  sim_permit(seconds: number): void;
  sim_zcl(cluster: number, cmd: number): number;
  sim_observe(): number;
  sim_log(): number;
  out_ptr(): number;
  out_clear(): void;
}
