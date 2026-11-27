// The emulator page in headless Chrome, over the DevTools protocol on a pipe
// (no driver, no download): the built site (npm run build, after cargo xtask
// web --site) answered from dist/ under its base, then
//   - the default image starts by itself and joins within 10 s of wall time,
//     with no error in the console;
//   - a hidden tab stops emulated time, and the speed is back to real time,
//     without a jump, once it is visible again;
//   - a .bin opened from the disk, with neither manifest nor ELF, starts and
//     joins;
//   - the colour bulb EGLO_ZM_RGB_TW-4.60 and the tunable white one (when
//     built) are drawn as a globe and a filament with their channels, lit;
// and, with --shots DIR, screenshots in the light and the dark theme and at
// phone width. CHROME names the browser (default google-chrome, chromium).
//
//   node test-browser/emulator.mjs [--shots DIR] [--bin PATH]
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { extname, join, resolve } from "node:path";

const site = resolve(import.meta.dirname, "..");
const dist = join(site, "dist");
const base = (process.env.OUTGLOW_BASE ?? "/outglow/").replace(/\/?$/, "/");
const args = process.argv.slice(2);
const opt = (name) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const shots = opt("--shots");
const ownBin = resolve(opt("--bin") ?? join(site, "..", "target/tc32/bulb-tc32.bin"));

const ORIGIN = "http://localhost:8123";
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".json": "application/json", ".wasm": "application/wasm", ".svg": "image/svg+xml", ".bin": "application/octet-stream", ".webp": "image/webp", ".png": "image/png" };

// Chrome here may refuse connections even to a local port, so the page's
// requests never reach the network: the browser hands each one over (Fetch
// domain) and the script answers it from dist/.
function answer(url) {
  const u = new URL(url);
  if (u.origin !== ORIGIN || !u.pathname.startsWith(base)) return { status: 404, body: Buffer.alloc(0), type: "text/plain" };
  let file = join(dist, decodeURIComponent(u.pathname.slice(base.length)));
  if (!file.startsWith(dist)) return { status: 403, body: Buffer.alloc(0), type: "text/plain" };
  if (existsSync(file) && statSync(file).isDirectory()) file = join(file, "index.html");
  if (!existsSync(file)) return { status: 404, body: Buffer.alloc(0), type: "text/plain" };
  return { status: 200, body: readFileSync(file), type: TYPES[extname(file)] ?? "application/octet-stream" };
}

function chrome() {
  const exe = process.env.CHROME ?? ["/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser"].find(existsSync) ?? "google-chrome";
  const profile = mkdtempSync(join(tmpdir(), "emu-chrome-"));
  const p = spawn(exe, ["--headless=new", "--remote-debugging-pipe", `--user-data-dir=${profile}`, "--no-first-run", "--no-default-browser-check", "--disable-gpu", "--no-sandbox", "--no-proxy-server", "--window-size=1280,900", "about:blank"], {
    stdio: ["ignore", "ignore", "ignore", "pipe", "pipe"],
  });
  const out = p.stdio[3];
  const inp = p.stdio[4];
  let id = 0;
  const waiting = new Map();
  const listeners = [];
  let buf = "";
  inp.on("data", (d) => {
    buf += d.toString();
    let at;
    while ((at = buf.indexOf("\0")) >= 0) {
      const m = JSON.parse(buf.slice(0, at));
      buf = buf.slice(at + 1);
      if (m.id && waiting.has(m.id)) {
        const w = waiting.get(m.id);
        waiting.delete(m.id);
        m.error ? w.no(new Error(`${w.method}: ${m.error.message}`)) : w.ok(m.result);
      } else for (const l of listeners) l(m);
    }
  });
  const send = (method, params = {}, sessionId) =>
    new Promise((ok, no) => {
      const m = { id: ++id, method, params };
      if (sessionId) m.sessionId = sessionId;
      waiting.set(m.id, { ok, no, method });
      out.write(`${JSON.stringify(m)}\0`);
    });
  const close = async () => {
    const gone = new Promise((ok) => p.once("exit", ok));
    p.kill();
    await gone;
    rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  };
  listeners.push((m) => {
    if (m.method !== "Fetch.requestPaused" || m.sessionId) return;
    const r = answer(m.params.request.url);
    send("Fetch.fulfillRequest", {
      requestId: m.params.requestId,
      responseCode: r.status,
      responseHeaders: [{ name: "content-type", value: r.type }, { name: "cache-control", value: "no-store" }],
      body: r.body.toString("base64"),
    }).catch(() => {});
  });
  return { send, on: (f) => listeners.push(f), close, ready: send("Fetch.enable", { patterns: [{ urlPattern: `${ORIGIN}/*` }] }) };
}

