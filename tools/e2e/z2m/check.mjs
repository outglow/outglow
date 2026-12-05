// The live end-to-end check of a bulb in Zigbee2MQTT: runs inside the
// koenkk/zigbee2mqtt image (its node, its `mqtt` and its
// zigbee-herdsman-converters), against the Zigbee2MQTT and the broker that
// run.sh started and the deCONZ bridge with the emulated bulb (real image).
// Pairs the bulb over MQTT, then goes through every expose of the device as
// Zigbee2MQTT shows it: reads (/get), writes (/set and a /get after it), the
// actions, the light; each checked in Zigbee2MQTT's MQTT messages and in the
// ZCL frames of the bridge log (what went to the bulb, what it answered).
//
//   node check.mjs plain|converter
//
// Environment: MQTT_URL, BASE (base topic), BRIDGE_LOG, MODEL_JSON (the
// emulator's device model, examples/device_model.rs), CONVERTER (outglow.mjs),
// OUT (directory for results-<mode>.json and exposes-<mode>.json).

import {createRequire} from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const require = createRequire("/app/package.json");
const mqtt = require("mqtt");

const MODE = process.argv[2];
if (!["plain", "converter"].includes(MODE)) throw new Error("usage: check.mjs plain|converter");
const MQTT_URL = process.env.MQTT_URL ?? "mqtt://127.0.0.1:1890";
const BASE = process.env.BASE ?? "z2m-e2e";
const BRIDGE_LOG = process.env.BRIDGE_LOG;
const MODEL = JSON.parse(fs.readFileSync(process.env.MODEL_JSON, "utf8"));
const CONVERTER = process.env.CONVERTER;
const OUT = process.env.OUT ?? ".";

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const t0 = Date.now();
const say = (s) => console.log(`[${((Date.now() - t0) / 1000).toFixed(1).padStart(6)}] ${s}`);

// --- results ----------------------------------------------------------------------------------------
const results = [];
function result(item, what, ok, detail = "") {
    results.push({item, what, ok, detail});
    say(`${ok === null ? "SKIP" : ok ? "PASS" : "FAIL"}  ${item} [${what}]${detail ? `  ${detail}` : ""}`);
}

// --- MQTT -------------------------------------------------------------------------------------------
const client = mqtt.connect(MQTT_URL, {clientId: `outglow-e2e-check-${process.pid}`});
const messages = [];
const retained = new Map();
client.on("message", (topic, payload) => {
    let json;
    try {
        json = JSON.parse(payload.toString());
    } catch {
        json = payload.toString();
    }
    const m = {topic, json, at: Date.now()};
    messages.push(m);
    retained.set(topic, json);
});
await new Promise((resolve, reject) => {
    client.once("connect", resolve);
    client.once("error", reject);
});
await new Promise((r) => client.subscribe(`${BASE}/#`, r));

const publish = (topic, payload) => client.publish(`${BASE}/${topic}`, typeof payload === "string" ? payload : JSON.stringify(payload));

/// The first message from `from` on (an index into messages) that `pred` accepts, within `ms`.
async function waitMessage(pred, ms, from = 0) {
    const end = Date.now() + ms;
    let i = from;
    for (;;) {
        for (; i < messages.length; i++) if (pred(messages[i])) return messages[i];
        if (Date.now() > end) return undefined;
        await sleep(50);
    }
}

let txn = 0;
/// A bridge request and its response.
async function request(name, payload, ms = 30000) {
    const id = `e2e-${++txn}`;
    const from = messages.length;
    publish(`bridge/request/${name}`, {...payload, transaction: id});
    const m = await waitMessage((m) => m.topic === `${BASE}/bridge/response/${name}` && m.json?.transaction === id, ms, from);
    if (!m) throw new Error(`no response to bridge/request/${name}`);
    return m.json;
}

