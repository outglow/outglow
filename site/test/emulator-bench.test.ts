// The speed of the emulator page: the choice of cpi, the speed said honestly,
// what ?bench runs, the browser of a user agent, and the benchmark on a fake
// module whose speed is known.
import { describe, expect, test } from "vitest";

import { BENCH_MS, PHASES, runBench } from "../src/emulator/bench/bench";
import { benchRuns, browserOf, report } from "../src/emulator/bench/options";
import { CpiPolicy, LOW_FOR_MS, nextCpi } from "../src/emulator/bench/policy";
import { paceOf } from "../src/emulator/bench/speed";
import { DEFAULT_STATE } from "../src/emulator/catalog";
import { API_VERSION, BUF_HEAD_LEN, E, O, OBS_LEN, type Exports } from "../src/emulator/protocol";
import type { Clock } from "../src/emulator/runner";

describe("the choice of cpi", () => {
  const run = (p: CpiPolicy, from: number, to: number, capacity: number, extra: { ble?: boolean; running?: boolean; cpi?: number } = {}) => {
    let offer: number | null = null;
    for (let t = from; t <= to; t += 100) offer = p.observe({ now: t, capacity, cpi: extra.cpi ?? 3, running: extra.running ?? true, ble: extra.ble ?? false });
    return offer;
  };

  test("the page starts at cpi 3", () => {
    expect(DEFAULT_STATE.cpi).toBe(3);
  });

  test("a capacity of ×0.9 for 5 s offers the next cpi, not before", () => {
    const p = new CpiPolicy();
    expect(run(p, 0, LOW_FOR_MS - 100, 0.9)).toBeNull();
    expect(run(p, LOW_FOR_MS, LOW_FOR_MS, 0.9)).toBe(12);
    expect(run(new CpiPolicy(), 0, LOW_FOR_MS, 0.9, { cpi: 12 })).toBe(24);
    expect(run(new CpiPolicy(), 0, LOW_FOR_MS, 0.9, { cpi: 24 })).toBeNull();
    expect([nextCpi(3), nextCpi(12), nextCpi(24)]).toEqual([12, 24, null]);
  });

  test("with Bluetooth active nothing is offered", () => {
    expect(run(new CpiPolicy(), 0, 3 * LOW_FOR_MS, 0.9, { ble: true })).toBeNull();
  });

  test("enough capacity, a pause or a hidden tab breaks the stretch", () => {
    const p = new CpiPolicy();
    expect(run(p, 0, 4000, 0.9)).toBeNull();
    expect(run(p, 4100, 4100, 1.3)).toBeNull();
    expect(run(p, 4200, 9000, 0.9)).toBeNull();
    expect(run(p, 9100, 9200, 0.9)).toBe(12);
    const q = new CpiPolicy();
    expect(run(q, 0, 4000, 0.9)).toBeNull();
    expect(run(q, 4100, 4100, 0.9, { running: false })).toBeNull();
    expect(run(q, 4200, 9000, 0.9)).toBeNull();
    const r = new CpiPolicy();
    expect(run(r, 0, 10_000, 0)).toBeNull();
  });
});

describe("the speed said honestly", () => {
  test("under ×1.00 it is slower than real time, unless a slower speed was chosen and reached", () => {
    expect(paceOf(1.0, 1, true)).toBe("real");
    expect(paceOf(0.99, 1, true)).toBe("real");
    expect(paceOf(0.9, 1, true)).toBe("slow");
    expect(paceOf(0.9, 0, true)).toBe("slow");
    expect(paceOf(3.2, 4, true)).toBe("real");
    expect(paceOf(0.25, 0.25, true)).toBe("chosen");
    expect(paceOf(0.2, 0.25, true)).toBe("slow");
    expect(paceOf(0, 1, true)).toBe("unknown");
    expect(paceOf(0.5, 1, false)).toBe("unknown");
  });
});

