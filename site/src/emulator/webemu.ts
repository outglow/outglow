import { ACT_LEN, API_VERSION, BLE_OBS_LEN, E, LINKS_LEN, NODES_LEN, OBS_LEN, PINS_LEN, type Exports } from "./protocol.ts";
import { parseBatch, type Batch } from "./records.ts";

export class ApiError extends Error {}

const decoder = new TextDecoder();

export async function instantiate(bytes: BufferSource | WebAssembly.Module): Promise<Exports> {
  const instance = bytes instanceof WebAssembly.Module ? await WebAssembly.instantiate(bytes, {}) : (await WebAssembly.instantiate(bytes, {})).instance;
  const x = instance.exports as unknown as Partial<Exports>;
  const have = typeof x.api_version === "function" ? x.api_version() : 0;
  if (have !== API_VERSION) {
    throw new ApiError(
      `the emulator module speaks API version ${have || "none"}, this page expects ${API_VERSION}: build the module and the page from the same commit`,
    );
  }
  return x as Exports;
}

export function put(x: Exports, alloc: (n: number) => number, bytes: Uint8Array): void {
  const p = alloc(bytes.length);
  new Uint8Array(x.memory.buffer, p, bytes.length).set(bytes);
}

export function outBytes(x: Exports): Uint8Array {
  return new Uint8Array(x.memory.buffer, x.out_ptr(), x.out_len()).slice();
}

export function outText(x: Exports): string {
  const s = decoder.decode(outBytes(x));
  x.out_clear();
  return s;
}

export function errorName(code: number): string {
  return Object.entries(E).find(([, v]) => v === code)?.[0] ?? `error ${code}`;
}

export function check(x: Exports, code: number, what: string): void {
  if (code !== E.ok) throw new ApiError(`${what}: ${errorName(code)}: ${outText(x)}`);
}

export function takeLog(x: Exports): string {
  const n = x.sim_log();
  const s = decoder.decode(new Uint8Array(x.memory.buffer, x.out_ptr(), n));
  x.out_clear();
  return s;
}

export function takeRecordBytes(x: Exports): Uint8Array {
  check(x, x.sim_records(), "sim_records");
  const b = outBytes(x);
  x.out_clear();
  return b;
}

export function takeRecords(x: Exports): Batch {
  return parseBatch(takeRecordBytes(x));
}

/** The last frames on air as a pcap file (LINKTYPE_IEEE802_15_4_WITHFCS). */
export function pcapBytes(x: Exports): Uint8Array {
  check(x, x.sim_pcap(), "sim_pcap");
  const b = outBytes(x);
  x.out_clear();
  return b;
}

export function observe(x: Exports): Float64Array {
  return new Float64Array(x.memory.buffer, x.sim_observe(), OBS_LEN).slice();
}

export function pins(x: Exports): Float64Array {
  return new Float64Array(x.memory.buffer, x.sim_pins(), PINS_LEN).slice();
}

/** The totals of time in each state since the start, for the current estimate. */
export function activity(x: Exports): Float64Array {
  return new Float64Array(x.memory.buffer, x.sim_activity(), ACT_LEN).slice();
}

/** The table of the world's nodes (NODE_STRIDE numbers each). */
export function nodes(x: Exports): Float64Array {
  return new Float64Array(x.memory.buffer, x.sim_nodes(), NODES_LEN).slice();
}

/** The links between every two nodes, their count first (LINK_STRIDE numbers each). */
export function links(x: Exports): Float64Array {
  return new Float64Array(x.memory.buffer, x.sim_links(), LINKS_LEN).slice();
}

/** The page's BLE central: its state, connection and the app's last status (BLE_OBS_LEN numbers, B). */
export function ble(x: Exports): Float64Array {
  return new Float64Array(x.memory.buffer, x.sim_ble(), BLE_OBS_LEN).slice();
}

/** What every chip advertises (ADV entries). */
export function bleAdverts(x: Exports): Uint8Array {
  check(x, x.sim_ble_adverts(), "sim_ble_adverts");
  const b = outBytes(x);
  x.out_clear();
  return b;
}

/** The characteristics the central found (CHR entries). */
export function bleGatt(x: Exports): Uint8Array {
  check(x, x.sim_ble_gatt(), "sim_ble_gatt");
  const b = outBytes(x);
  x.out_clear();
  return b;
}
