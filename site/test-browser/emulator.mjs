// The emulator page in headless Chrome, over the DevTools protocol on a pipe
// (no driver, no download): the built site (npm run build, after cargo xtask
// web --site) answered from dist/ under its base, then
//   - the default image starts by itself and joins within 10 s of wall time,
//     with no error in the console;
//   - a hidden tab stops emulated time, and the speed is back to real time,
//     without a jump, once it is visible again;
//   - the log's cluster filter 0x0006 leaves only On/Off frames and counts
//     the rest as hidden, a row opens to its fields and bytes, and the pcap
//     downloads with its header, LINKTYPE_IEEE802_15_4_WITHFCS and one good
//     FCS per record;
//   - a .bin opened from the disk, with neither manifest nor ELF, starts and
//     joins, and the page makes no request but for the site's own resources
//     (every request of the browser is seen here, none leaves it);
//   - the footer names GPL-3.0-or-later and links the source at the commit of
//     emulator/index.json, the image its own;
//   - the colour bulb EGLO_ZM_RGB_TW-4.60 (when built) is drawn with its five
//     channels, its panel shows Color Control, and after Move to Hue red, the
//     purple swatch, xy blue and the warm end the bulb shows that colour with
//     the channels bulb-core computes; Read Attributes answers in the panel
//     and the log;
//   - the tunable white bulb is warmer at the warm end than at the cold one,
//     the dimmable one's panel has no Color Control;
//   - on the LILYGO board, the GPIO0 switch cuts the TLSR8258's supply (the
//     LED goes dark) and gives it back: one restart from power-on, the image
//     is back in its network from NV with the same address and no new
//     association; RST pulled low restarts it from RESETB without counting a
//     power-on; TLA1 is held to GND from the drawing and the pins panel shows
//     it; the factory reset's power-on sequence (after RESETB left the count
//     open, first a power-on) runs with its progress, the image leaves its
//     network and joins it again;
//   - the Firmware tab of the default image says it has no firmware log and
//     offers the trace build, which runs: its log shows the state going up
//     with the network key after the join and the coordinator as neighbour,
//     the level filter hides the debug lines and counts them, and the log
//     downloads as text;
//   - the estimated current of the LILYGO image lies between RX and RX with
//     the CPU and its green LED on top, TX at its +10.46 dBm is left out and
//     named, the chart is drawn and no battery time is given;
//   - the sleepy sensor (when built) is listed as the LILYGO T-Zigbee's
//     battery sensor, joins, is drawn asleep and sleeps over 99 % of the
//     time with a poll every 5 s and a report every 30 s, its current is in
//     microamperes with no battery time, the log shows its reports, Read
//     Attributes of its temperature is answered at its next poll, and the PD7
//     button by the board wakes it and raises the value it reports, and
//     Read Attributes of Power Configuration gives its battery in percent;
//   - the network of a bulb and the sensor (?net=sensor), with a second bulb
//     added from the network's card: the map draws them all, every one
//     joins, the sensor's parent is the bulb, not the coordinator, the second
//     bulb chosen on the map gets the panels below and Off and On reach it,
//     its firmware log and current are its own, and dragged out of
//     everyone's reach its links and their LQI leave the map within 5 s of
//     emulated time;
//   - Bluetooth on the default image: the board's advertising is listed with
//     its name, product, address and RSSI, the AwoX app's central connects
//     and logs in, the cpi selector is held at 3 while it is connected, the
//     app's Off puts the green LED out and its On lights it with a status
//     0x80 that says so, the log's BLE layer shows the notification and the
//     status in words and no empty PDU, the characteristics are listed and
//     1914 reads; a disconnect frees the cpi again; at cpi 24 the card
//     offers a restart at cpi 3 in place of Connect, and after it connects;
//   - ?bench ends and hands over its JSON with every phase of every run
//     (written to --bench FILE for the speed matrix);
// with --long, the page then runs as fast as it can to 30 min of emulated
// time with the log on, and must still hold x1.00 at real time;
// and, with --shots DIR, screenshots in the light and the dark theme and at
// phone width. CHROME names the browser (default google-chrome, chromium).
//
// --net runs the network's part alone, --ble the Bluetooth part.
//
//   node test-browser/emulator.mjs [--shots DIR] [--bin PATH] [--bench FILE] [--bench-query cpi=3] [--long] [--net] [--ble]
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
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
const long = args.includes("--long");
const netOnly = args.includes("--net");
const bleOnly = args.includes("--ble");
const ownBin = resolve(opt("--bin") ?? join(site, "..", "target/tc32/bulb-tc32.bin"));
const benchOut = opt("--bench");
const benchQuery = opt("--bench-query");

const ORIGIN = "http://localhost:8123";
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".json": "application/json", ".wasm": "application/wasm", ".svg": "image/svg+xml", ".bin": "application/octet-stream", ".webp": "image/webp", ".png": "image/png" };

// Chrome here may refuse connections even to a local port, so the page's
// requests never reach the network: the browser hands each one over (Fetch
// domain, every URL) and the script answers it from dist/, a 404 for any
// other site. Every request is kept in `requests` with its method and
// whether it carries a body.
const requests = [];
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
    const q = m.params.request;
    requests.push({ url: q.url, method: q.method, body: Boolean(q.hasPostData || q.postData || q.postDataEntries?.length) });
    const r = answer(q.url);
    send("Fetch.fulfillRequest", {
      requestId: m.params.requestId,
      responseCode: r.status,
      responseHeaders: [{ name: "content-type", value: r.type }, { name: "cache-control", value: "no-store" }],
      body: r.body.toString("base64"),
    }).catch(() => {});
  });
  return { send, on: (f) => listeners.push(f), close, ready: send("Fetch.enable", { patterns: [{ urlPattern: "*" }] }) };
}

const wait = (ms) => new Promise((ok) => setTimeout(ok, ms));

function crc(b) {
  let c = 0;
  for (const x of b) {
    c ^= x;
    for (let i = 0; i < 8; i++) c = c & 1 ? (c >>> 1) ^ 0x8408 : c >>> 1;
  }
  return c;
}

// The pcap as the page saved it: the global header, then records whose
// lengths add up to the file, each frame ending in its FCS.
function readPcap(b) {
  const r = { ok: false, linktype: -1, records: 0, badFcs: 0, error: null };
  if (b.length < 24 || b.readUInt32LE(0) !== 0xa1b2c3d4 || b.readUInt16LE(4) !== 2 || b.readUInt16LE(6) !== 4) {
    r.error = "no pcap header";
    return r;
  }
  r.linktype = b.readUInt32LE(20);
  const snaplen = b.readUInt32LE(16);
  let at = 24;
  while (at < b.length) {
    if (at + 16 > b.length) return { ...r, error: `record head cut at ${at}` };
    const incl = b.readUInt32LE(at + 8), orig = b.readUInt32LE(at + 12);
    if (incl > snaplen || incl > orig || at + 16 + incl > b.length || b.readUInt32LE(at + 4) >= 1e6) return { ...r, error: `bad record at ${at}` };
    const f = b.subarray(at + 16, at + 16 + incl);
    if (f.length < 2 || crc(f.subarray(0, f.length - 2)) !== f.readUInt16LE(f.length - 2)) r.badFcs++;
    r.records++;
    at += 16 + incl;
  }
  r.ok = true;
  return r;
}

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
  if (overflow > 0) {
    const wide = await p.evaluate(`[...document.querySelectorAll('body *')].filter((e) => e.getBoundingClientRect().right > document.documentElement.clientWidth + 1).slice(-3).map((e) => e.tagName.toLowerCase() + (e.id ? '#' + e.id : '') + (e.className && typeof e.className === 'string' ? '.' + e.className.split(' ').join('.') : '')).join(', ')`);
    console.log(`  wider than the page: ${wide}`);
  }
  const { data } = await p.s("Page.captureScreenshot", { format: "png", captureBeyondViewport: true, clip: { x: 0, y: 0, width, height: h, scale: 1 } });
  writeFileSync(file, Buffer.from(data, "base64"));
  for (const [sel, part] of [[".emu-net", "net"], [".emu-view", "board"], [".emu-pins", "pins"], [".emu-current", "current"], [".emu-log", "log"]]) {
    const r = await p.evaluate(`(() => { const b = document.querySelector('${sel}').getBoundingClientRect(); return [b.x, b.y + scrollY, b.width, b.height]; })()`);
    const zoom = await p.s("Page.captureScreenshot", { format: "png", captureBeyondViewport: true, clip: { x: r[0], y: r[1], width: r[2], height: r[3], scale: width < 600 ? 1 : 2 } });
    writeFileSync(file.replace(/\.png$/, `-${part}.png`), Buffer.from(zoom.data, "base64"));
  }
  return overflow;
}

