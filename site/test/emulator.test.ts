// The emulator page: in the menu and the build, the list of images and the
// state in the address, and the worker's loop driven by a fake module.
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, test } from "vitest";

import { parseCatalog, readState, titleOf, writeState } from "../src/emulator/catalog";
import { ADDR, API_VERSION, BUF_HEAD_LEN, E, O, OBS_LEN, type Exports, type FromWorker } from "../src/emulator/protocol";
import { Runner, type Clock } from "../src/emulator/runner";

const site = join(dirname(fileURLToPath(import.meta.url)), "..");
const read = (path: string) => readFileSync(join(site, path), "utf8");
const PAGES = ["index.html", "why.html", "bulbs.html", "sensing.html", "install.html", "home-assistant.html", "flasher/index.html", "console/index.html", "emulator.html"];

describe("emulator.html", () => {
  test("every page's menu links to it once under Tools, and only it is marked as the current page", () => {
    for (const path of PAGES) {
      const prefix = path.includes("/") ? "../" : "";
      const html = read(path);
      const links = [...html.matchAll(/<a href="([^"]*emulator\.html)"( aria-current="page")?>Emulator<\/a>/g)];
      expect(links.map((m) => m[1]), path).toEqual([`${prefix}emulator.html`]);
      expect(Boolean(links[0]![2]), path).toBe(path === "emulator.html");
      const tools = html.match(/<summary>Tools<\/summary>([\s\S]*?)<\/details>/)![1]!;
      expect(tools, path).toContain(`${prefix}emulator.html`);
    }
  });

  test("is an input of the build, its worker an ES module, and the spike is gone", () => {
    const cfg = read("vite.config.ts");
    expect(cfg).toMatch(/emulator: resolve\(import\.meta\.dirname, "emulator\.html"\)/);
    expect(cfg).toMatch(/worker: \{ format: "es" \}/);
    expect(() => read("emulator-spike.html")).toThrow();
  });

  test("says that a file of the user's stays in the browser, and loads nothing from another site", () => {
    const html = read("emulator.html");
    expect(html).toMatch(/stays in this browser/);
    for (const m of html.matchAll(/(?:src|href)="([^"]+)"/g)) {
      expect(m[1]!.startsWith("http") ? m[1] : "", m[1]).toMatch(/^(|https:\/\/github\.com\/outglow\/outglow)$/);
    }
  });
});

describe("the list of images", () => {
  const image = { id: "LILYGO_T_ZigBee-1.00", board: "LILYGO_T_ZigBee-1.00", kind: "outglow-dimm", variant: ["ble", "sense"], bin: "images/a.bin", manifest: "images/a.emu.json", size: 4, sha256: "ab" };

  test("is read with its default, and entries that point off the site are dropped", () => {
    const c = parseCatalog({
      schema: 1,
      module: "webemu.wasm",
      default: "LILYGO_T_ZigBee-1.00",
      images: [image, { ...image, id: "x", bin: "https://evil.example/x.bin" }, { ...image, id: "y", manifest: "../../y.json" }, { ...image, id: "bad id" }, 7],
    });
    expect(c.images.map((i) => i.id)).toEqual(["LILYGO_T_ZigBee-1.00"]);
    expect(c.default).toBe("LILYGO_T_ZigBee-1.00");
    expect(c.module).toBe("webemu.wasm");
    expect(parseCatalog({ schema: 1, module: "//x/y.wasm", default: "nope", images: [image] })).toMatchObject({ module: "webemu.wasm", default: image.id });
    expect(parseCatalog({ schema: 1, images: [] }).default).toBeNull();
  });

  test("of another schema is refused", () => {
    expect(() => parseCatalog({ schema: 2, images: [] })).toThrow(/schema 2/);
    expect(() => parseCatalog(null)).toThrow();
    expect(() => parseCatalog({ schema: 1 })).toThrow(/no images/);
  });

  test("names the development board and the bulbs in words", () => {
    expect(titleOf(image)).toBe("LILYGO T-Zigbee development board");
    expect(titleOf({ ...image, variant: ["sense", "trace"] })).toBe("LILYGO T-Zigbee development board (no Bluetooth, trace build with the firmware log)");
    expect(titleOf({ board: "ESMLFzm_w6_TW-4.63", kind: "outglow-tw", variant: ["ble", "sense"] })).toBe("ESMLFzm_w6_TW-4.63, tunable white");
  });

  test("names the sensor image a battery sensor, without the bulbs' Bluetooth and sensing", () => {
    expect(titleOf({ ...image, variant: ["sensor"] })).toBe("LILYGO T-Zigbee: battery sensor");
    expect(titleOf({ ...image, variant: ["sensor", "trace"] })).toBe("LILYGO T-Zigbee: battery sensor (trace build with the firmware log)");
  });
});