// --- the bridge log: the ZCL frames to and from the bulb ----------------------------------------------
const LINE = /^\[\s*([\d.]+)\] (?:zigpy -> (0x[0-9a-f]{4}) ep(\d+)|bulb (0x[0-9a-f]{4}) ep(\d+) -> (\S+)) profile (0x[0-9a-f]{4}) cluster (0x[0-9a-f]{4}): ([0-9a-f]*)$/;
const logSize = () => fs.statSync(BRIDGE_LOG).size;
function logSince(mark) {
    const fd = fs.openSync(BRIDGE_LOG, "r");
    const n = logSize() - mark;
    const buf = Buffer.alloc(Math.max(0, n));
    fs.readSync(fd, buf, 0, buf.length, mark);
    fs.closeSync(fd);
    const out = [];
    for (const line of buf.toString().split("\n")) {
        const l = line.match(/^\[\s*[\d.]+\] LIGHT (.*)$/);
        if (l) {
            const d = l[1].match(/duty ([\d.]+)%/);
            out.push({light: true, on: l[1].startsWith("ON"), duty: d ? Number(d[1]) : 0, line});
            continue;
        }
        const m = line.match(LINE);
        if (!m) continue;
        const tx = m[2] !== undefined;
        const f = {tx, ep: Number(tx ? m[3] : m[5]), profile: parseInt(m[7], 16), cluster: parseInt(m[8], 16), hex: m[9], line};
        if (f.profile === 0x0104) Object.assign(f, zcl(Buffer.from(f.hex, "hex")));
        out.push(f);
    }
    return out;
}
async function waitLog(mark, pred, ms) {
    const end = Date.now() + ms;
    for (;;) {
        const hit = logSince(mark).find(pred);
        if (hit) return hit;
        if (Date.now() > end) return undefined;
        await sleep(50);
    }
}
/// Waits until no frame has gone to or come from the bulb for `quiet` ms (at most `ms`).
async function settle(quiet = 2500, ms = 60000) {
    const end = Date.now() + ms;
    let size = logSize();
    let since = Date.now();
    while (Date.now() < end) {
        await sleep(200);
        const s = logSize();
        if (s !== size) {
            const fresh = logSince(size).filter((f) => f.cluster !== undefined);
            size = s;
            if (fresh.length) since = Date.now();
        } else if (Date.now() - since > quiet) {
            return;
        }
    }
}

// ZCL data types: size of the value (undefined: length-prefixed or unknown)
const SIZE = {
    0x08: 1, 0x09: 2, 0x0a: 3, 0x0b: 4, 0x10: 1, 0x18: 1, 0x19: 2, 0x1a: 3, 0x1b: 4, 0x20: 1, 0x21: 2, 0x22: 3, 0x23: 4,
    0x24: 5, 0x25: 6, 0x27: 8, 0x28: 1, 0x29: 2, 0x2a: 3, 0x2b: 4, 0x30: 1, 0x31: 2, 0x38: 2, 0x39: 4, 0x3a: 8, 0xe0: 4, 0xe1: 4,
    0xe2: 4, 0xe8: 2, 0xe9: 2, 0xea: 4, 0xf0: 8, 0xf1: 16,
};
function value(b, o, type) {
    if (type === 0x41 || type === 0x42) return [b.subarray(o, o + 1 + b[o]), o + 1 + b[o]];
    if (type === 0x43 || type === 0x44) return [b.subarray(o, o + 2 + b.readUInt16LE(o)), o + 2 + b.readUInt16LE(o)];
    const n = SIZE[type];
    if (n === undefined) throw new Error(`type ${type}`);
    return [b.subarray(o, o + n), o + n];
}
/// A ZCL frame: header, and for the global commands that matter here their records.
function zcl(b) {
    const fc = b[0];
    const mfr = fc & 0x04 ? b.readUInt16LE(1) : undefined;
    const h = fc & 0x04 ? 3 : 1;
    const f = {fc, specific: (fc & 0x03) === 1, toClient: !!(fc & 0x08), noDefaultRsp: !!(fc & 0x10), mfr, seq: b[h], cmd: b[h + 1]};
    const p = b.subarray(h + 2);
    try {
        if (f.specific) return f;
        if (f.cmd === 0x00) f.attrs = Array.from({length: p.length >> 1}, (_, i) => p.readUInt16LE(2 * i));
        if (f.cmd === 0x01 || f.cmd === 0x0a) {
            f.records = [];
            for (let o = 0; o < p.length; ) {
                const id = p.readUInt16LE(o);
                if (f.cmd === 0x01) {
                    const status = p[o + 2];
                    o += 3;
                    if (status) {
                        f.records.push({id, status});
                        continue;
                    }
                    const [v, n] = value(p, o + 1, p[o]);
                    f.records.push({id, status, type: p[o], raw: v.toString("hex")});
                    o = n;
                } else {
                    const [v, n] = value(p, o + 3, p[o + 2]);
                    f.records.push({id, status: 0, type: p[o + 2], raw: v.toString("hex")});
                    o = n;
                }
            }
        }
        if (f.cmd === 0x02 || f.cmd === 0x03 || f.cmd === 0x05) {
            f.records = [];
            for (let o = 0; o < p.length; ) {
                const [v, n] = value(p, o + 3, p[o + 2]);
                f.records.push({id: p.readUInt16LE(o), type: p[o + 2], raw: v.toString("hex")});
                o = n;
            }
        }
        if (f.cmd === 0x04) f.status = p.length === 1 ? [p[0]] : Array.from({length: p.length / 3}, (_, i) => p[3 * i]);
        if (f.cmd === 0x0b) Object.assign(f, {of: p[0], status: [p[1]]});
    } catch {
        f.unparsed = true;
    }
    return f;
}
const h4 = (v) => `0x${v.toString(16).padStart(4, "0")}`;
const CMD = {0x00: "read", 0x01: "read rsp", 0x02: "write", 0x04: "write rsp", 0x06: "configure reporting", 0x0a: "report", 0x0b: "default rsp"};
function describe(f) {
    const where = `ep${f.ep} ${h4(f.cluster)}${f.mfr !== undefined ? `/mfr ${h4(f.mfr)}` : ""}`;
    if (f.specific) return `${where} cmd 0x${f.cmd.toString(16).padStart(2, "0")}`;
    const what = CMD[f.cmd] ?? `cmd 0x${f.cmd.toString(16)}`;
    if (f.attrs) return `${where} ${what} ${f.attrs.map(h4).join(",")}`;
    if (f.records && f.cmd === 0x01) {
        const bad = f.records.filter((r) => r.status);
        return `${where} ${what} ${f.records.length} attrs${bad.length ? ` (${bad.map((r) => `${h4(r.id)}: status 0x${r.status.toString(16)}`).join(", ")})` : ""}`;
    }
    if (f.records) return `${where} ${what} ${f.records.map((r) => `${h4(r.id)}=${r.raw}`).join(",")}`;
    if (f.status) return `${where} ${what} ${f.status.map((s) => `0x${s.toString(16).padStart(2, "0")}`).join(",")}`;
    return `${where} ${what}`;
}

