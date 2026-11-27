import { API_VERSION, E, OBS_LEN, PINS_LEN, type Exports } from "./protocol.ts";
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

export function takeRecords(x: Exports): Batch {
  check(x, x.sim_records(), "sim_records");
  const b = parseBatch(outBytes(x));
  x.out_clear();
  return b;
}

export function observe(x: Exports): Float64Array {
  return new Float64Array(x.memory.buffer, x.sim_observe(), OBS_LEN).slice();
}

export function pins(x: Exports): Float64Array {
  return new Float64Array(x.memory.buffer, x.sim_pins(), PINS_LEN).slice();
}