describe("the state in the address", () => {
  test("carries the image, cpi, speed and network, and only what differs from the defaults", () => {
    expect(readState("?image=LILYGO_T_ZigBee-1.00&cpi=12&speed=4")).toEqual({ image: "LILYGO_T_ZigBee-1.00", cpi: 12, speed: 4, net: null });
    expect(readState("")).toEqual({ image: null, cpi: 3, speed: 1, net: null });
    expect(readState("?speed=0")).toMatchObject({ speed: 0 });
    expect(readState("?speed=100")).toMatchObject({ speed: 100 });
    expect(readState("?speed=10")).toMatchObject({ speed: 10 });
    expect(readState("?net=house")).toMatchObject({ net: "house" });
    expect(readState("?net=one")).toMatchObject({ net: null });
    expect(readState("?image=../x&cpi=7&speed=3&net=../a")).toEqual({ image: null, cpi: 3, speed: 1, net: null });
    expect(writeState({ image: null, cpi: 3, speed: 1, net: null })).toBe("");
    expect(writeState({ image: "A-1.00", cpi: 24, speed: 0.25, net: "chain" })).toBe("?image=A-1.00&cpi=24&speed=0.25&net=chain");
    for (const s of [{ image: "A-1.00", cpi: 12, speed: 0, net: null }, { image: null, cpi: 3, speed: 4, net: "sensor" }]) expect(readState(writeState(s))).toEqual(s);
  });
});

class FakeClock implements Clock {
  t = 0;
  now(): number {
    return this.t;
  }
}

// A module that emulates time by the clock: each sim_run of ms costs ms/cap
// of wall time.
function fakeModule(clock: FakeClock, cap: number): Exports & { runs: number[]; zcl: [number, number, number[], ...number[]][]; holds: [number, number][]; power: string[]; fail: boolean } {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const obsAt = 1024;
  const outAt = 4096;
  let now = 0;
  let outLen = 0;
  const runs: number[] = [];
  const zcl: [number, number, number[], ...number[]][] = [];
  const x = {
    memory,
    runs,
    zcl,
    holds: [] as [number, number][],
    power: [] as string[],
    fail: false,
    api_version: () => API_VERSION,
    image_buf: () => 8192,
    elf_buf: () => 8192,
    arg_buf: () => 8192,
    sim_new: () => E.ok,
    sim_run: (ms: number) => {
      if (x.fail) {
        const msg = new TextEncoder().encode("the CPU ran into 0xffffffff");
        new Uint8Array(memory.buffer, outAt).set(msg);
        outLen = msg.length;
        return E.stopped;
      }
      runs.push(ms);
      now += ms;
      clock.t += ms / cap;
      return E.ok;
    },
    sim_now: () => now,
    sim_coordinator: () => E.ok,
    sim_permit: () => E.ok,
    sim_zcl: (cluster: number, cmd: number) => {
      zcl.push([cluster, cmd, [...new Uint8Array(memory.buffer, 8192, 3)]]);
      return E.ok;
    },
    sim_zcl_ex: (ep: number, mode: number, dst: number, cluster: number, cmd: number, mfg: number, general: number) => {
      zcl.push([cluster, cmd, [...new Uint8Array(memory.buffer, 8192, 3)], ep, mode, dst, mfg, general]);
      return E.ok;
    },
    sim_zdo: (cluster: number) => {
      zcl.push([cluster, -1, [...new Uint8Array(memory.buffer, 8192, 3)]]);
      return E.ok;
    },
    sim_ring: () => E.ok,
    sim_fwlog: () => E.ok,
    sim_pcap: () => {
      new Uint8Array(memory.buffer, outAt, 24).set([0xd4, 0xc3, 0xb2, 0xa1, 2, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 195, 0, 0, 0]);
      outLen = 24;
      return E.ok;
    },
    sim_records: () => {
      const v = new DataView(memory.buffer, outAt, BUF_HEAD_LEN);
      v.setUint32(0, 0, true);
      v.setUint32(4, 0, true);
      v.setUint32(8, 0, true);
      v.setUint32(12, BUF_HEAD_LEN, true);
      outLen = BUF_HEAD_LEN;
      return E.ok;
    },
    sim_observe: () => {
      new Float64Array(memory.buffer, obsAt, OBS_LEN)[O.now] = now;
      return obsAt;
    },
    sim_log: () => 0,
    sim_pins: () => 16384,
    sim_activity: () => 20480,
    sim_pin_hold: (pin: number, level: number) => {
      x.holds.push([pin, level]);
      return pin < 32 ? E.ok : E.arg;
    },
    sim_power: (on: number) => {
      x.power.push(`power ${on}`);
      return E.ok;
    },
    sim_reset: () => {
      x.power.push("reset");
      const msg = new TextEncoder().encode("the chip has no power: RESETB does nothing");
      new Uint8Array(memory.buffer, outAt).set(msg);
      outLen = msg.length;
      return E.off;
    },
    sim_factory_reset: () => {
      x.power.push("factory");
      return E.ok;
    },
    sim_erase_nv: () => {
      x.power.push("erase");
      return E.ok;
    },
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
    sim_ble_adverts: () => {
      outLen = 0;
      return E.ok;
    },
    sim_ble_gatt: () => {
      outLen = 0;
      return E.ok;
    },
    sim_ble_connect: () => E.ok,
    sim_ble_disconnect: () => E.ok,
    sim_ble_command: () => E.ok,
    sim_ble_read: () => E.ok,
    sim_ble_write: () => E.ok,
    sim_counter_at: () => E.ok,
    out_ptr: () => outAt,
    out_len: () => outLen,
    out_clear: () => {
      outLen = 0;
    },
    regs_ptr: () => 0,
    sram_ptr: () => 0,
  };
  return x;
}