/// The requests to the bulb since `mark`, each with the bulb's answer (same cluster, sequence number).
function exchanges(mark) {
    const all = logSince(mark).filter((f) => f.cluster !== undefined && f.profile === 0x0104);
    const out = [];
    for (const f of all) {
        if (!f.tx || f.toClient) continue;
        const rsp = all.find((g) => !g.tx && g.cluster === f.cluster && g.seq === f.seq && g.toClient);
        out.push({req: f, rsp});
    }
    return out;
}
/// undefined for an answer that says success, else what it says.
function answerProblem(x) {
    const r = x.rsp;
    if (!r) return x.req.noDefaultRsp && x.req.specific ? undefined : `no answer to ${describe(x.req)}`;
    if (r.cmd === 0x01 && r.records?.some((a) => a.status)) return `${describe(r)}`;
    if ((r.cmd === 0x04 || r.cmd === 0x0b) && r.status?.some((s) => s)) return `${describe(x.req)} -> ${describe(r)}`;
    return undefined;
}

// --- the device ---------------------------------------------------------------------------------------
say(`mode ${MODE}; waiting for Zigbee2MQTT`);
if (!(await waitMessage((m) => m.topic === `${BASE}/bridge/state` && m.json?.state === "online", 120000))) {
    throw new Error("Zigbee2MQTT did not come online");
}
const info = await waitMessage((m) => m.topic === `${BASE}/bridge/info`, 30000);
say(`Zigbee2MQTT ${info?.json?.version}, zigbee-herdsman ${info?.json?.zigbee_herdsman?.version}, converters ${info?.json?.zigbee_herdsman_converters?.version}, coordinator ${JSON.stringify(info?.json?.coordinator?.meta?.revision)}`);

if (MODE === "converter") {
    // the README's installation: bridge/request/converter/save
    const code = fs.readFileSync(CONVERTER, "utf8");
    const from = messages.length;
    const r = await request("converter/save", {name: "outglow.mjs", code});
    result("converter", "install over MQTT (bridge/request/converter/save)", r.status === "ok", r.error ?? "");
    const listed = await waitMessage((m) => m.topic === `${BASE}/bridge/converters` && Array.isArray(m.json) && m.json.some((c) => c.name === "outglow.mjs"), 15000, 0);
    result("converter", "listed in bridge/converters", !!listed, listed ? "" : JSON.stringify(retained.get(`${BASE}/bridge/converters`)));
    void from;
}

// pair: open the network; the bridge switches the factory-new bulb on
const pairFrom = messages.length;
const pj = await request("permit_join", {time: 180});
result("pairing", "permit_join over MQTT", pj.status === "ok", pj.error ?? "");
const joined = await waitMessage((m) => m.topic === `${BASE}/bridge/event` && m.json?.type === "device_joined", 60000, pairFrom);
result("pairing", "device_joined", !!joined, joined ? joined.json.data.ieee_address : "no device_joined within 60 s");
if (!joined) finish();
const ieee = joined.json.data.ieee_address;
const interviewed = await waitMessage(
    (m) => m.topic === `${BASE}/bridge/event` && m.json?.type === "device_interview" && m.json.data?.ieee_address === ieee && m.json.data.status !== "started",
    120000,
    pairFrom,
);
result("pairing", "interview", interviewed?.json?.data?.status === "successful", interviewed ? interviewed.json.data.status : "no result within 120 s");
if (interviewed?.json?.data?.status !== "successful") finish();
await request("permit_join", {time: 0});
// configure (binds, reporting) and the first reads
await settle(3000, 60000);

