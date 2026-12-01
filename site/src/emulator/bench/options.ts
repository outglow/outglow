// What the page's ?bench mode runs (every cpi of the page, with the idle loop
// skipped and emulated in full, or what ?cpi=3,24 and ?idle=1 narrow it to;
// ?ble=1 runs those at cpi 3, the only one BLE stands, with the app's central),
// the browser a user agent names, and the JSON a run hands over to copy.
import { CPIS } from "../catalog.ts";
import { BLE } from "../protocol.ts";
import { BENCH_MS, BLE_HELD_MS, WARM_UP_MS, type BenchRun, type RunResult } from "./bench.ts";

export const REPORT_SCHEMA = 1;

export function benchRuns(search: string): BenchRun[] | null {
  const q = new URLSearchParams(search);
  if (!q.has("bench")) return null;
  const listed = (q.get("cpi") ?? "")
    .split(",")
    .map(Number)
    .filter((c) => (CPIS as readonly number[]).includes(c));
  const cpis = listed.length ? [...new Set(listed)] : [...CPIS];
  const idle = q.get("idle");
  const skips = idle === "1" ? [true] : idle === "0" ? [false] : [true, false];
  if (q.get("ble") === "1") return skips.flatMap((idleSkip) => cpis.filter((cpi) => cpi <= BLE.cpiMax).map((cpi) => ({ cpi, idleSkip, ble: true })));
  return skips.flatMap((idleSkip) => cpis.map((cpi) => ({ cpi, idleSkip })));
}

export interface Browser {
  name: string;
  version: string;
}

// The browser of a user agent string, most specific first: Edge and Opera
// say Chrome too, Chrome says Safari, and Safari's own version is Version/.
export function browserOf(ua: string): Browser {
  const rules: [string, RegExp][] = [
    ["Firefox", /\bFirefox\/([\d.]+)/],
    ["Edge", /\bEdg(?:e|A|iOS)?\/([\d.]+)/],
    ["Opera", /\bOPR\/([\d.]+)/],
    ["Samsung Internet", /\bSamsungBrowser\/([\d.]+)/],
    ["Chrome (headless)", /\bHeadlessChrome\/([\d.]+)/],
    ["Chrome", /\b(?:Chrome|CriOS)\/([\d.]+)/],
    ["Firefox", /\bFxiOS\/([\d.]+)/],
    ["Safari", /\bVersion\/([\d.]+).*\bSafari\//],
    ["Node.js", /\bNode\.js\/([\d.]+)/],
  ];
  for (const [name, re] of rules) {
    const m = re.exec(ua);
    if (m?.[1]) return { name, version: m[1] };
  }
  return { name: "unknown", version: "" };
}

export interface ReportInput {
  runs: RunResult[];
  userAgent: string;
  hardwareConcurrency: number | null;
  device?: string | null;
  deviceMemory?: number | null;
  image: { id?: string; board: string; sha256: string; source_commit: string | null };
  date: Date;
}

export function report(r: ReportInput): object {
  return {
    schema: REPORT_SCHEMA,
    date: r.date.toISOString(),
    browser: browserOf(r.userAgent),
    userAgent: r.userAgent,
    hardwareConcurrency: r.hardwareConcurrency,
    deviceMemory: r.deviceMemory ?? null,
    device: r.device ?? null,
    image: r.image,
    scenario: {
      emulatedMs: BENCH_MS,
      warmUpMs: WARM_UP_MS,
      phases: "boot 0-1 s and scan to 5 s alone, join from 5 s with a coordinator, idle to 30 s",
      ...(r.runs.some((x) => x.ble) ? { ble: `then with BLE: connect (until the app logged in), ble (the connection held ${BLE_HELD_MS / 1000} s, a status request every second)` } : {}),
    },
    runs: r.runs.map((x) => ({
      cpi: x.cpi,
      idle: x.idleSkip ? "skipped" : "emulated",
      ...(x.ble ? { ble: true, bleReadyAtMs: x.bleReadyAtMs ?? null } : {}),
      speed: x.speed,
      joinedAtMs: x.joinedAtMs,
      phases: Object.fromEntries(x.phases.map((p) => [p.phase, { speed: p.speed, emulatedMs: p.emulatedMs, wallMs: p.wallMs }])),
    })),
  };
}