describe("the worker's loop", () => {
  function rig(cap = 8) {
    const clock = new FakeClock();
    const x = fakeModule(clock, cap);
    const posted: FromWorker[] = [];
    const r = new Runner(x, (m) => posted.push(m), clock);
    const states = () => posted.filter((m): m is Extract<FromWorker, { type: "state" }> => m.type === "state");
    return { clock, x, r, posted, states };
  }

  test("keeps emulated time with the wall clock at real time and measures speed and capacity", () => {
    const { clock, x, r, states } = rig(8);
    for (let i = 0; i < 400; i++) {
      r.step();
      clock.t += 4;
    }
    expect(x.sim_now()).toBeGreaterThan(clock.t - 30);
    expect(x.sim_now()).toBeLessThanOrEqual(clock.t);
    expect(r.rate).toBeCloseTo(1, 1);
    expect(r.capacity).toBeCloseTo(8, 0);
    expect(states().length).toBeGreaterThan(10);
    expect(states().at(-1)!.obs[O.now]).toBeGreaterThan(x.sim_now() - 20);
  });

  test("a hidden tab or a pause stops emulated time, and it resumes without catching up", () => {
    const { clock, x, r } = rig(8);
    for (let i = 0; i < 100; i++, clock.t += 4) r.step();
    const before = x.sim_now();
    r.handle({ type: "hidden", hidden: true });
    for (let i = 0; i < 100; i++, clock.t += 50) r.step();
    expect(x.sim_now()).toBe(before);
    r.handle({ type: "hidden", hidden: false });
    for (let i = 0; i < 25; i++, clock.t += 4) r.step();
    expect(x.sim_now() - before).toBeLessThan(25 * 4 + 20);
    expect(x.runs.every((ms) => ms <= 5)).toBe(true);
    r.handle({ type: "pause", paused: true });
    const paused = x.sim_now();
    for (let i = 0; i < 50; i++, clock.t += 20) r.step();
    expect(x.sim_now()).toBe(paused);
  });

  test("a module too slow for real time runs as fast as it can and says so", () => {
    const { clock, x, r } = rig(0.5);
    for (let i = 0; i < 300; i++) {
      r.step();
      clock.t += 1;
    }
    expect(r.rate).toBeGreaterThan(0.4);
    expect(r.rate).toBeLessThan(0.55);
    expect(x.sim_now()).toBeLessThan(clock.t * 0.6);
  });

  test("passes commands to the module and stops with the module's message", () => {
    const { clock, x, r, posted } = rig(8);
    r.handle({ type: "zcl", cluster: 8, cmd: 4, payload: [64, 5, 0] });
    r.handle({ type: "zcl", cluster: 6, cmd: 1, payload: [], group: 0x0102 });
    r.handle({ type: "zcl", cluster: 0x0300, cmd: 0, payload: [7, 0], ep: 2, mfg: 0x1141, general: true });
    r.handle({ type: "zdo", cluster: 0x0005, payload: [0x21, 0x7a] });
    expect(x.zcl).toEqual([
      [8, 4, [64, 5, 0], 1, ADDR.device, 0, -1, 0],
      [6, 1, [64, 5, 0], 1, ADDR.group, 0x0102, -1, 0],
      [0x0300, 0, [7, 0, 0], 2, ADDR.device, 0, 0x1141, 1],
      [0x0005, -1, [0x21, 0x7a, 0]],
    ]);
    r.handle({ type: "pcap" });
    const pcap = posted.find((m): m is Extract<FromWorker, { type: "pcap" }> => m.type === "pcap")!;
    expect([...pcap.bytes.subarray(20, 24)]).toEqual([195, 0, 0, 0]);
    expect(pcap.bytes.length).toBe(24);
    r.handle({ type: "hold", pin: 31, level: 0 });
    r.handle({ type: "hold", pin: 31, level: -1 });
    expect(x.holds).toEqual([[31, 0], [31, -1]]);
    const before = posted.length;
    for (const m of [{ type: "power", on: false }, { type: "reset" }, { type: "power", on: true }, { type: "factoryReset" }, { type: "eraseNv" }] as const) r.handle(m);
    expect(x.power).toEqual(["power 0", "reset", "power 1", "factory", "erase"]);
    expect(posted.length - before).toBe(5);
    const said = posted.slice(before).flatMap((m) => (m.type === "state" ? m.notes.map((l) => l.text) : []));
    expect(said).toEqual(["the chip has no power: RESETB does nothing"]);
    r.handle({ type: "speed", value: 0 });
    expect(r.step()).toBe("behind");
    clock.t += 1;
    x.fail = true;
    expect(r.step()).toBe("stopped");
    expect(r.step()).toBe("stopped");
    expect(posted.at(-1)).toEqual({ type: "error", text: "the emulation stopped (stopped): the CPU ran into 0xffffffff" });
  });
});