const NAME = ieee;
const deviceInfo = () => (retained.get(`${BASE}/bridge/devices`) ?? []).find((d) => d.ieee_address === ieee);
async function freshDevice(ms = 10000) {
    const from = messages.length;
    const m = await waitMessage((m) => m.topic === `${BASE}/bridge/devices`, ms, from);
    return m ? m.json.find((d) => d.ieee_address === ieee) : deviceInfo();
}
let dev = deviceInfo();
const state = () => retained.get(`${BASE}/${NAME}`) ?? {};
say(`device ${ieee}: ${dev.manufacturer} ${dev.model_id}, definition ${dev.definition.vendor} ${dev.definition.model} (${dev.definition.source})`);

// --- the exposes, flattened to what can be read or written ----------------------------------------------
/// Each item: {key (path in the state), payload(v) for /set, getPayload for /get, access, expose}.
function items(exposes) {
    const out = [];
    for (const e of exposes) {
        if ((e.type === "light" || e.type === "switch") && e.features) {
            for (const f of e.features) {
                if (f.type === "composite" && f.property) {
                    for (const g of f.features) out.push(item(g, [f.property, g.property], f));
                } else out.push(item(f, [f.property]));
            }
        } else out.push(item(e, [e.property]));
    }
    return out;
}
function item(e, keys, parent) {
    const wrap = (v) => keys.reduceRight((acc, k) => ({[k]: acc}), v);
    return {
        name: keys.join("."),
        keys,
        expose: e,
        parent,
        access: e.access,
        set: (v) => wrap(v),
        get: parent ? {[keys[0]]: Object.fromEntries(parent.features.map((g) => [g.property, ""]))} : wrap(""),
        value: () => keys.reduce((acc, k) => (acc == null ? undefined : acc[k]), state()),
    };
}
const describeExpose = (e) =>
    `${e.type}${e.property ?? e.name ? ` ${e.property ?? e.name}` : ""}${e.endpoint ? ` (ep ${e.endpoint})` : ""}${e.label ? ` "${e.label}"` : ""} ${e.access !== undefined ? ` access ${e.access}` : ""}` +
    `${e.unit ? ` [${e.unit}]` : ""}${e.value_min !== undefined || e.value_max !== undefined ? ` ${e.value_min ?? ""}..${e.value_max ?? ""}` : ""}` +
    `${e.values ? ` {${e.values.join(", ")}}` : ""}${e.category ? ` (${e.category})` : ""}` +
    `${e.features?.length ? ` features: ${e.features.map((f) => f.property ?? f.name).join(", ")}` : ""}`;
function recordExposes(tag, d) {
    const file = path.join(OUT, `exposes-${MODE}${tag}.json`);
    fs.writeFileSync(file, JSON.stringify({definition: {...d.definition, exposes: undefined}, exposes: d.definition.exposes}, null, 2));
    say(`exposes (${d.definition.model}, ${d.definition.source}${tag}), saved to ${path.basename(file)}:`);
    for (const e of d.definition.exposes) console.log(`         ${describeExpose(e)}`);
}

// --- the light: on, off, brightness, as the PWM drives it ------------------------------------------------
async function setAndSee(payload, pred, ms = 8000) {
    const mark = logSize();
    publish(`${NAME}/set`, payload);
    const hit = await waitLog(mark, pred, ms);
    await sleep(600);
    return {hit, mark};
}
async function lightCheck() {
    let r = await setAndSee({state: "OFF"}, (f) => f.light && !f.on);
    result("light", "state OFF -> PWM off", !!r.hit, r.hit?.line ?? "no LIGHT OFF in the bridge log");
    r = await setAndSee({state: "ON"}, (f) => f.light && f.on);
    result("light", "state ON -> PWM on", !!r.hit, r.hit?.line ?? "no LIGHT ON");
    // brightness: the level command to the bulb, the duty down, and up again
    await setAndSee({brightness: 254}, (f) => f.cluster === 0x0008 && f.tx);
    await sleep(1500);
    const full = logSince(0).filter((f) => f.light).at(-1);
    r = await setAndSee({brightness: 40}, (f) => f.cluster === 0x0008 && f.tx);
    const cmd = r.hit;
    await sleep(2000);
    const dim = logSince(r.mark).filter((f) => f.light).at(-1);
    result(
        "light",
        "brightness 40 -> Move to Level, duty down",
        !!cmd && !!dim && dim.on && dim.duty < full.duty,
        `${cmd ? describe(cmd) + " " + cmd.hex : "no frame on 0x0008"}; ${full?.line?.replace(/^\[[^\]]*\] /, "")} -> ${dim?.line?.replace(/^\[[^\]]*\] /, "") ?? "no change"}`,
    );
    r = await setAndSee({brightness: 254}, (f) => f.light && f.on && f.duty >= full.duty - 0.1, 6000);
    result("light", "brightness 254 -> duty back up", !!r.hit, r.hit?.line ?? "no LIGHT line back at full");
    const st = state();
    result("light", "state in MQTT", st.state === "ON" && st.brightness === 254, `state ${st.state}, brightness ${st.brightness}`);
}

