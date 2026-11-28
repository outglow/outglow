export * from "./protocol.gen.ts";
import type { Reply } from "./controls/zcl.ts";

/** An image for a chip of the world, as the page placed it. */
export interface ChipImage {
  image: ArrayBuffer;
  elf: ArrayBuffer | null;
  shift: number;
  idle: [number, number] | null;
  counterAt: number;
  /** The sector of its MAC record, -1 when the layout is not known (then the chip keeps its own address). */
  macAt: number;
  fwlog: number | null;
}

/** A node the worker adds to the world: a chip with its image, or a scripted router or end device. */
export type NodeSpec = { name: string; x: number; y: number } & ({ kind: "chip"; chip: ChipImage } | { kind: "router" | "endDevice" | "sleepy" });

/** Where the first chip and the coordinator stand, the walls, the seed and the nodes after them. */
export interface World {
  first: { name: string; x: number; y: number };
  coord: { x: number; y: number };
  walls: number;
  seed: number;
  nodes: NodeSpec[];
}

export type ToWorker =
  | ({ type: "load"; wasmUrl: string; cpi: number; coordinator: boolean; world?: World } & ChipImage)
  | { type: "add"; node: NodeSpec }
  | { type: "remove"; node: number }
  | { type: "place"; node: number; x: number; y: number }
  | { type: "walls"; db: number }
  | { type: "select"; node: number }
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
  | { type: "eraseNv" }
  | { type: "bleConnect"; node: number }
  | { type: "bleDisconnect" }
  | { type: "bleCommand"; op: number; a?: number; b?: number }
  | { type: "bleRead"; handle: number }
  | { type: "bleWrite"; handle: number; data: number[] };

export type FromWorker =
  | {
      type: "state";
      obs: Float64Array;
      pins: Float64Array;
      act: Float64Array;
      nodes: Float64Array;
      links: Float64Array;
      /** The page's BLE central (BLE_OBS_LEN numbers, B), what the chips advertise (ADV entries) and the characteristics found (CHR entries). */
      ble: Float64Array;
      adverts: Uint8Array;
      gatt: Uint8Array;
      records: Uint8Array[];
      notes: LogLine[];
      replies: Reply[];
      rate: number;
      capacity: number;
      paused: boolean;
      hidden: boolean;
    }
  | { type: "added"; node: number; name: string }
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
  sim_add(kind: number, x: number, y: number, shift: number, idleLo: number, idleHi: number, counterAt: number, macAt: number): number;
  sim_remove(node: number): number;
  sim_place(node: number, x: number, y: number): number;
  sim_walls(dbPerM: number): number;
  sim_seed(seed: number): number;
  sim_select(node: number): number;
  sim_mac(at: number): number;
  sim_nodes(): number;
  sim_links(): number;
  sim_ble_connect(node: number): number;
  sim_ble_disconnect(): number;
  sim_ble_command(op: number, a: number, b: number): number;
  sim_ble_read(handle: number): number;
  sim_ble_write(handle: number): number;
  sim_ble(): number;
  sim_ble_adverts(): number;
  sim_ble_gatt(): number;
  out_ptr(): number;
  out_len(): number;
  out_clear(): void;
  regs_ptr(): number;
  sram_ptr(): number;
}