describe("?bench", () => {
  test("every cpi of the page with the idle loop skipped and emulated, or what the address narrows it to", () => {
    expect(benchRuns("")).toBeNull();
    expect(benchRuns("?cpi=3")).toBeNull();
    expect(benchRuns("?bench")).toEqual([3, 12, 24].map((cpi) => ({ cpi, idleSkip: true })).concat([3, 12, 24].map((cpi) => ({ cpi, idleSkip: false }))));
    expect(benchRuns("?bench&cpi=24,3,7,24&idle=1")).toEqual([{ cpi: 24, idleSkip: true }, { cpi: 3, idleSkip: true }]);
    expect(benchRuns("?bench=1&idle=0&cpi=x")?.length).toBe(3);
  });

  test("the browser of a user agent", () => {
    const ua = {
      chrome: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.7444.162 Safari/537.36",
      headless: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/142.0.7444.162 Safari/537.36",
      firefox: "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0",
      safari: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.6 Safari/605.1.15",
      iphone: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_6 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.6 Mobile/15E148 Safari/604.1",
      android: "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Mobile Safari/537.36",
      edge: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36 Edg/142.0.0.0",
      crios: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_6 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/142.0 Mobile/15E148 Safari/604.1",
    };
    expect(browserOf(ua.chrome)).toEqual({ name: "Chrome", version: "142.0.7444.162" });
    expect(browserOf(ua.headless)).toEqual({ name: "Chrome (headless)", version: "142.0.7444.162" });
    expect(browserOf(ua.firefox)).toEqual({ name: "Firefox", version: "140.0" });
    expect(browserOf(ua.safari)).toEqual({ name: "Safari", version: "18.6" });
    expect(browserOf(ua.iphone)).toEqual({ name: "Safari", version: "18.6" });
    expect(browserOf(ua.android)).toEqual({ name: "Chrome", version: "142.0.0.0" });
    expect(browserOf(ua.edge)).toEqual({ name: "Edge", version: "142.0.0.0" });
    expect(browserOf(ua.crios)).toEqual({ name: "Chrome", version: "142.0" });
    expect(browserOf("Node.js/22.23.4 V8/12.4")).toEqual({ name: "Node.js", version: "22.23.4" });
    expect(browserOf("curl/8")).toEqual({ name: "unknown", version: "" });
  });
});

class FakeClock implements Clock {
  t = 0;
  now(): number {
    return this.t;
  }
}