// --- reads and writes of every expose ---------------------------------------------------------------------
const NO_GET = new Set(["linkquality"]);
/// A value to write other than the current one.
function otherValue(it) {
    const e = it.expose;
    const cur = it.value();
    if (e.type === "binary") return cur === e.value_on ? e.value_off : e.value_on;
    if (e.type === "enum") return e.values.find((v) => v !== cur);
    if (e.type === "numeric") {
        const min = e.value_min ?? 0;
        const max = e.value_max ?? 100;
        const step = e.value_step && e.value_step >= 1 ? e.value_step : 1;
        let v = Math.round((min + (max - min) * 0.37) / step) * step;
        if (max - min > 200) v = Math.min(max, min + 42);
        if (v === cur) v = v + step <= max ? v + step : v - step;
        return v;
    }
    return undefined;
}
const same = (a, b) => (typeof a === "number" && typeof b === "number" ? Math.abs(a - b) < 1e-6 : JSON.stringify(a) === JSON.stringify(b));
const hasValue = (v) => v !== undefined && v !== null && !(typeof v === "object" && !Array.isArray(v) && Object.keys(v).length === 0);

/// /get: a read went to the bulb, it answered every attribute, and the state has the value.
async function getCheck(it, expect) {
    const mark = logSize();
    const from = messages.length;
    publish(`${NAME}/get`, it.get);
    const answered = await waitMessage((m) => m.topic === `${BASE}/${NAME}` && hasValue(it.keys.reduce((a, k) => a?.[k], m.json)), 10000, from);
    await sleep(800);
    const xs = exchanges(mark).filter((x) => x.req.cmd === 0x00 && !x.req.specific);
    // UNSUPPORTED_ATTRIBUTE (0x86) for an attribute read along with the expose's own is a note,
    // as long as the expose has its value (every field of a composite)
    const unsupported = xs.filter((x) => x.rsp?.cmd === 0x01 && x.rsp.records?.length && x.rsp.records.every((a) => !a.status || a.status === 0x86) && x.rsp.records.some((a) => a.status));
    const problems = xs.filter((x) => !unsupported.includes(x)).map(answerProblem).filter(Boolean);
    const v = it.value();
    const fields = it.expose.type === "composite" && it.expose.features ? it.expose.features.map((f) => f.property).filter((k) => !hasValue(v?.[k])) : [];
    let ok = xs.length > 0 && !problems.length && hasValue(v) && !!answered && !fields.length;
    let detail = `${xs.map((x) => describe(x.req)).join("; ") || "no read sent"}${problems.length ? `; ${problems.join("; ")}` : ""}; value ${JSON.stringify(v)?.slice(0, 160)}`;
    if (fields.length) detail += `; no value for ${fields.join(", ")}`;
    if (unsupported.length) detail += `; note: ${unsupported.map((x) => describe(x.rsp)).join("; ")}`;
    if (expect !== undefined && ok) {
        // what was written is what the bulb answers
        if (!same(v, expect.value)) {
            ok = false;
            detail += ` (expected ${JSON.stringify(expect.value)})`;
        }
        for (const w of expect.writes) {
            const rsp = xs.map((x) => x.rsp).find((r) => r?.cluster === w.cluster && r.records?.some((a) => a.id === w.id));
            const rec = rsp?.records.find((a) => a.id === w.id);
            if (!rec) {
                ok = false;
                detail += `; ${h4(w.cluster)}/${h4(w.id)} not read back`;
            } else if (rec.raw !== w.raw) {
                ok = false;
                detail += `; ${h4(w.cluster)}/${h4(w.id)} read back ${rec.raw}, written ${w.raw}`;
            } else detail += `; ${h4(w.cluster)}/${h4(w.id)} = ${rec.raw} as written`;
        }
    }
    result(it.name, expect ? "set -> get" : "get", ok, detail);
    return ok;
}

