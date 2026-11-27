export * from "./protocol.gen.ts";
import type { Reply } from "./controls/zcl.ts";

export type ToWorker =
  | { type: "load"; wasmUrl: string; image: ArrayBuffer; elf: ArrayBuffer | null; shift: number; idle: [number, number] | null; cpi: number; coordinator: boolean; counterAt: number; fwlog: number | null }
  | { type: "speed"; value: number }
  | { type: "pause"; paused: boolean }
  | { type: "hidden"; hidden: boolean }
  | { type: "coordinator"; present: boolean }
  | { type: "permit"; seconds: number }
  | { type: "zcl"; cluster: number; cmd: number; payload: number[]; ep?: number; group?: number | null; mfg?: number | null; general?: boolean }
  | { type: "zdo"; cluster: number; payload: number[] }
  | { type: "hold"; pin: number; level: -1 | 0 | 1 }
  | { type: "pcap" }
  | { type: "power"; on: boolean }
  | { type: "reset" }
  | { type: "factoryReset" }
  | { type: "eraseNv" };

export type FromWorker =
  | { type: "state"; obs: Float64Array; pins: Float64Array; act: Float64Array; records: Uint8Array[]; notes: LogLine[]; replies: Reply[]; rate: number; capacity: number; paused: boolean; hidden: boolean }
  | { type: "pcap"; bytes: Uint8Array; frames: number }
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
  sim_zcl_ex(ep: number, addrMode: number, dst: number, cluster: number, cmd: number, mfg: number, general: number): number;
  sim_zdo(cluster: number): number;
  sim_ring(bytes: number): number;
  sim_fwlog(addr: number): number;
  sim_records(): number;
  sim_pcap(): number;
  sim_observe(): number;
  sim_log(): number;
  sim_pins(): number;
  sim_activity(): number;
  sim_pin_hold(pin: number, level: number): number;
  sim_power(on: number): number;
  sim_reset(): number;
  sim_factory_reset(): number;
  sim_erase_nv(): number;
  sim_counter_at(at: number): number;
  out_ptr(): number;
  out_len(): number;
  out_clear(): void;
  regs_ptr(): number;
  sram_ptr(): number;
}