// The network's part: a bulb with the sensor beyond the coordinator's reach,
// a second bulb added from the card.
async function network(b) {
  const index = JSON.parse(readFileSync(join(dist, "emulator/index.json"), "utf8"));
  const dimm = index.images.find((i) => i.id === "ESMLFzm_w6_Dimm-4.63");
  if (!dimm || !index.images.some((i) => i.variant?.includes("sensor"))) {
    console.log("skipped - the network: no ESMLFzm_w6_Dimm-4.63 or no sensor in emulator/index.json");
    return;
  }
  const n = await page(b, `${origin}emulator.html?net=sensor&speed=10`);
  const rows = "[...document.querySelectorAll('#net-list li')].map((l) => [...l.querySelectorAll('span')].map((s) => s.textContent).join(' | '))";
  const row = (name) => `(${rows}).find((r) => r.startsWith('${name} |')) ?? ''`;
  await n.until("the map draws the bulb, the sensor and the coordinator", "document.querySelectorAll('.net-map .net-node').length === 3", 15_000);
  await n.until("the bulb joins", `/\| 0x[0-9a-f]{4}/.test(${row("bulb A")})`, 30_000);
  await n.evaluate(`(() => { const s = document.getElementById('net-add-what'); s.value = 'img:${dimm.id}'; document.getElementById('net-add').click(); return true; })()`);
  await n.until("the second bulb is on the map", "document.querySelectorAll('.net-map .net-node').length === 4", 15_000);
  await n.until("the sensor and the second bulb join", `/\| 0x[0-9a-f]{4}/.test(${row("sensor")}) && /\| 0x[0-9a-f]{4}/.test(${row("bulb B")})`, 90_000);
  await n.until("the sensor's first data poll names its parent", `/parent bulb/.test(${row("sensor")})`, 30_000);
  const listed = await n.evaluate(rows);
  const sensor = listed.find((r) => r.startsWith("sensor |")) ?? "";
  check("a bulb, a second bulb added from the card and the sensor all join; the sensor's parent is a bulb, an end device", listed.length === 4 && /end device \| 0x[0-9a-f]{4}, parent bulb [AB] at LQI \d+/.test(sensor) && !/parent coordinator/.test(sensor), listed.join(" ; "));
  await n.evaluate("[...document.querySelectorAll('#net-list .net-row')].find((r) => r.textContent.startsWith('bulb B')).click(), true");
  await n.until("bulb B's panels", "document.getElementById('view-note').textContent.startsWith('bulb B')", 5_000);
  await n.until("bulb B's clusters", "(document.getElementById('controls').dataset.clusters ?? '').length > 0", 15_000);
  const lit = "(document.querySelector('svg.bulb-svg')?.dataset.rgb ?? '').split(',').map(Number).reduce((a, v) => a + v, 0)";
  const cmd = (label) => n.evaluate(`[...document.querySelectorAll('#controls button')].find((x) => x.textContent === '${label}').click(), true`);
  await cmd("Off");
  await n.until("bulb B goes dark", `${lit} === 0`, 10_000);
  await cmd("On");
  const onT = await n.until("bulb B lights", `${lit} > 300`, 10_000);
  const short = await n.evaluate("document.getElementById('st-network').textContent");
  check("bulb B chosen on the map gets the panels below, and Off and On sent to it reach it", onT <= 10, `${short}, lit after ${onT.toFixed(1)} s`);
  const labels = "[...document.querySelectorAll('.net-map .net-lqi')].filter((l) => l.style.display !== 'none').map((l) => l.querySelector('text').textContent)";
  const before = await n.evaluate(labels);
  const t0 = await n.evaluate(now);
  const drag = (name, dm) => n.evaluate(`(() => {
    const svg = document.querySelector('.net-map');
    const g = [...svg.querySelectorAll('.net-node')].find((x) => x.querySelector('.net-label').textContent === '${name}');
    const r = g.getBoundingClientRect();
    const x = r.x + r.width / 2, y = r.y + r.height / 2;
    const k = svg.viewBox.baseVal.width / svg.getBoundingClientRect().width;
    const ev = (t, at) => new PointerEvent(t, { bubbles: true, clientX: at, clientY: y, pointerId: 1, isPrimary: true });
    g.dispatchEvent(ev('pointerdown', x));
    for (let i = 1; i <= 10; i++) svg.dispatchEvent(ev('pointermove', x + (i * ${dm}) / k / 10));
    svg.dispatchEvent(ev('pointerup', x + ${dm} / k));
    return true;
  })()`);
  // Bulb B dragged 45 m away, out of everyone's reach.
  await drag("bulb B", 45);
  await n.until("bulb B's links leave the map", `(${labels}).length === 0`, 10_000);
  const t1 = await n.evaluate(now);
  check("bulb B dragged out of reach: its links and their LQI leave the map within 5 s of emulated time", before.length >= 1 && t1 - t0 <= 5000, `${before.join(", ")} → none, ${((t1 - t0) / 1000).toFixed(1)} s emulated`);
  if (shots) {
    // Bulb B back where it was heard, the sensor chosen, for the pictures.
    await drag("bulb B", -45);
    await n.evaluate("[...document.querySelectorAll('#net-list .net-row')].find((r) => r.textContent.startsWith('sensor')).click(), true");
    await wait(4000);
    for (const [name, o] of [
      ["light", { width: 1280, height: 900, scale: 1, dark: false }],
      ["dark", { width: 1280, height: 900, scale: 1, dark: true }],
      ["phone", { width: 360, height: 780, scale: 2, dark: false }],
      ["phone-dark", { width: 360, height: 780, scale: 2, dark: true }],
    ]) {
      const overflow = await screenshot(n, join(shots, `network-${name}.png`), o);
      check(`no horizontal scroll with the network at ${o.width} px (${name})`, overflow <= 0, `${overflow} px`);
    }
    await n.s("Emulation.clearDeviceMetricsOverride");
    await n.s("Emulation.setEmulatedMedia", { features: [] });
  }
  check("no error in the console with the network", n.errors.length === 0, n.errors.join(" | "));
  await b.send("Target.closeTarget", { targetId: n.targetId });

  // The ready layout of three bulbs and the sensor, every chip started at once.
  const h = await page(b, `${origin}emulator.html?net=house&speed=10`);
  const hrows = "[...document.querySelectorAll('#net-list li')].map((l) => [...l.querySelectorAll('span')].map((s) => s.textContent).join(' | '))";
  await h.until("the house's chips all join and the sensor polls a parent", `(${hrows}).filter((r) => /\\| 0x[0-9a-f]{4}/.test(r)).length === 5 && (${hrows}).some((r) => r.startsWith('sensor |') && /parent bulb/.test(r))`, 120_000);
  const house = await h.evaluate(hrows);
  check("three bulbs and the sensor started at once all join, B and C and the sensor beyond the coordinator's reach, the sensor's parent a bulb", house.length === 5 && /parent bulb [ABC]/.test(house.find((r) => r.startsWith("sensor |")) ?? ""), house.join(" ; "));
  if (shots) {
    await h.evaluate("[...document.querySelectorAll('#net-list .net-row')].find((r) => r.textContent.startsWith('sensor')).click(), true");
    await wait(3000);
    for (const [name, o] of [["light", { width: 1280, height: 900, scale: 1, dark: false }], ["dark", { width: 1280, height: 900, scale: 1, dark: true }], ["phone", { width: 360, height: 780, scale: 2, dark: false }]]) {
      await screenshot(h, join(shots, `house-${name}.png`), o);
    }
  }
  check("no error in the console with the house", h.errors.length === 0, h.errors.join(" | "));
  await b.send("Target.closeTarget", { targetId: h.targetId });
}