/// /set: the frames it sends, all answered with success; the writes (to compare with the read back).
async function setCheck(it, v, label = "set", expectFrames) {
    const mark = logSize();
    const from = messages.length;
    publish(`${NAME}/set`, it.set(v));
    await waitLog(mark, (f) => f.tx && f.profile === 0x0104, 8000);
    await sleep(1500);
    await settle(1200, 20000);
    const xs = exchanges(mark);
    const problems = xs.map(answerProblem).filter(Boolean);
    const err = messages.slice(from).find((m) => m.topic === `${BASE}/bridge/logging` && m.json?.level === "error");
    const writes = xs.filter((x) => x.req.cmd === 0x02 && !x.req.specific).flatMap((x) => x.req.records.map((r) => ({cluster: x.req.cluster, ...r})));
    let ok = xs.length > 0 && !problems.length && !err;
    let detail = `${JSON.stringify(it.set(v))}: ${xs.map((x) => describe(x.req)).join("; ") || "nothing sent"}${problems.length ? `; ${problems.join("; ")}` : ""}${err ? `; Z2M error: ${err.json.message}` : ""}`;
    if (expectFrames) {
        const missing = expectFrames.filter((e) => !xs.some((x) => e.test(x.req)));
        if (missing.length) {
            ok = false;
            detail += `; missing: ${missing.map((e) => e.what).join(", ")}`;
        } else detail += `; expected frames: ${expectFrames.map((e) => e.what).join(", ")}`;
    }
    result(it.name, label, ok, detail);
    return {ok, writes};
}

// The frames the converter's actions and settings send (z2m/outglow.mjs; ZCL 2.5.7 Write Attributes)
const MFR = 0x1141;
const read = (cluster, mfr, what) => ({what, test: (f) => f.cluster === cluster && f.cmd === 0x00 && !f.specific && f.mfr === mfr});
const write = (cluster, id, raw, mfr, what) => ({
    what,
    test: (f) => f.cluster === cluster && f.cmd === 0x02 && !f.specific && f.mfr === mfr && f.records?.some((r) => r.id === id && (raw === undefined || r.raw === raw)),
});
const command = (cluster, cmd, mfr, what) => ({what, test: (f) => f.cluster === cluster && f.specific && f.cmd === cmd && f.mfr === mfr});
const ACTIONS = {
    identify: {value: "identify", frames: [command(0x0003, 0x00, undefined, "Identify (0x0003 cmd 0x00)")]},
    effect: {value: "blink", frames: [command(0x0003, 0x40, undefined, "Trigger Effect (0x0003 cmd 0x40)")]},
    diagnostics_refresh: {
        value: "refresh",
        frames: [
            read(0x0b05, undefined, "Diagnostics read"),
            read(0x0b05, MFR, "Diagnostics read, mfr 0x1141"),
            read(0xfc5e, MFR, "0xFC5E read, mfr 0x1141"),
            read(0x0406, undefined, "Occupancy Sensing read"),
        ],
    },
    diagnostics_clear: {value: "clear", frames: [command(0x0b05, 0x00, MFR, "outglowClearCounters (0x0B05 cmd 0x00, mfr 0x1141)"), read(0x0b05, undefined, "Diagnostics read after")]},
};

async function exposeChecks(exposes) {
    const list = items(exposes);
    // first the switch (a calibration needs it on), the light's own last
    const order = (it) => (it.name === "motion_sensing" ? 0 : it.name === "motion_calibrate" ? 2 : 1);
    list.sort((a, b) => order(a) - order(b));
    const stateOnly = [];
    for (const it of list) {
        const e = it.expose;
        const a = it.access ?? 0;
        if (["state", "brightness"].includes(it.name)) continue; // lightCheck
        if (ACTIONS[it.name]) {
            await setCheck(it, ACTIONS[it.name].value, `action "${ACTIONS[it.name].value}"`, ACTIONS[it.name].frames);
            continue;
        }
        if (it.name === "motion_calibrate") {
            await setCheck(it, "start", 'action "start"', [write(0xfc5e, 0x0003, "3c", MFR, "write 0xFC5E/0x0003 = 60 s, mfr 0x1141")]);
            const left = items(exposes).find((x) => x.name === "motion_calibration_left");
            if (left) await getCheck(left);
            await setCheck(it, "stop", 'action "stop"', [write(0xfc5e, 0x0003, "00", MFR, "write 0xFC5E/0x0003 = 0, mfr 0x1141")]);
            continue;
        }
        if (a & 2 && a & 4) {
            const before = it.value();
            const v = otherValue(it);
            const extra = it.name === "motion_sensing" ? [write(0xfc5e, 0x0001, v === "ON" ? undefined : "00", MFR, "write 0xFC5E/0x0001 (probe rate), mfr 0x1141")] : undefined;
            const s = await setCheck(it, v, `set ${JSON.stringify(v)}`, extra);
            if (s.ok) await getCheck(it, {value: v, writes: s.writes});
            if (it.name === "motion_sensing" && v === "OFF") {
                // on for what follows
                const s2 = await setCheck(it, "ON", 'set "ON"', [write(0xfc5e, 0x0001, undefined, MFR, "write 0xFC5E/0x0001 (probe rate), mfr 0x1141")]);
                if (s2.ok) await getCheck(it, {value: "ON", writes: s2.writes});
            }
            void before;
            continue;
        }
        if (a & 4 && !NO_GET.has(it.name)) {
            await getCheck(it);
            continue;
        }
        if (a & 2) {
            const v = otherValue(it);
            await setCheck(it, v, `set ${JSON.stringify(v)}`);
            continue;
        }
        stateOnly.push(it);
        void e;
    }
    // state only (computed from what was read): a value is there after the reads and refreshes above
    for (const it of stateOnly) {
        const v = it.value();
        result(it.name, "state", hasValue(v), `value ${JSON.stringify(v)?.slice(0, 160)}`);
    }
}