const wait = (ms) => new Promise((ok) => setTimeout(ok, ms));

async function page(b, url) {
  const { targetId } = await b.send("Target.createTarget", { url: "about:blank" });
  const { sessionId } = await b.send("Target.attachToTarget", { targetId, flatten: true });
  const s = (method, params) => b.send(method, params, sessionId);
  const errors = [];
  b.on((m) => {
    if (m.sessionId !== sessionId) return;
    if (m.method === "Runtime.exceptionThrown") errors.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
    if (m.method === "Runtime.consoleAPICalled" && m.params.type === "error") errors.push(m.params.args.map((a) => a.value ?? a.description).join(" "));
    if (m.method === "Log.entryAdded" && m.params.entry.level === "error") errors.push(`${m.params.entry.text} ${m.params.entry.url ?? ""}`);
  });
  await s("Runtime.enable");
  await s("Log.enable");
  await s("Page.enable");
  await s("DOM.enable");
  await s("Page.navigate", { url });
  const evaluate = async (expr) => {
    const r = await s("Runtime.evaluate", { expression: expr, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) throw new Error(`${expr}: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
    return r.result.value;
  };
  const until = async (what, expr, ms) => {
    const t0 = Date.now();
    for (;;) {
      const v = await evaluate(expr).catch(() => undefined);
      if (v) return (Date.now() - t0) / 1000;
      if (Date.now() - t0 > ms) throw new Error(`${what}: not within ${ms / 1000} s (${await evaluate("location.href + ' | ' + document.getElementById('where')?.textContent + ' | ' + document.getElementById('error')?.textContent").catch((e) => String(e))}; console: ${errors.join(" | ")})`);
      await wait(100);
    }
  };
  return { s, targetId, evaluate, until, errors };
}

const now = "Number(document.getElementById('stats').dataset.now ?? NaN)";
const joined = "document.getElementById('st-network').textContent.startsWith('joined')";

let failed = 0;
function check(name, ok, detail = "") {
  console.log(`${ok ? "ok" : "FAIL"} - ${name}${detail ? `: ${detail}` : ""}`);
  if (!ok) failed++;
}

async function screenshot(p, file, { width, height, scale, dark }) {
  await p.s("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: dark ? "dark" : "light" }] });
  await p.s("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: scale, mobile: width < 600 });
  await wait(1200);
  const h = await p.evaluate("Math.ceil(document.documentElement.scrollHeight)");
  const overflow = await p.evaluate("document.documentElement.scrollWidth - document.documentElement.clientWidth");
  const { data } = await p.s("Page.captureScreenshot", { format: "png", captureBeyondViewport: true, clip: { x: 0, y: 0, width, height: h, scale: 1 } });
  writeFileSync(file, Buffer.from(data, "base64"));
  for (const [sel, part] of [[".emu-view", "board"], [".emu-pins", "pins"]]) {
    const r = await p.evaluate(`(() => { const b = document.querySelector('${sel}').getBoundingClientRect(); return [b.x, b.y + scrollY, b.width, b.height]; })()`);
    const zoom = await p.s("Page.captureScreenshot", { format: "png", captureBeyondViewport: true, clip: { x: r[0], y: r[1], width: r[2], height: r[3], scale: width < 600 ? 1 : 2 } });
    writeFileSync(file.replace(/\.png$/, `-${part}.png`), Buffer.from(zoom.data, "base64"));
  }
  return overflow;
}

const origin = `${ORIGIN}${base}`;
const b = chrome();
await b.ready;
try {
  const p = await page(b, `${origin}emulator.html`);
  const t = await p.until("the default image joins", joined, 10_000);
  check("the default image starts by itself and joins within 10 s of wall time", t <= 10, `${t.toFixed(1)} s`);

  const led = (id) => `Number(document.querySelector('[data-tip="${id}"]')?.dataset.level ?? NaN)`;
  const cmd = (label) => p.evaluate(`[...document.querySelectorAll('#controls button')].find((b) => b.textContent === '${label}').click(), true`);
  const reds = [];
  const settle = async (ms) => {
    for (let t = 0; t < ms; t += 250) {
      reds.push(await p.evaluate(led("led-red")));
      await wait(250);
    }
  };
  await cmd("Off");
  await settle(2000);
  const off = await p.evaluate(led("led-green"));
  await cmd("On");
  await settle(2000);
  const on = await p.evaluate(led("led-green"));
  await p.evaluate("(() => { const l = document.getElementById('level'); l.value = '64'; l.dispatchEvent(new Event('change')); return true; })()");
  await settle(2500);
  const low = await p.evaluate(led("led-green"));
  check("the green LED (PA0) follows Off, On and level 64", off <= 0.05 && on >= 0.9 && low >= 0.05 && low <= 0.08, `off ${off}, on ${on}, level 64 ${low}`);
  check("the red LED (PD4) never lights, and says it is unused by Outglow", reds.every((v) => v === 0) && (await p.evaluate("document.querySelector('.unused-note')?.textContent")) === "unused by Outglow", `${reds.length} readings, max ${Math.max(...reds)}`);
  await p.evaluate("document.querySelector('[data-tip=\"led-green\"]').dispatchEvent(new MouseEvent('click', { bubbles: true })), true");
  const tipText = await p.evaluate("document.querySelector('.board-tip').hidden ? '' : document.querySelector('.board-tip').textContent");
  check("a tap on the green LED tells its pin, net and source", /PA0 \(PWM0_N\) through 1 k/.test(tipText) && /\[E\]/.test(tipText), tipText);
  await p.evaluate("document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })), true");
  await p.evaluate("document.querySelector('.pin-row[data-pin=\"PA0\"]').dispatchEvent(new PointerEvent('pointerenter')), true");
  const lit = await p.evaluate("document.querySelector('[data-tip=\"led-green\"]').classList.contains('hl')");
  await p.evaluate("document.querySelector('.pin-row[data-pin=\"PA0\"]').dispatchEvent(new PointerEvent('pointerleave')), true");
  await p.evaluate("document.querySelector('[data-tip=\"led-red\"]').dispatchEvent(new PointerEvent('pointerover', { bubbles: true, pointerType: 'mouse' })), true");
  const row = await p.evaluate("document.querySelector('.pin-row[data-pin=\"PD4\"]').classList.contains('hl')");
  await p.evaluate("document.querySelector('.board-stage').dispatchEvent(new PointerEvent('pointerleave')), true");
  const words = await p.evaluate("['PA0','PD4','PB1','PB7'].map((n) => document.querySelector(`.pin-row[data-pin=\"${n}\"] .pin-func`).textContent)");
  check("pointing at the PA0 row lights the green LED, at the red LED its PD4 row", lit && row, `LED ${lit}, row ${row}; functions ${words.join(", ")}`);
  await cmd("On");
  await p.evaluate("(() => { const l = document.getElementById('level'); l.value = '254'; l.dispatchEvent(new Event('change')); return true; })()");
  await wait(1500);

  await p.s("Emulation.setFocusEmulationEnabled", { enabled: false });
  const other = await b.send("Target.createTarget", { url: "about:blank" });
  await b.send("Target.activateTarget", { targetId: other.targetId });
  await wait(300);
  let hidden = await p.evaluate("document.hidden");
  if (!hidden) {
    await p.evaluate("Object.defineProperty(document, 'hidden', { configurable: true, get: () => true }); document.dispatchEvent(new Event('visibilitychange')); true");
    hidden = await p.evaluate("document.hidden");
  }
  await wait(500);
  const h0 = await p.evaluate(now);
  await wait(2500);
  const h1 = await p.evaluate(now);
  check("a hidden tab stops emulated time", hidden && h1 === h0, `hidden ${hidden}, ${h0} → ${h1} ms`);
  await p.evaluate("delete document.hidden; document.dispatchEvent(new Event('visibilitychange')); true");
  await b.send("Target.activateTarget", { targetId: p.targetId });
  await b.send("Target.closeTarget", { targetId: other.targetId });
  await wait(800);
  const v0 = await p.evaluate(now);
  const w0 = Date.now();
  await wait(3000);
  const v1 = await p.evaluate(now);
  const rate = (v1 - v0) / (Date.now() - w0);
  check("visible again, emulated time follows the wall clock without a jump", v0 - h1 < 1500 && rate > 0.85 && rate < 1.15, `jump ${(v0 - h1).toFixed(0)} ms, then ×${rate.toFixed(2)}`);

  if (shots) {
    for (const [name, o] of [
      ["light", { width: 1280, height: 900, scale: 1, dark: false }],
      ["dark", { width: 1280, height: 900, scale: 1, dark: true }],
      ["phone", { width: 360, height: 780, scale: 2, dark: false }],
      ["phone-dark", { width: 360, height: 780, scale: 2, dark: true }],
    ]) {
      const overflow = await screenshot(p, join(shots, `emulator-${name}.png`), o);
      check(`no horizontal scroll at ${o.width} px (${name})`, overflow <= 0, `${overflow} px`);
    }
    await p.s("Emulation.clearDeviceMetricsOverride");
    await p.s("Emulation.setEmulatedMedia", { features: [] });
  }
  check("no error in the console", p.errors.length === 0, p.errors.join(" | "));

  const index = JSON.parse(readFileSync(join(dist, "emulator/index.json"), "utf8"));
  for (const [id, shape, names] of [
    ["EGLO_ZM_RGB_TW-4.60", "globe", "warm white, cold white, red, green, blue"],
    ["EGLO_ZM_TW-4.60", "filament", "warm white, cold white"],
  ]) {
    if (!index.images.some((i) => i.id === id)) {
      console.log(`skipped - the bulb ${id}: not among the images (cargo xtask build --board ${id})`);
      continue;
    }
    const q = await page(b, `${origin}emulator.html?image=${id}`);
    await q.until(`${id} joins`, joined, 20_000);
    await q.until(`${id} is lit`, "document.querySelector('svg.bulb-svg')?.classList.contains('lit')", 10_000);
    const drawn = await q.evaluate(`[document.querySelector('svg.bulb-svg.${shape}') !== null, [...document.querySelectorAll('.bulb-ch .bulb-ch-name')].map((e) => e.textContent).join(', '), document.querySelector('.bulb-label').textContent]`);
    check(`${id} is drawn as a ${shape} with its channels and lit from them`, drawn[0] && drawn[1] === names, `${drawn[1]}; ${drawn[2]}`);
    check(`no error in the console with ${id}`, q.errors.length === 0, q.errors.join(" | "));
  }

  if (existsSync(ownBin)) {
    const q = await page(b, `${origin}emulator.html`);
    await q.until("the list", "document.getElementById('image-select').options.length > 0 && !document.getElementById('image-select').disabled", 10_000);
    const { root } = await q.s("DOM.getDocument");
    const { nodeId } = await q.s("DOM.querySelector", { nodeId: root.nodeId, selector: "#own-files" });
    await q.s("DOM.setFileInputFiles", { nodeId, files: [ownBin] });
    await q.until("the own file is placed", "document.getElementById('where').textContent.includes('by its board')", 10_000);
    const t2 = await q.until("the own file joins", joined, 30_000);
    check("a .bin from the disk without manifest or ELF starts at its board's offset and joins", true, `${t2.toFixed(1)} s`);
    check("no error in the console with the own file", q.errors.length === 0, q.errors.join(" | "));
  } else {
    console.log(`skipped - the own file: no ${ownBin}`);
  }
} catch (e) {
  check("the page ran", false, e instanceof Error ? e.message : String(e));
} finally {
  await b.close();
}
process.exitCode = failed ? 1 : 0;