// The Bluetooth card on the default image (the LILYGO T-Zigbee, built with BLE).
async function bluetooth(b) {
  const p = await page(b, `${origin}emulator.html`);
  const led = `Number(document.querySelector('[data-tip="led-green"]')?.dataset.level ?? NaN)`;
  const text = (id) => `document.getElementById('${id}').textContent`;
  const click = (id) => p.evaluate(`document.getElementById('${id}').click(), true`);
  await p.until("the board's advertising is listed", "document.querySelectorAll('#ble-scan tbody tr').length === 1", 20_000);
  const row = await p.evaluate("[...document.querySelectorAll('#ble-scan tbody tr td')].map((t) => t.textContent)");
  check("the board's advertising is listed with its name, product, address and RSSI", row[1] !== "–" && /^0x[0-9a-f]{4}$/.test(row[2]) && /^([0-9A-F]{2}:){5}[0-9A-F]{2}/.test(row[3]) && /^-\d+ dBm$/.test(row[4]) && /\d+ ×/.test(row[5]), row.join(" | "));
  await click("ble-connect-0");
  const tc = await p.until("the app connects and logs in", `${text("ble-state")}.includes('connected and logged in')`, 30_000);
  const held = await p.evaluate("[document.getElementById('cpi').disabled, document.getElementById('cpi').value]");
  check("the app's central connects and logs in, and the cpi selector is held at 3", held[0] === true && held[1] === "3", `${tc.toFixed(1)} s; ${await p.evaluate(text("ble-state"))}`);
  await click("ble-off");
  await p.until("the app's Off puts the LED out", `${led} <= 0.05 && ${text("ble-last")}.includes(': off,')`, 10_000);
  await click("ble-on");
  const ton = await p.until("the app's On lights the LED", `${led} >= 0.9 && ${text("ble-last")}.includes(': on,')`, 10_000);
  check("the app's Off puts the green LED out, its On lights it, and the status 0x80 says so", ton <= 10, await p.evaluate(text("ble-last")));
  await p.evaluate("(() => { const s = document.getElementById('log-layer'); s.value = 'BLE'; s.dispatchEvent(new Event('change')); return true; })()");
  await wait(500);
  const lines = await p.evaluate("[...document.querySelectorAll('#emu-log .log-row .c-text')].map((t) => t.textContent)");
  const ntf = lines.some((l) => /ATT Handle Value Ntf 1b[0-9a-f]{4}80/.test(l));
  const status = lines.some((l) => /^status 0x80 on 0x[0-9a-f]{4}: on, level/.test(l));
  check("the log's BLE layer shows the notification 0x80 and the status in words, and no empty PDU", ntf && status && !lines.some((l) => l.includes("empty")), `${lines.length} rows shown; ${lines.slice(-4).join(" / ")}`);
  await p.evaluate("(() => { const s = document.getElementById('log-layer'); s.value = ''; s.dispatchEvent(new Event('change')); return true; })()");
  const gatt = await p.evaluate("[...document.querySelectorAll('#ble-gatt tbody tr')].map((r) => r.textContent)");
  const pair = await p.evaluate("[...document.querySelectorAll('#ble-gatt tbody tr')].find((r) => r.textContent.includes('1914'))?.querySelector('button')?.id ?? ''");
  if (pair) await click(pair);
  const read = pair ? await p.until("1914 reads", `(document.getElementById('${pair}').nextElementSibling?.textContent ?? '').length > 0`, 5_000).then(() => true, () => false) : false;
  check("the characteristics are listed with their roles, and 1914 reads", gatt.length >= 5 && gatt.some((r) => r.includes("commands (1912)")) && read, `${gatt.length} characteristics`);
  if (shots) {
    for (const [name, o] of [
      ["light", { width: 1280, height: 900, scale: 1, dark: false }],
      ["phone", { width: 360, height: 780, scale: 2, dark: false }],
      ["phone-dark", { width: 360, height: 780, scale: 2, dark: true }],
    ]) {
      const overflow = await screenshot(p, join(shots, `ble-${name}.png`), o);
      const r = await p.evaluate(`(() => { const b = document.querySelector('.emu-ble').getBoundingClientRect(); return [b.x, b.y + scrollY, b.width, b.height]; })()`);
      const { data } = await p.s("Page.captureScreenshot", { format: "png", captureBeyondViewport: true, clip: { x: r[0], y: r[1], width: r[2], height: r[3], scale: o.width < 600 ? 1 : 2 } });
      writeFileSync(join(shots, `ble-${name}-card.png`), Buffer.from(data, "base64"));
      check(`no horizontal scroll with Bluetooth connected at ${o.width} px (${name})`, overflow <= 0, `${overflow} px`);
    }
    await p.s("Emulation.clearDeviceMetricsOverride");
    await p.s("Emulation.setEmulatedMedia", { features: [] });
  }
  await click("ble-disconnect");
  await p.until("disconnected", `${text("ble-state")}.endsWith('disconnected') && !document.getElementById('cpi').disabled`, 10_000);
  check("a disconnect frees the cpi selector again", true, await p.evaluate(text("ble-state")));
  check("no error in the console with Bluetooth", p.errors.length === 0, p.errors.join(" | "));
  await b.send("Target.closeTarget", { targetId: p.targetId });

  const f = await page(b, `${origin}emulator.html?cpi=24`);
  await f.until("the board's advertising is listed at cpi 24", "document.querySelectorAll('#ble-scan tbody tr').length === 1", 20_000);
  const blocked = await f.evaluate("[document.getElementById('ble-connect-0').disabled, !document.getElementById('ble-cpi').hidden, document.getElementById('ble-cpi-restart').textContent]");
  await f.evaluate("document.getElementById('ble-cpi-restart').click(), true");
  await f.until("the page restarts at cpi 3", "document.getElementById('cpi').value === '3' && !location.search.includes('cpi=24') && document.querySelectorAll('#ble-scan tbody tr').length === 1", 20_000);
  await f.evaluate("document.getElementById('ble-connect-0').click(), true");
  const tf = await f.until("connected after the restart", `document.getElementById('ble-state').textContent.includes('connected and logged in')`, 30_000);
  check("at cpi 24 the card offers a restart at cpi 3 in place of Connect, and after it the app connects", blocked[0] === true && blocked[1] === true && blocked[2] === "Restart at cpi 3", `${blocked.join(", ")}; connected ${tf.toFixed(1)} s after`);
  check("no error in the console at cpi 24", f.errors.length === 0, f.errors.join(" | "));
  await b.send("Target.closeTarget", { targetId: f.targetId });
}