// --- the plain run: what Zigbee2MQTT makes of the bulb on its own -------------------------------------------
if (MODE === "plain") {
    recordExposes("", dev);
    result("definition", "generated for an unknown device", dev.definition.source === "generated", `${dev.definition.vendor} ${dev.definition.model}: ${dev.definition.description} (source ${dev.definition.source})`);
    // the generic objects: named after their Description (0x001C) as the bulb gives it; Zigbee2MQTT
    // generates the inputs (Analog and Binary Input) and nothing for a Value (Analog, Binary, Multistate)
    const want = {0x000c: "numeric", 0x000f: "binary"};
    const VALUES = [0x000e, 0x0011, 0x0014];
    for (const ep of MODEL.endpoints) {
        for (const [cluster, attrs] of Object.entries(ep.attributes ?? {})) {
            const desc = attrs["28"]?.value;
            if (desc !== undefined && VALUES.includes(Number(cluster))) {
                const e = dev.definition.exposes.find((x) => x.endpoint === String(ep.ID));
                result(`ep${ep.ID} ${h4(Number(cluster))}`, "a Value object: no generated expose (the converter has it)", null,
                       e ? `${e.property}: ${e.type}, label "${e.label}"` : `none for "${desc}"`);
                continue;
            }
            if (desc === undefined || !want[Number(cluster)]) continue;
            const e = dev.definition.exposes.find((x) => x.endpoint === String(ep.ID));
            result(
                `ep${ep.ID} ${h4(Number(cluster))}`,
                "generic object named from Description",
                !!e && e.type === want[Number(cluster)] && e.label === desc,
                e ? `${e.property}: ${e.type}, label "${e.label}" (Description "${desc}")` : `no expose on endpoint ${ep.ID} (Description "${desc}")`,
            );
        }
    }
    await lightCheck();
    await exposeChecks(dev.definition.exposes);
    finish();
}

// --- the converter run ------------------------------------------------------------------------------------
/// The converter's own exposes (loaded as Zigbee2MQTT loads it, with a device that has every feature).
async function converterExposes(options) {
    const zhcIndex = require.resolve("zigbee-herdsman-converters");
    const lib = path.join(path.dirname(zhcIndex), "lib");
    const text = fs.readFileSync(CONVERTER, "utf8").replace(/"zigbee-herdsman-converters\/lib\/(\w+)"/g, (_, mod) => `"file://${path.join(lib, mod)}.js"`);
    const tmp = path.join(os.tmpdir(), `outglow-e2e-${process.pid}-${Math.random().toString(36).slice(2)}.mjs`);
    fs.writeFileSync(tmp, text);
    const defs = (await import(`file://${tmp}`)).default;
    fs.unlinkSync(tmp);
    const zhc = require("zigbee-herdsman-converters");
    const def = zhc.prepareDefinition([defs].flat().find((d) => d.model === MODEL.modelID));
    const ex = typeof def.exposes === "function" ? def.exposes(undefined, options) : def.exposes;
    return {def, exposes: ex.map((e) => (e.toJSON ? e.toJSON() : e))};
}
const names = (list) => {
    const out = new Set();
    for (const e of list) {
        if ((e.type === "light" || e.type === "switch") && e.features) for (const f of e.features) out.add(f.property ?? f.name);
        else out.add(e.property ?? e.name);
    }
    return out;
};
async function compareExposes(tag, options) {
    const {def, exposes} = await converterExposes(options);
    const want = names(exposes);
    const have = names(dev.definition.exposes);
    const missing = [...want].filter((x) => !have.has(x));
    const extra = [...have].filter((x) => !want.has(x) && x !== "linkquality");
    result(`exposes (${tag})`, "every converter expose in bridge/devices", !missing.length, `${want.size} in the converter${missing.length ? `; missing: ${missing.join(", ")}` : ""}${extra.length ? `; not in the converter: ${extra.join(", ")}` : ""}`);
    return def;
}

const def = dev.definition;
result("definition", "matched by z2m/outglow.mjs", def.source === "external" && def.model === MODEL.modelID && def.vendor === "Outglow", `${def.vendor} ${def.model}: ${def.description} (source ${def.source})`);
recordExposes("-summary", dev);
await compareExposes("diagnostics summary, the default", {});