// A module that runs `cap` times faster than the clock, joins `joinAfter` ms
// after the coordinator appears, and counts nothing else.
function fakeModule(clock: FakeClock, cap: number, joinAfter: number): Exports & { calls: unknown[][] } {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const obsAt = 1024;
  const outAt = 4096;
  let now = 0;
  let coordAt: number | null = null;
  const calls: unknown[][] = [];
  return {
    memory,
    calls,
    api_version: () => API_VERSION,
    image_buf: () => 8192,
    elf_buf: () => 8192,
    arg_buf: () => 8192,
    sim_new: (...a: number[]) => {
      calls.push(["sim_new", ...a]);
      return E.ok;
    },
    sim_run: (ms: number) => {
      now += ms;
      clock.t += ms / cap;
      return E.ok;
    },
    sim_now: () => now,
    sim_coordinator: (present: number) => {
      calls.push(["sim_coordinator", present, now]);
      coordAt = now;
      return E.ok;
    },
    sim_permit: () => E.ok,
    sim_zcl: () => E.ok,
    sim_zcl_ex: () => E.ok,
    sim_power: () => E.ok,
    sim_reset: () => E.ok,
    sim_factory_reset: () => E.ok,
    sim_erase_nv: () => E.ok,
    sim_add: () => E.ok,
    sim_remove: () => E.ok,
    sim_place: () => E.ok,
    sim_walls: () => E.ok,
    sim_seed: () => E.ok,
    sim_select: () => E.ok,
    sim_mac: () => E.ok,
    sim_nodes: () => 24576,
    sim_links: () => 28672,
    sim_ble: () => 40960,
    sim_ble_adverts: () => E.ok,
    sim_ble_gatt: () => E.ok,
    sim_ble_connect: () => E.ok,
    sim_ble_disconnect: () => E.ok,
    sim_ble_command: () => E.ok,
    sim_ble_read: () => E.ok,
    sim_ble_write: () => E.ok,
    sim_counter_at: () => E.ok,
    sim_zdo: () => E.ok,
    sim_ring: () => E.ok,
    sim_fwlog: () => E.ok,
    sim_pcap: () => E.ok,
    sim_records: () => {
      const v = new DataView(memory.buffer, outAt, BUF_HEAD_LEN);
      for (let i = 0; i < 12; i += 4) v.setUint32(i, 0, true);
      v.setUint32(12, BUF_HEAD_LEN, true);
      return E.ok;
    },
    sim_observe: () => {
      const o = new Float64Array(memory.buffer, obsAt, OBS_LEN);
      o[O.now] = now;
      o[O.joined] = coordAt !== null && now >= coordAt + joinAfter ? 1 : 0;
      return obsAt;
    },
    sim_log: () => 0,
    sim_pins: () => 16384,
    sim_activity: () => 20480,
    sim_pin_hold: () => E.ok,
    out_ptr: () => outAt,
    out_len: () => BUF_HEAD_LEN,
    out_clear: () => {},
    regs_ptr: () => 0,
    sram_ptr: () => 0,
  };
}

describe("the benchmark", () => {
  test("30 s of emulation in its four phases, the coordinator after the scan, each at the module's speed", () => {
    const clock = new FakeClock();
    const x = fakeModule(clock, 8, 3000);
    const seen: string[] = [];
    const r = runBench(x, { image: new Uint8Array(4), shift: 0x6a000, idle: [0x100, 0x120] }, { cpi: 24, idleSkip: true }, clock, (p) => seen.push(p));
    expect(seen).toEqual([...PHASES]);
    expect(r.phases.map((p) => p.phase)).toEqual([...PHASES]);
    for (const p of r.phases) expect(p.speed).toBeCloseTo(8, 1);
    expect(r.speed).toBeCloseTo(8, 1);
    expect(r.emulatedMs).toBeGreaterThanOrEqual(BENCH_MS);
    expect(x.calls[0]).toEqual(["sim_new", 24, 11, 0, 0, 0x6a000, 0x100, 0x120]);
    const coord = x.calls.find((c) => c[0] === "sim_coordinator")!;
    expect(coord[1]).toBe(1);
    expect(coord[2] as number).toBeGreaterThanOrEqual(5000);
    expect(r.joinedAtMs! - (coord[2] as number)).toBeGreaterThan(2999);
    expect(r.joinedAtMs! - (coord[2] as number)).toBeLessThan(3500);
    const json = report({ runs: [r], userAgent: "Node.js/22.0.0", hardwareConcurrency: 4, image: { board: "B-1.00", sha256: "ab", source_commit: null }, date: new Date(0) }) as { runs: { phases: Record<string, unknown>; idle: string }[]; browser: unknown };
    expect(Object.keys(json.runs[0]!.phases)).toEqual([...PHASES]);
    expect(json.runs[0]!.idle).toBe("skipped");
    expect(json.browser).toEqual({ name: "Node.js", version: "22.0.0" });
  });

  test("without the idle loop skipped the range is not passed", () => {
    const clock = new FakeClock();
    const x = fakeModule(clock, 3, 1000);
    runBench(x, { image: new Uint8Array(4), shift: 0x6a000, idle: [0x100, 0x120] }, { cpi: 3, idleSkip: false }, clock);
    expect(x.calls[0]).toEqual(["sim_new", 3, 11, 0, 0, 0x6a000, 0, 0]);
  });
});