const origin = `${ORIGIN}${base}`;
const b = chrome();
await b.ready;
class Only extends Error {}
try {
  if (netOnly) {
    await network(b);
    throw new Only();
  }
  if (bleOnly) {
    await bluetooth(b);
    throw new Only();
  }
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

  await p.until("an On/Off cluster to filter by", "[...document.getElementById('log-cluster').options].some((o) => o.value === '6')", 5_000);
  await p.evaluate("(() => { const s = document.getElementById('log-cluster'); s.value = '6'; s.dispatchEvent(new Event('change')); return true; })()");
  await wait(400);
  const onoff = await p.evaluate("[...document.querySelectorAll('#emu-log .log-row .c-text')].map((e) => e.textContent)");
  const hiddenN = await p.evaluate("Number(document.getElementById('log-hidden').dataset.count)");
  check("the cluster filter 0x0006 keeps only On/Off frames and counts the hidden ones", onoff.length >= 3 && onoff.every((t) => t.startsWith("On/Off: ")) && onoff.some((t) => t === "On/Off: On") && hiddenN > 0, `${onoff.length} rows (${[...new Set(onoff)].join("; ")}), ${hiddenN} hidden`);
  await p.evaluate("[...document.querySelectorAll('#emu-log .log-row')].find((r) => r.querySelector('.c-text').textContent === 'On/Off: On').click(), true");
  await wait(300);
  const detail = await p.evaluate("document.querySelector('#emu-log .log-detail')?.textContent ?? ''");
  check("a row opens to its layers' fields and its bytes", /FCS good/.test(detail) && /ZCL/.test(detail) && /cluster-specific/.test(detail) && /0000  [0-9a-f]{2} /.test(detail), detail.slice(0, 160));
  const downloads = mkdtempSync(join(tmpdir(), "emu-dl-"));
  await b.send("Browser.setDownloadBehavior", { behavior: "allow", downloadPath: downloads, eventsEnabled: true });
  await p.evaluate("document.getElementById('pcap-download').click(), true");
  let pcapFile = null;
  for (let i = 0; i < 50 && !pcapFile; i++) {
    await wait(100);
    pcapFile = readdirSync(downloads).find((f) => f.endsWith(".pcap")) ?? null;
  }
  const pcap = pcapFile ? readFileSync(join(downloads, pcapFile)) : Buffer.alloc(0);
  rmSync(downloads, { recursive: true, force: true });
  const pc = readPcap(pcap);
  const frames = await p.evaluate("parseInt(document.getElementById('st-frames').textContent.replace(/,/g, ''), 10)");
  check("the pcap downloads with its header, linktype 195 and a good FCS in every record", pc.ok && pc.linktype === 195 && pc.records > 0 && pc.badFcs === 0 && pc.records <= frames + 50, `${pcapFile}: ${pcap.length} B, linktype ${pc.linktype}, ${pc.records} records, ${pc.badFcs} bad FCS, ${frames} frames on air; ${pc.error ?? ""}`);
  await p.evaluate("document.getElementById('log-reset').click(), true");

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

  if (long) {
    await p.evaluate("(() => { const s = document.getElementById('speed'); s.value = '0'; s.dispatchEvent(new Event('change')); return true; })()");
    const t0 = Date.now();
    await p.until("30 min of emulated time", `${now} >= 1800000`, 20 * 60_000);
    const lines = await p.evaluate("document.getElementById('log-count').textContent");
    await p.evaluate("(() => { const s = document.getElementById('speed'); s.value = '1'; s.dispatchEvent(new Event('change')); return true; })()");
    await wait(2000);
    const l0 = await p.evaluate(now);
    const lw = Date.now();
    await wait(10_000);
    const lrate = ((await p.evaluate(now)) - l0) / (Date.now() - lw);
    const cap = await p.evaluate("document.getElementById('st-capacity').textContent");
    check("with 30 min of log the page still holds x1.00", lrate >= 0.97, `30 min in ${((Date.now() - t0) / 1000).toFixed(0)} s of wall time, log ${lines}, then ×${lrate.toFixed(3)}, capacity ${cap}`);
  }

  {
    const start = await p.evaluate(now);
    await p.until("3 s of the current's chart", `${now} > ${start} + 3000`, 10_000);
    const cur = await p.evaluate(`(() => { const h = document.getElementById('current'); return { state: h.dataset.state, mean: JSON.parse(h.dataset.mean ?? 'null'), missing: h.querySelector('.current-missing').textContent, hidden: h.querySelector('.current-missing').hidden, rows: [...h.querySelectorAll('.current-table tbody tr td:first-child')].map((t) => t.textContent), band: h.querySelector('.current-band').getAttribute('d') ?? '', battery: document.getElementById('current-battery-out').textContent, board: h.querySelector('.current-board').textContent, stats: [...h.querySelectorAll('.current-stats dd')].map((d) => d.textContent) }; })()`);
    const [lo, hi] = cur.mean ?? [NaN, NaN];
    check(
      "the current panel: the LILYGO image between RX and RX with the CPU and its green LED, TX at level 0x3f left out and named, no battery time",
      cur.state === "missing" && lo >= 0.99 * 5.3 && lo <= 5.3 + 1 && hi >= 5.3 + 7 && hi <= 5.3 + 7 + 2 && !cur.hidden && cur.missing.includes("level 0x3f") && cur.rows.includes("Receiving") && cur.rows.includes("Green LED (PA0)") && cur.band.length > 0 && cur.battery.startsWith("No battery time") && cur.board.startsWith("Not in the estimate"),
      `${cur.stats.join(" | ")}; rows ${cur.rows.join(", ")}; ${cur.missing.slice(0, 90)}…`,
    );
  }

  if (shots) {
    await p.evaluate("(() => { const f = document.getElementById('log-follow'); f.checked = true; f.dispatchEvent(new Event('change')); return true; })()");
    await wait(500);
    await p.evaluate("[...document.querySelectorAll('#emu-log .log-row')].reverse().find((r) => r.classList.contains('l-zcl'))?.click(), true");
    await wait(300);
    await p.evaluate("(() => { const v = document.getElementById('emu-log'); const d = v.querySelector('.log-detail'); if (d) v.scrollTop = d.offsetTop + d.offsetHeight - v.clientHeight + 40; return true; })()");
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
  const has = (id) => index.images.some((i) => i.id === id);
  const bulbSvg = (k) => `document.querySelector('svg.bulb-svg')?.dataset.${k} ?? ''`;
  const nums = (s) => s.split(",").filter(Boolean).map(Number);
  const clustersKnown = "(document.getElementById('controls').dataset.clusters ?? '').length > 0";
  const slide = (q, id, v) => q.evaluate(`(() => { const l = document.getElementById('${id}'); l.value = '${v}'; l.dispatchEvent(new Event('input')); l.dispatchEvent(new Event('change')); return true; })()`);
  const swatch = (q, name) => q.evaluate(`[...document.querySelectorAll('.swatch')].find((b) => b.textContent === '${name}').click(), true`);
  const settled = (q, want) => q.until(`the bulb shows ${want}`, `(${bulbSvg("rgb")}) === '${want}'`, 8000);

  if (has("EGLO_ZM_RGB_TW-4.60")) {
    const c = await page(b, `${origin}emulator.html?image=EGLO_ZM_RGB_TW-4.60`);
    await c.until("the colour bulb joins", joined, 20_000);
    const drawn = await c.evaluate("[document.querySelector('svg.bulb-svg.globe') !== null, [...document.querySelectorAll('.bulb-ch .bulb-ch-name')].map((e) => e.textContent).join(', ')]");
    check("the colour bulb is drawn as a globe with its five channels", drawn[0] && drawn[1] === "warm white, cold white, red, green, blue", drawn[1]);
    await c.until("the panel learns the clusters", clustersKnown, 10_000);
    const sections = await c.evaluate("[...document.querySelectorAll('.zcl-sec')].filter((s) => !s.hidden).map((s) => s.querySelector('h3').textContent).join(', ')");
    check("the panel of the colour bulb shows its clusters' commands", /Colour/.test(sections) && /White/.test(sections) && /Scenes/.test(sections) && /Groups/.test(sections), `${sections}; ${await c.evaluate("document.querySelector('.zcl-status').textContent + ' | ' + document.getElementById('controls').dataset.clusters")}`);
    await c.until("the device's colour temperature range is read", "document.getElementById('zcl-ct').max === '370'", 8000);
    await c.evaluate("[...document.querySelectorAll('#controls button')].find((b) => b.textContent === 'On').click(), true");
    await slide(c, "level", 254);
    await swatch(c, "Red");
    await settled(c, "255,0,0");
    // bulb_core::colour::hs_duties(0, 254, 254, 48000) = [48000, 0, 0] and (197, 254, 254, 48000) = [17763, 0, 48000],
    // held to the emulated bulb by emulator/rs/web/tests/colour.rs; the whites are off in colour
    const red = nums(await c.evaluate(bulbSvg("shares")));
    check("after Move to Hue red the bulb is red and its channels are bulb-core's", red.join() === [0, 0, 1, 0, 0].join(), `shares ${red.join(" ")}`);
    if (shots) await screenshot(c, join(shots, "colour-red-light.png"), { width: 1280, height: 900, scale: 1, dark: false });
    await swatch(c, "Purple");
    await c.until("purple", `(${bulbSvg("shares")}).startsWith('0.0000,0.0000,0.37')`, 8000);
    const purple = nums(await c.evaluate(bulbSvg("shares")));
    const want = [0, 0, 17763 / 48000, 0, 1];
    check("Purple: the channels are bulb-core's", purple.every((v, i) => Math.abs(v - (want[i] ?? 0)) < 1e-4), `shares ${purple.join(" ")}, rgb ${await c.evaluate(bulbSvg("rgb"))}`);
    if (shots) await screenshot(c, join(shots, "colour-purple-dark.png"), { width: 1280, height: 900, scale: 1, dark: true });
    await swatch(c, "Green");
    await settled(c, "0,255,0");
    if (shots) await screenshot(c, join(shots, "colour-green-phone.png"), { width: 360, height: 780, scale: 2, dark: false });
    await c.evaluate("(() => { document.getElementById('zcl-x').value = '0.150'; document.getElementById('zcl-y').value = '0.060'; [...document.querySelectorAll('#controls button')].find((b) => b.textContent.startsWith('Move to Color (xy)')).click(); return true; })()");
    await wait(2500);
    const xyBlue = nums(await c.evaluate(bulbSvg("rgb")));
    check("Move to Color (xy) to blue lights the bulb blue", xyBlue[2] > 200 && xyBlue[0] < 120 && xyBlue[1] < 60, `rgb ${xyBlue.join(",")}, shares ${await c.evaluate(bulbSvg("shares"))}; ${await c.evaluate("document.getElementById('zcl-replies').textContent")}`);
    if (shots) await screenshot(c, join(shots, "colour-xy-blue-phone-dark.png"), { width: 360, height: 780, scale: 2, dark: true });
    await c.s("Emulation.clearDeviceMetricsOverride");
    await c.s("Emulation.setEmulatedMedia", { features: [] });
    await slide(c, "zcl-ct", 370);
    await c.until("warm white", `(${bulbSvg("kelvin")}) !== '' && Math.abs(Number(${bulbSvg("kelvin")}) - 2703) < 100`, 8000);
    if (shots) await screenshot(c, join(shots, "colour-warm-white-light.png"), { width: 1280, height: 900, scale: 1, dark: false });
    await c.evaluate("document.getElementById('zcl-read-cluster').value = '768'; document.getElementById('zcl-read-cluster').dispatchEvent(new Event('change')); document.getElementById('zcl-read-attr').value = '7'; document.getElementById('zcl-read').click(); true");
    await c.until("the reply of Read Attributes", "document.getElementById('zcl-replies').firstElementChild?.textContent.includes('ColorTemperatureMireds = 370')", 5000);
    check("Read Attributes 0x0300/0x0007 answers the temperature set, in the panel and the log", (await c.evaluate("document.getElementById('emu-log').textContent.includes('ColorTemperatureMireds = 370')")) === true);
    check("no error in the console with the colour bulb", c.errors.length === 0, c.errors.join(" | "));
  } else {
    console.log("skipped - the colour bulb: no EGLO_ZM_RGB_TW-4.60 among the images (cargo xtask build --board EGLO_ZM_RGB_TW-4.60)");
  }

  if (has("EGLO_ZM_TW-4.60")) {
    const t = await page(b, `${origin}emulator.html?image=EGLO_ZM_TW-4.60`);
    await t.until("the tunable white bulb joins", joined, 20_000);
    await t.until("the panel learns the clusters", clustersKnown, 10_000);
    const shape = await t.evaluate("document.querySelector('svg.bulb-svg.filament') !== null");
    await t.until("its colour capabilities are read", "[...document.querySelectorAll('.zcl-sec')].find((s) => s.querySelector('h3').textContent === 'Colour').hidden", 8000);
    const twShown = await t.evaluate("[...document.querySelectorAll('.zcl-sec')].filter((s) => !s.hidden).map((s) => s.querySelector('h3').textContent).join(', ')");
    check("the panel of the tunable white bulb has its colour temperature, no hue or xy (ColorCapabilities 0x10)", /White/.test(twShown) && !/Colour/.test(twShown), twShown);
    const ratio = async (mireds) => {
      await slide(t, "zcl-ct", mireds);
      await wait(2500);
      const [r, , bl] = nums(await t.evaluate(bulbSvg("rgb")));
      return { r, bl, k: Number(await t.evaluate(bulbSvg("kelvin"))) };
    };
    const warm = await ratio(370);
    if (shots) await screenshot(t, join(shots, "tw-warm-dark.png"), { width: 1280, height: 900, scale: 1, dark: true });
    const cold = await ratio(153);
    if (shots) await screenshot(t, join(shots, "tw-cold-light.png"), { width: 1280, height: 900, scale: 1, dark: false });
    await t.s("Emulation.clearDeviceMetricsOverride");
    check("the tunable white bulb is a filament, warmer (R/B) at the warm end than at the cold one", shape && warm.r / warm.bl > cold.r / cold.bl && Math.abs(warm.k - 2703) < 100 && Math.abs(cold.k - 6536) < 300, `${warm.k} K ${warm.r}/${warm.bl}, ${cold.k} K ${cold.r}/${cold.bl}`);
    check("no error in the console with the tunable white bulb", t.errors.length === 0, t.errors.join(" | "));
  }

  if (has("ESMLFzm_w6_Dimm-4.63")) {
    const d = await page(b, `${origin}emulator.html?image=ESMLFzm_w6_Dimm-4.63`);
    await d.until("the dimmable bulb joins", joined, 20_000);
    await d.until("the panel learns the clusters", clustersKnown, 10_000);
    const shown = await d.evaluate("[...document.querySelectorAll('.zcl-sec')].filter((s) => !s.hidden).map((s) => s.querySelector('h3').textContent).join(', ')");
    check("the panel of the dimmable bulb shows no Color Control", !/Colour|White/.test(shown) && /On\/Off/.test(shown) && /Level/.test(shown), shown);
  }
  if (has("LILYGO_T_ZigBee-1.00-sensor")) {
    // ×100 past the join and its 3 minutes of fast polls, then real time
    const z = await page(b, `${origin}emulator.html?image=LILYGO_T_ZigBee-1.00-sensor&speed=100`);
    await z.until("the sensor joins", joined, 20_000);
    const title = await z.evaluate("document.getElementById('image-select').selectedOptions[0]?.textContent");
    check("the sensor is listed as the LILYGO T-Zigbee's battery sensor", title === "LILYGO T-Zigbee: battery sensor", title);
    await z.until("15 min of the sensor", `${now} >= 900000`, 60_000);
    await z.evaluate("(() => { const s = document.getElementById('speed'); s.value = '1'; s.dispatchEvent(new Event('change')); return true; })()");
    await wait(1500);
    const sl = await z.evaluate("(() => { const h = document.getElementById('sleep'); return { hidden: h.hidden, share: Number(h.dataset.share), state: h.dataset.state, reports: Number(h.dataset.reports), polls: Number(h.dataset.polls), facts: h.querySelector('.sleep-facts').textContent, asleep: document.querySelector('.board-stage').classList.contains('asleep'), note: document.querySelector('.sleep-note').textContent }; })()");
    check(
      "the sensor sleeps: the chip is drawn asleep, the strip says deep sleep and over 99 % of the time asleep, a poll every 5 s and a report every 30 s in its last minute",
      !sl.hidden && sl.asleep && sl.share > 0.99 && sl.state === "deep32k" && sl.reports >= 1 && sl.reports <= 3 && sl.polls >= 10 && sl.polls <= 14 && /by the 32 k timer/.test(sl.facts),
      JSON.stringify(sl),
    );
    const cur = await z.evaluate("(() => { const h = document.getElementById('current'); return { stats: Object.fromEntries([...h.querySelectorAll('.current-stats div')].map((d) => [d.querySelector('dt').textContent, d.querySelector('dd').textContent])), battery: document.getElementById('current-battery-out').textContent }; })()");
    check(
      "the current of the sensor: microamperes over the last minute, the share asleep, no battery time for want of deep sleep with the 32 k clock",
      /µA$/.test(cur.stats["Last minute"] ?? "") && /^99\.\d+ %$/.test(cur.stats.Asleep ?? "") && /^No battery time.*deep sleep, 32 kB kept, 32 k clock running/.test(cur.battery),
      JSON.stringify(cur),
    );
    await z.until("the sensor's clusters", "(document.getElementById('controls').dataset.clusters ?? '').includes('0x0402') && document.getElementById('controls').dataset.sleepy === 'true'", 30_000);
    await z.evaluate("(() => { const s = document.getElementById('log-cluster'); s.value = '1026'; s.dispatchEvent(new Event('change')); return true; })()");
    await wait(400);
    const logRows = await z.evaluate("[...document.querySelectorAll('#emu-log .log-row .c-text')].map((e) => e.textContent)");
    const logReports = logRows.filter((t) => /^Temperature Measurement: Report Attributes: MeasuredValue = \d+ \(\d+\.\d\d °C\)$/.test(t)).length;
    const hiddenRows = await z.evaluate("Number(document.getElementById('log-hidden').dataset.count)");
    check("the log shows the sensor's reports with their degrees, the cluster filter 0x0402 keeping them", logReports >= 5 && logReports === logRows.length && hiddenRows > 0, `${logReports} of ${logRows.length} rows shown; ${logRows.at(-1)}`);
    await z.evaluate("document.getElementById('log-reset').click(), true");
    await z.evaluate("document.getElementById('zcl-read-cluster').value = '1026'; document.getElementById('zcl-read-cluster').dispatchEvent(new Event('change')); document.getElementById('zcl-read-attr').value = '0'; document.getElementById('zcl-read').click(); true");
    const readT = await z.until("the read of MeasuredValue", "[...document.querySelectorAll('#zcl-replies li')].some((l) => /Temperature Measurement: MeasuredValue = \\d+\\.\\d\\d °C$/.test(l.textContent))", 10_000);
    check("Read Attributes of MeasuredValue reaches the sleeping sensor at its next poll and is answered in degrees", readT <= 7, `${readT.toFixed(1)} s`);
    const value = "Number((document.querySelector('#zcl-values [data-cluster=\"0x0402\"][data-attr=\"0x0000\"] strong')?.textContent ?? 'NaN').replace(' °C', ''))";
    const v0 = await z.evaluate(value);
    const pd7 = "document.querySelector('.ext-btn[data-press=\"PD7\"]')";
    const t0 = await z.evaluate(now);
    await z.evaluate(`${pd7}.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerId: 1 })), true`);
    await wait(300);
    const held = await z.evaluate(`${pd7}.classList.contains('held')`);
    await z.evaluate(`${pd7}.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 1 })), true`);
    await z.until("the report of the press", `Math.abs(${value} - ${v0} - 1) < 0.005`, 5_000);
    const pressed = await z.evaluate("[document.getElementById('sleep').querySelector('.sleep-facts').textContent, document.getElementById('zcl-replies').firstElementChild.textContent]");
    check("holding the PD7 button drawn by the board wakes the sensor by its pin and its report raises the value by 1 °C", held && /\d+ by a pin/.test(pressed[0]) && !/ 0 by a pin/.test(pressed[0]) && /Report Attributes/.test(pressed[1]), `${v0} °C at ${t0} ms; ${pressed.join(" | ")}`);
    await z.evaluate("document.getElementById('zcl-read-cluster').value = '1'; document.getElementById('zcl-read-cluster').dispatchEvent(new Event('change')); document.getElementById('zcl-read-attr').value = '33'; document.getElementById('zcl-read').click(); true");
    const readB = await z.until("the read of BatteryPercentageRemaining", "[...document.querySelectorAll('#zcl-replies li')].some((l) => /Power Configuration: BatteryPercentageRemaining = 100 %$/.test(l.textContent))", 10_000);
    check("Read Attributes of BatteryPercentageRemaining (Power Configuration) reaches the sleeping sensor at its next poll and is answered in percent", readB <= 7, `${readB.toFixed(1)} s`);
    if (shots) {
      for (const [name, o] of [
        ["light", { width: 1280, height: 900, scale: 1, dark: false }],
        ["dark", { width: 1280, height: 900, scale: 1, dark: true }],
        ["phone", { width: 360, height: 780, scale: 2, dark: false }],
      ]) {
        const overflow = await screenshot(z, join(shots, `sensor-${name}.png`), o);
        check(`no horizontal scroll with the sensor at ${o.width} px (${name})`, overflow <= 0, `${overflow} px`);
      }
      await z.s("Emulation.clearDeviceMetricsOverride");
      await z.s("Emulation.setEmulatedMedia", { features: [] });
    }
    check("no error in the console with the sensor", z.errors.length === 0, z.errors.join(" | "));
    await b.send("Target.closeTarget", { targetId: z.targetId });
  } else {
    console.log("skipped - the sensor: no LILYGO_T_ZigBee-1.00-sensor in emulator/index.json (cargo xtask build --profile sensor)");
  }
  {
    // at real time, as the address's speed was lost before the module loaded
    // until the worker kept it. The log draws only the rows in view, so a
    // count of lines goes through its find box: the few rows that match, from
    // the top
    const w = await page(b, `${origin}emulator.html`);
    const logText = "document.getElementById('emu-log').textContent";
    const lineCount = (words) =>
      `(async () => { const pause = (ms) => new Promise((ok) => setTimeout(ok, ms)); const v = document.getElementById('emu-log'); const f = document.getElementById('log-text'); f.value = ${JSON.stringify(words)}; f.dispatchEvent(new Event('input')); await pause(300); v.scrollTop = 0; v.dispatchEvent(new Event('scroll')); await pause(300); const n = [...v.querySelectorAll('.log-row .c-text')].filter((e) => e.textContent.includes(${JSON.stringify(words)})).length; f.value = ''; f.dispatchEvent(new Event('input')); await pause(100); v.scrollTop = v.scrollHeight; v.dispatchEvent(new Event('scroll')); return n; })()`;
    const short = "document.getElementById('st-network').textContent";
    await w.until("the LILYGO image joins", joined, 20_000);
    await w.until("the power-on is counted as one that lasted", "document.getElementById('start-state').textContent.includes('power-on counter 0 (none open)')", 30_000);
    const net = await w.evaluate(short);
    const assoc0 = await w.evaluate(lineCount("association-request"));
    const annce0 = await w.evaluate(lineCount("device-announce"));
    const green = "Number(document.querySelector('[data-tip=\"led-green\"]').dataset.level)";
    const sw = "document.querySelector('[data-act=\"power\"]')";
    check("the drawing has GPIO0 as the TLSR8258's supply switch, on", (await w.evaluate(`${sw}?.getAttribute('aria-checked')`)) === "true" && (await w.evaluate(green)) > 0.5);
    await w.evaluate(`${sw}.dispatchEvent(new MouseEvent('click', { bubbles: true })), true`);
    await w.until("the supply is off", "document.querySelector('.board-stage').classList.contains('unpowered')", 5000);
    const offAt = await w.evaluate(now);
    await w.until("2 s without power", `${now} > ${offAt} + 2000`, 10_000);
    const dark = await w.evaluate(green);
    const panelOff = await w.evaluate("document.getElementById('power-switch').getAttribute('aria-checked') + ' | ' + document.getElementById('start-state').textContent");
    if (shots) await screenshot(w, join(shots, "power-off-light.png"), { width: 1280, height: 900, scale: 1, dark: false });
    await w.s("Emulation.clearDeviceMetricsOverride");
    await w.s("Emulation.setEmulatedMedia", { features: [] });
    check("without power the LED is dark and the panel says so", dark === 0 && panelOff.startsWith("false | No power"), `LED ${dark}; ${panelOff}`);
    await w.evaluate(`${sw}.dispatchEvent(new MouseEvent('click', { bubbles: true })), true`);
    await w.until("the restart from power-on", `${logText}.includes('restart #1: power-on, power-on counter 1')`, 10_000);
    const onAt = await w.evaluate(now);
    await w.until("3 s on again", `${now} > ${onAt} + 3000`, 10_000);
    const after = await w.evaluate(`(async () => [${short}, await ${lineCount("association-request")}, await ${lineCount("device-announce")}, document.getElementById('st-resets').textContent, ${green}])()`);
    check("power back on: one restart, in the network from NV with the same address, no new association", after[0] === net && after[1] === assoc0 && after[2] > annce0 && after[3] === "1" && after[4] > 0.5, `${net} → ${after[0]}, associations ${assoc0} → ${after[1]}, announcements ${annce0} → ${after[2]}, resets ${after[3]}, LED ${after[4]}`);

    await w.evaluate("document.querySelector('[data-tip=\"pad-RST\"]').dispatchEvent(new MouseEvent('click', { bubbles: true })), true");
    const rstTip = await w.evaluate("[...document.querySelectorAll('.board-tip button')].map((b) => b.textContent).join()");
    await w.evaluate("[...document.querySelectorAll('.board-tip button')].find((b) => b.textContent === 'Pull RST low and let go')?.click(), true");
    await w.until("the restart from RESETB", `${logText}.includes('restart #2: RESETB, power-on counter 1')`, 10_000);
    check("the RST pad's tip pulls RESETB: a restart that counts no power-on", rstTip === "Pull RST low and let go", rstTip);
    await w.evaluate("document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })), true");

    await w.evaluate("document.querySelector('.hp[data-pin=\"PA1\"]').dispatchEvent(new MouseEvent('click', { bubbles: true })), true");
    await w.evaluate("[...document.querySelectorAll('.board-tip button')].find((b) => b.textContent === 'Hold to GND')?.click(), true");
    await wait(500);
    const heldPa1 = await w.evaluate("[document.querySelector('.hp[data-pin=\"PA1\"]').classList.contains('held'), document.querySelector('.pin-row[data-pin=\"PA1\"] .pin-hold button[aria-pressed=\"true\"]')?.dataset.level, document.querySelector('.pin-row[data-pin=\"PA1\"] .pin-level').textContent, document.querySelector('.board-tip em')?.textContent]");
    if (shots) await screenshot(w, join(shots, "power-held-pa1-dark.png"), { width: 1280, height: 900, scale: 1, dark: true });
    await w.s("Emulation.clearDeviceMetricsOverride");
    await w.s("Emulation.setEmulatedMedia", { features: [] });
    await w.evaluate("[...document.querySelectorAll('.board-tip button')].find((b) => b.textContent === 'Let go')?.click(), true");
    await wait(300);
    const letGo = await w.evaluate("document.querySelector('.pin-row[data-pin=\"PA1\"] .pin-hold button[aria-pressed=\"true\"]')?.dataset.level");
    check("TLA1 held to GND from the drawing: the pin and its row say so, and it is let go", heldPa1[0] && heldPa1[1] === "0" && heldPa1[2] === "low" && heldPa1[3] === "held low from outside" && letGo === "-1", `${heldPa1.join(" | ")}; then ${letGo}`);
    await w.evaluate("document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })), true");

    // RESETB came within the counting of the last power-on: the count stays open, the sequence starts with a power-on
    const assoc1 = await w.evaluate(lineCount("association-request"));
    await w.evaluate("document.getElementById('factory-reset').click(), true");
    await w.until("the sequence runs", "document.getElementById('factory-state').textContent.startsWith('Power-on 3 of 6')", 60_000);
    const mid = await w.evaluate("[document.getElementById('factory-progress').hidden, document.getElementById('factory-progress').value, document.getElementById('factory-reset').textContent]");
    if (shots) await screenshot(w, join(shots, "power-factory-phone.png"), { width: 360, height: 780, scale: 2, dark: false });
    await w.s("Emulation.clearDeviceMetricsOverride");
    await w.s("Emulation.setEmulatedMedia", { features: [] });
    check("the factory reset shows its progress", !mid[0] && mid[1] > 0.1 && mid[1] < 0.6 && mid[2] === "Stop the sequence", mid.join(" | "));
    await w.until("the image leaves its network", `${logText}.includes('left the network')`, 60_000);
    await w.until("and joins again", joined, 60_000);
    const fin = await w.evaluate(`(async () => [${short}, await ${lineCount("association-request")}, await ${lineCount("factory reset: power-on 6 of 6, the one that resets")}])()`);
    if (shots) await screenshot(w, join(shots, "power-factory-done-dark.png"), { width: 1280, height: 900, scale: 1, dark: true });
    check("after the factory reset the image associates anew; the coordinator gives the same address to the same device", fin[1] === assoc1 + 1 && fin[2] === 1 && fin[0] === net, `${net} → ${fin[0]}, associations ${assoc1} → ${fin[1]}`);
    check("no error in the console with the supply and the reset", w.errors.length === 0, w.errors.join(" | "));
    await b.send("Target.closeTarget", { targetId: w.targetId });
  }

  const footer = await p.evaluate("(() => { const s = document.getElementById('emu-source'); const f = document.querySelector('footer.site'); return { text: f.textContent.replace(/\\s+/g, ' '), href: s.href, license: document.getElementById('emu-license-text').href, packages: document.querySelectorAll('#emu-packages li').length, image: document.getElementById('image-source').textContent, imageHref: document.querySelector('#image-source a')?.href ?? '' }; })()");
  const commit = index.source_commit;
  check(
    "the footer names GPL-3.0-or-later and links the source and the license at the commit of index.json",
    /The emulator and the images: GPL-3\.0-or-later/.test(footer.text) && typeof commit === "string" && footer.href === `https://github.com/outglow/outglow/tree/${commit}` && footer.license === `https://github.com/outglow/outglow/blob/${commit}/LICENSE` && footer.text.includes(`at commit ${commit.slice(0, 12)}`),
    `${footer.href}, index.json ${commit}`,
  );
  const listed = JSON.parse(readFileSync(join(dist, "emulator/licenses.json"), "utf8")).packages.length;
  const shown = index.images.find((i) => i.id === index.default);
  check(
    "the packages of licenses.json are listed, and the image names its own commit",
    footer.packages === listed && listed > 0 && footer.imageHref === `https://github.com/outglow/outglow/tree/${shown?.source_commit}`,
    `${footer.packages} of ${listed} packages; ${footer.image}`,
  );

  if (has("LILYGO_T_ZigBee-1.00-trace")) {
    const f = await page(b, `${origin}emulator.html`);
    await f.until("the default image runs", joined, 20_000);
    await f.evaluate("document.getElementById('tab-fw').click(), true");
    const note = await f.evaluate("[document.getElementById('pane-fw').hidden, document.getElementById('fw-note').hidden, document.getElementById('fw-note-text').textContent, document.getElementById('fw-trace').hidden]");
    check("the default image's Firmware tab says it has no firmware log and offers the trace build", !note[0] && !note[1] && /has no firmware log/.test(note[2]) && !note[3], note.join(" | "));
    await f.evaluate("document.getElementById('fw-trace').click(), true");
    await f.until("the trace build is chosen", "document.getElementById('image-select').value === 'LILYGO_T_ZigBee-1.00-trace' && location.search.includes('trace')", 10_000);
    await f.until("the trace build joins", joined, 20_000);
    const rows = "[...document.querySelectorAll('#fw-log .fw-row')]";
    const find = (words) => f.evaluate(`(() => { const t = document.getElementById('fw-text'); t.value = ${JSON.stringify(words)}; t.dispatchEvent(new Event('input')); return true; })()`);
    const shownRows = () => f.evaluate(`new Promise((ok) => requestAnimationFrame(() => ok(${rows}.map((r) => r.querySelector('.c-text').textContent))))`);
    await find("→ up");
    await f.until("the state goes up", `${rows}.some((r) => r.textContent.includes('waiting for the key → up: network key'))`, 10_000);
    const up = await shownRows();
    await find("added as its parent");
    await f.until("the parent as neighbour", `${rows}.some((r) => r.textContent.includes('neighbour 0x0000 (coordinator) added as its parent'))`, 5000);
    const nbr = await shownRows();
    check("on the trace build the Firmware log shows the state going up with the network key after the join, and the coordinator as neighbour", up.length >= 1 && nbr.length >= 1 && (await f.evaluate("document.getElementById('fw-note').hidden")), `${up.join(" / ")} | ${nbr.join(" / ")}`);
    await find("");
    const infoCount = await f.evaluate("[document.getElementById('fw-hidden').dataset.count, document.getElementById('fw-count').textContent, document.getElementById('fw-badge').textContent]");
    await f.evaluate("(() => { const l = document.getElementById('fw-level'); l.value = 'debug'; l.dispatchEvent(new Event('change')); return true; })()");
    const debugCount = await f.evaluate("document.getElementById('fw-hidden').dataset.count");
    check("the level filter hides the debug lines and counts them; with debug none is hidden", Number(infoCount[0]) > 0 && debugCount === "0" && /lines/.test(infoCount[1]) && Number(infoCount[2].replace(/,/g, "")) > 0, `${infoCount.join(" | ")}; debug: ${debugCount} hidden`);
    if (shots) {
      for (const [name, o] of [
        ["light", { width: 1280, height: 900, scale: 1, dark: false }],
        ["dark", { width: 1280, height: 900, scale: 1, dark: true }],
        ["phone", { width: 360, height: 780, scale: 2, dark: false }],
      ]) {
        await f.evaluate("(() => { const l = document.getElementById('fw-level'); l.value = 'info'; l.dispatchEvent(new Event('change')); return true; })()");
        const overflow = await screenshot(f, join(shots, `firmware-${name}.png`), o);
        check(`no horizontal scroll with the firmware log at ${o.width} px (${name})`, overflow <= 0, `${overflow} px`);
      }
      await f.s("Emulation.clearDeviceMetricsOverride");
      await f.s("Emulation.setEmulatedMedia", { features: [] });
    }
    const dl = mkdtempSync(join(tmpdir(), "emu-fw-"));
    await b.send("Browser.setDownloadBehavior", { behavior: "allow", downloadPath: dl, eventsEnabled: true });
    await f.evaluate("document.getElementById('fw-save').click(), true");
    let txt = null;
    for (let i = 0; i < 50 && !txt; i++) {
      await wait(100);
      txt = readdirSync(dl).find((x) => x.endsWith(".txt")) ?? null;
    }
    const text = txt ? readFileSync(join(dl, txt), "utf8") : "";
    rmSync(dl, { recursive: true, force: true });
    check("the firmware log downloads as text, a line per event with its time, level and subsystem", /^\s+\d+\.\d{3} (error|warn |info |debug) \w+ /m.test(text) && text.includes("network up as 0x"), `${txt}: ${text.split("\n").length} lines`);
    check("no error in the console with the firmware log", f.errors.length === 0, f.errors.join(" | "));
    await b.send("Target.closeTarget", { targetId: f.targetId });
  } else {
    console.log("skipped - the firmware log: no LILYGO_T_ZigBee-1.00-trace in emulator/index.json");
  }

  if (existsSync(ownBin)) {
    const q = await page(b, `${origin}emulator.html`);
    await q.until("the list", "document.getElementById('image-select').options.length > 0 && !document.getElementById('image-select').disabled", 10_000);
    const before = requests.length;
    const { root } = await q.s("DOM.getDocument");
    const { nodeId } = await q.s("DOM.querySelector", { nodeId: root.nodeId, selector: "#own-files" });
    await q.s("DOM.setFileInputFiles", { nodeId, files: [ownBin] });
    await q.until("the own file is placed", "document.getElementById('where').textContent.includes('by its board')", 10_000);
    const t2 = await q.until("the own file joins", joined, 30_000);
    check("a .bin from the disk without manifest or ELF starts at its board's offset and joins", true, `${t2.toFixed(1)} s`);
    check("no error in the console with the own file", q.errors.length === 0, q.errors.join(" | "));
    await wait(2000);
    const after = requests.slice(before);
    const foreign = after.filter((r) => !r.url.startsWith(origin) || r.method !== "GET" || r.body);
    await b.send("Target.closeTarget", { targetId: q.targetId });
    check("with the own file running, no request but GETs of the site's resources, none with a body", foreign.length === 0, `${after.length} requests: ${[...new Set(after.map((r) => `${r.method} ${r.url.slice(origin.length)}`))].join(", ")}${foreign.length ? `; foreign: ${foreign.map((r) => `${r.method} ${r.url}`).join(", ")}` : ""}`);
  } else {
    console.log(`skipped - the own file: no ${ownBin}`);
  }

  await network(b);
  await bluetooth(b);

  // alone in the browser, so that nothing else runs beside it
  // a page closed before may still be listed while it goes
  for (const t of (await b.send("Target.getTargets")).targetInfos.filter((t) => t.type === "page")) await b.send("Target.closeTarget", { targetId: t.targetId }).catch(() => {});
  const bq = benchQuery ? `&${benchQuery}` : "";
  const bp = await page(b, `${origin}emulator.html?bench${bq}`);
  const bt = await bp.until("?bench ends", "document.body.dataset.bench === 'done' || document.body.dataset.bench === 'failed'", 300_000);
  const rep = await bp.evaluate("window.outglowBench ?? document.getElementById('bench-state').textContent");
  const runs = rep?.runs ?? [];
  const phases = ["boot", "scan", "join", "idle"];
  const complete = runs.length > 0 && runs.every((r) => phases.every((ph) => typeof r.phases?.[ph]?.speed === "number"));
  check("?bench ends and hands over its JSON with every phase of every run", complete && bp.errors.length === 0, `${bt.toFixed(0)} s; ${runs.map((r) => `cpi ${r.cpi} idle ${r.idle}: ${phases.map((ph) => `${ph} x${r.phases?.[ph]?.speed}`).join(" ")}`).join("; ") || JSON.stringify(rep)}`);
  if (benchOut) writeFileSync(benchOut, `${JSON.stringify(rep, null, 2)}\n`);
  if (shots) {
    const h = await bp.evaluate("Math.ceil(document.documentElement.scrollHeight)");
    const { data } = await bp.s("Page.captureScreenshot", { format: "png", captureBeyondViewport: true, clip: { x: 0, y: 0, width: 1280, height: h, scale: 1 } });
    writeFileSync(join(shots, "emulator-bench.png"), Buffer.from(data, "base64"));
  }
  const away = requests.filter((r) => /^(https?|wss?):/.test(r.url) && !r.url.startsWith(origin));
  check("the browser asked for nothing outside the site", away.length === 0, away.map((r) => r.url).join(", "));
} catch (e) {
  if (!(e instanceof Only)) check("the page ran", false, e instanceof Error ? e.message : String(e));
} finally {
  await b.close();
}
process.exitCode = failed ? 1 : 0;