// every expose: the option diagnostics full
let r = await request("device/options", {id: ieee, options: {diagnostics: "full"}});
dev = await freshDevice();
result("option diagnostics", "full", r.status === "ok" && dev.definition.exposes.length > def.exposes.length, `${def.exposes.length} -> ${dev.definition.exposes.length} exposes`);
recordExposes("-full", dev);
await compareExposes("diagnostics full", {diagnostics: "full"});

await lightCheck();
await exposeChecks(dev.definition.exposes);

// the device options that write to the bulb
async function optionCheck(name, options, frames) {
    const mark = logSize();
    const res = await request("device/options", {id: ieee, options});
    await waitLog(mark, (f) => f.tx && f.profile === 0x0104, 8000);
    await sleep(1500);
    const xs = exchanges(mark);
    const problems = xs.map(answerProblem).filter(Boolean);
    const missing = frames.filter((e) => !xs.some((x) => e.test(x.req)));
    result(
        `option ${name}`,
        JSON.stringify(options),
        res.status === "ok" && !missing.length && !problems.length,
        `${xs.map((x) => describe(x.req)).join("; ") || "nothing sent"}${problems.length ? `; ${problems.join("; ")}` : ""}${missing.length ? `; missing: ${missing.map((e) => e.what).join(", ")}` : ""}`,
    );
}
await optionCheck("bluetooth", {bluetooth: "window_after_power_on", bluetooth_window: 30}, [
    write(0x000e, 0x0055, "0000f041", undefined, "write ep8 Analog Value PresentValue = 30.0 (minutes)"),
    write(0x0014, 0x0055, "0200", undefined, "write ep9 Multistate Value PresentValue = 2 (power-on window)"),
]);
await optionCheck("bluetooth", {bluetooth: "always"}, [write(0x0014, 0x0055, "0100", undefined, "write ep9 Multistate Value PresentValue = 1 (always on)")]);
await optionCheck("motion_activity_rate", {motion_activity_rate: 2}, [write(0xfc5e, 0x0007, "02", MFR, "write 0xFC5E/0x0007 = 2, mfr 0x1141")]);
await optionCheck("motion_activity_rate", {motion_activity_rate: 0}, [write(0xfc5e, 0x0007, "00", MFR, "write 0xFC5E/0x0007 = 0, mfr 0x1141")]);

// the black box (not exposed): one page
{
    const mark = logSize();
    const from = messages.length;
    publish(`${NAME}/set`, {black_box_read: 0});
    const m = await waitMessage((m) => m.topic === `${BASE}/${NAME}` && m.json?.black_box_page?.page === 0, 10000, from);
    await sleep(500);
    const xs = exchanges(mark);
    const problems = xs.map(answerProblem).filter(Boolean);
    const hex = m?.json?.black_box_page?.hex ?? "";
    result("black_box_read", "set 0 -> black_box_page", !!m && hex.length === 128 && !problems.length, `${xs.map((x) => describe(x.req)).join("; ")}${problems.length ? `; ${problems.join("; ")}` : ""}; page 0: ${hex.length / 2} bytes`);
}
finish();

function finish() {
    // what Zigbee2MQTT logged (bridge/logging): no error; the warnings listed
    const logged = messages.filter((m) => m.topic === `${BASE}/bridge/logging`).map((m) => m.json);
    const errors = [...new Set(logged.filter((l) => l?.level === "error").map((l) => l.message))];
    const warnings = [...new Set(logged.filter((l) => l?.level === "warning").map((l) => l.message))];
    result(
        "zigbee2mqtt log",
        "no error logged",
        errors.length === 0,
        `${logged.length} messages over bridge/logging${errors.length ? `; errors: ${errors.join(" | ").slice(0, 600)}` : ""}${warnings.length ? `; warnings: ${warnings.join(" | ").slice(0, 400)}` : ""}`,
    );
    const failed = results.filter((r) => r.ok === false);
    fs.writeFileSync(path.join(OUT, `results-${MODE}.json`), JSON.stringify(results, null, 2));
    const w1 = Math.max(...results.map((r) => r.item.length), 4);
    const w2 = Math.min(60, Math.max(...results.map((r) => r.what.length), 5));
    console.log(`\n== ${MODE === "plain" ? "without the converter" : "with z2m/outglow.mjs"}: ${results.length - failed.length} passed, ${failed.length} failed`);
    console.log(`${"".padEnd(4)}  ${"item".padEnd(w1)}  ${"check".padEnd(w2)}  detail`);
    for (const r of results) {
        console.log(`${r.ok === null ? "SKIP" : r.ok ? "PASS" : "FAIL"}  ${r.item.padEnd(w1)}  ${r.what.padEnd(w2)}  ${r.detail}`);
    }
    client.end(true);
    process.exit(failed.length ? 1 : 0);
}
