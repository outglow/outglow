// Generated from crates/zigbee/src/fwlog.rs by the test fwlog_gen_ts_is_current of emulator/rs/web;
// WEBEMU_WRITE_PROTOCOL=1 cargo test --manifest-path emulator/rs/web/Cargo.toml rewrites it.

export const LEVELS = ["error", "warn", "info", "debug"] as const;
export const SUBSYSTEMS = ["sys", "net", "nbr", "route", "child", "sec", "nv", "zcl", "light", "report", "ota", "frame", "mac", "flash", "ble"] as const;
/** The identifier of the first event of the diagnostics' event log: DIAG plus its kind. */
export const DIAG = 128;

export type Level = (typeof LEVELS)[number];
export type Subsystem = (typeof SUBSYSTEMS)[number];
export type FwSlot = "detail" | "seq" | "src" | "peer" | "aux";
export interface FwArg {
  readonly name: string;
  readonly slot: FwSlot;
  readonly bits: number;
  readonly show: string;
  readonly values?: string;
}
export interface FwEvent {
  readonly name: string;
  readonly level: Level;
  readonly levels: Readonly<Record<number, Level>>;
  readonly sub: Subsystem;
  readonly text: string;
  readonly args: readonly FwArg[];
}

export const EVENTS: Readonly<Record<number, FwEvent>> = {
  1: { name: "RELAY", level: "debug", levels: {}, sub: "frame", text: "relays seq {seq} of {src} heard from {from}, radius {radius}", args: [{ name: "seq", slot: "seq", bits: 8, show: "dec" }, { name: "src", slot: "src", bits: 16, show: "addr" }, { name: "from", slot: "peer", bits: 16, show: "addr" }, { name: "radius", slot: "aux", bits: 32, show: "dec" }] },
  2: { name: "TX", level: "debug", levels: { 1: "warn", 2: "warn", 4: "warn" }, sub: "frame", text: "sent seq {seq} of {src} to {to}: {status}{radio}", args: [{ name: "status", slot: "detail", bits: 8, show: "enum", values: "tx" }, { name: "seq", slot: "seq", bits: 8, show: "dec" }, { name: "src", slot: "src", bits: 16, show: "addr" }, { name: "to", slot: "peer", bits: 16, show: "addr" }, { name: "radio", slot: "aux", bits: 32, show: "txaux" }] },
  3: { name: "DROP", level: "warn", levels: {}, sub: "frame", text: "dropped seq {seq} of {src} at {at}: {why}", args: [{ name: "why", slot: "detail", bits: 8, show: "enum", values: "drop" }, { name: "seq", slot: "seq", bits: 8, show: "dec" }, { name: "src", slot: "src", bits: 16, show: "addr" }, { name: "at", slot: "peer", bits: 16, show: "addr" }, { name: "aux", slot: "aux", bits: 32, show: "dec" }] },
  4: { name: "HOLD", level: "debug", levels: {}, sub: "frame", text: "holds seq {seq} of {src} for {next}, {retries} retries left", args: [{ name: "retries", slot: "detail", bits: 8, show: "dec" }, { name: "seq", slot: "seq", bits: 8, show: "dec" }, { name: "src", slot: "src", bits: 16, show: "addr" }, { name: "next", slot: "peer", bits: 16, show: "addr" }] },
  5: { name: "HELD_FAIL", level: "warn", levels: {}, sub: "frame", text: "gave up held seq {seq} of {src} for {next}: {why}", args: [{ name: "why", slot: "detail", bits: 8, show: "enum", values: "held" }, { name: "seq", slot: "seq", bits: 8, show: "dec" }, { name: "src", slot: "src", bits: 16, show: "addr" }, { name: "next", slot: "peer", bits: 16, show: "addr" }] },
  6: { name: "NWK_STATUS", level: "info", levels: {}, sub: "frame", text: "network status to {to}: {status} about {about}", args: [{ name: "status", slot: "seq", bits: 8, show: "enum", values: "nwkstatus" }, { name: "to", slot: "src", bits: 16, show: "addr" }, { name: "about", slot: "peer", bits: 16, show: "addr" }] },
  7: { name: "RX_DROP", level: "debug", levels: { 2: "warn", 3: "warn" }, sub: "frame", text: "rejected seq {seq} of {src} from {from}: {why}", args: [{ name: "why", slot: "detail", bits: 8, show: "enum", values: "rx" }, { name: "seq", slot: "seq", bits: 8, show: "dec" }, { name: "src", slot: "src", bits: 16, show: "addr" }, { name: "from", slot: "peer", bits: 16, show: "addr" }] },
  8: { name: "BROADCAST", level: "warn", levels: {}, sub: "frame", text: "broadcast seq {seq} of {src}: {what}", args: [{ name: "what", slot: "detail", bits: 8, show: "enum", values: "bcast" }, { name: "seq", slot: "seq", bits: 8, show: "dec" }, { name: "src", slot: "src", bits: 16, show: "addr" }] },
  16: { name: "FLASH", level: "debug", levels: {}, sub: "flash", text: "flash {op} of sector {sector} took {took}", args: [{ name: "op", slot: "detail", bits: 8, show: "enum", values: "flash" }, { name: "sector", slot: "peer", bits: 16, show: "hex" }, { name: "took", slot: "aux", bits: 32, show: "ticks" }] },
  17: { name: "BLE", level: "debug", levels: {}, sub: "ble", text: "radio lent to BLE for {what}, {took}", args: [{ name: "what", slot: "detail", bits: 8, show: "enum", values: "ble" }, { name: "took", slot: "aux", bits: 32, show: "ticks" }] },
  18: { name: "MAC", level: "debug", levels: { 1: "warn", 2: "warn" }, sub: "mac", text: "MAC seq {seq} to {to}, {len} B: {status}{radio}", args: [{ name: "status", slot: "detail", bits: 8, show: "enum", values: "tx" }, { name: "seq", slot: "seq", bits: 8, show: "dec" }, { name: "len", slot: "src", bits: 16, show: "dec" }, { name: "to", slot: "peer", bits: 16, show: "addr" }, { name: "radio", slot: "aux", bits: 32, show: "txaux" }] },
  32: { name: "STATE", level: "info", levels: {}, sub: "net", text: "state {from} → {to}: {why}", args: [{ name: "from", slot: "detail", bits: 8, show: "enum", values: "state" }, { name: "to", slot: "seq", bits: 8, show: "enum", values: "state" }, { name: "why", slot: "src", bits: 16, show: "enum", values: "why" }] },
  33: { name: "JOIN_TRY", level: "info", levels: {}, sub: "net", text: "asks {parent} on channel {channel} (PAN {pan}, LQI {lqi}) to let it join", args: [{ name: "channel", slot: "detail", bits: 8, show: "dec" }, { name: "lqi", slot: "seq", bits: 8, show: "dec" }, { name: "parent", slot: "src", bits: 16, show: "addr" }, { name: "pan", slot: "peer", bits: 16, show: "hex" }] },
  34: { name: "ASSOCIATED", level: "info", levels: {}, sub: "net", text: "associated as {short} with {parent}, waits for the network key", args: [{ name: "short", slot: "src", bits: 16, show: "addr" }, { name: "parent", slot: "peer", bits: 16, show: "addr" }] },
  35: { name: "JOIN_REFUSED", level: "warn", levels: {}, sub: "net", text: "association refused by {parent}: status {status}", args: [{ name: "status", slot: "detail", bits: 8, show: "hex" }, { name: "parent", slot: "peer", bits: 16, show: "addr" }] },
  36: { name: "NETWORK", level: "info", levels: {}, sub: "net", text: "network: {short} on channel {channel}, PAN {pan}, depth {depth}, update {update}", args: [{ name: "channel", slot: "detail", bits: 8, show: "dec" }, { name: "depth", slot: "seq", bits: 8, show: "dec" }, { name: "short", slot: "src", bits: 16, show: "addr" }, { name: "pan", slot: "peer", bits: 16, show: "hex" }, { name: "update", slot: "aux", bits: 32, show: "dec" }] },
  37: { name: "BEACON", level: "debug", levels: {}, sub: "net", text: "beacon of {short} on channel {channel}, PAN {pan}, LQI {lqi}, joining {permit}", args: [{ name: "channel", slot: "detail", bits: 8, show: "dec" }, { name: "lqi", slot: "seq", bits: 8, show: "dec" }, { name: "short", slot: "src", bits: 16, show: "addr" }, { name: "pan", slot: "peer", bits: 16, show: "hex" }, { name: "permit", slot: "aux", bits: 32, show: "enum", values: "onoff" }] },
  38: { name: "SCAN", level: "debug", levels: {}, sub: "net", text: "beacon request on channel {channel}", args: [{ name: "channel", slot: "detail", bits: 8, show: "dec" }] },
  47: { name: "PARENT", level: "info", levels: {}, sub: "nbr", text: "neighbour {short} added as its parent, LQI {lqi}", args: [{ name: "lqi", slot: "seq", bits: 8, show: "dec" }, { name: "short", slot: "src", bits: 16, show: "addr" }] },
  39: { name: "COMMISSIONING", level: "info", levels: { 3: "warn", 9: "warn", 10: "warn" }, sub: "net", text: "commissioning: {status}", args: [{ name: "status", slot: "detail", bits: 8, show: "enum", values: "bdb" }] },
  41: { name: "TIMEOUT_ASKED", level: "info", levels: {}, sub: "net", text: "asks its parent {parent} to keep it for the timeout of enumeration {value}", args: [{ name: "value", slot: "detail", bits: 8, show: "dec" }, { name: "parent", slot: "peer", bits: 16, show: "addr" }] },
  42: { name: "TIMEOUT_ANSWER", level: "info", levels: { 1: "warn" }, sub: "net", text: "its parent {parent} answers the timeout request with status {status}, parent information {info}", args: [{ name: "status", slot: "detail", bits: 8, show: "hex" }, { name: "info", slot: "seq", bits: 8, show: "hex" }, { name: "parent", slot: "peer", bits: 16, show: "addr" }] },
  43: { name: "TIMEOUT_UNANSWERED", level: "warn", levels: {}, sub: "net", text: "its parent {parent} did not answer the timeout request, the timeout is taken as not set", args: [{ name: "parent", slot: "peer", bits: 16, show: "addr" }] },
  44: { name: "KEEPALIVE", level: "debug", levels: {}, sub: "net", text: "keeps its place at its parent {parent} by {how}", args: [{ name: "how", slot: "detail", bits: 8, show: "enum", values: "keepalive" }, { name: "parent", slot: "peer", bits: 16, show: "addr" }] },
  45: { name: "KEEPALIVE_FAILED", level: "warn", levels: {}, sub: "net", text: "its parent {parent} did not take the keepalive: parent link failure, {failures} in a row", args: [{ name: "failures", slot: "detail", bits: 8, show: "dec" }, { name: "parent", slot: "peer", bits: 16, show: "addr" }] },
  46: { name: "PARENT_LAPSED", level: "warn", levels: {}, sub: "net", text: "no keepalive taken for its whole timeout: its parent {parent} may have forgotten it, the next frame starts with a rejoin", args: [{ name: "parent", slot: "peer", bits: 16, show: "addr" }] },
  55: { name: "PARENT_LOST", level: "warn", levels: {}, sub: "net", text: "its parent {parent} failed it {failures} times in a row: taken for lost", args: [{ name: "failures", slot: "detail", bits: 8, show: "dec" }, { name: "parent", slot: "peer", bits: 16, show: "addr" }] },
  40: { name: "APP_LINK", level: "info", levels: {}, sub: "net", text: "the application is told the link is {to} (was {from})", args: [{ name: "from", slot: "detail", bits: 8, show: "enum", values: "link" }, { name: "to", slot: "seq", bits: 8, show: "enum", values: "link" }] },
  48: { name: "LINK", level: "debug", levels: {}, sub: "nbr", text: "link status of {short}: outgoing cost {out}, incoming cost {incoming} (LQI {lqi}, as advertised), measured cost {measured} (0 before 16 attempts)", args: [{ name: "out", slot: "detail", bits: 8, show: "dec" }, { name: "lqi", slot: "seq", bits: 8, show: "dec" }, { name: "short", slot: "src", bits: 16, show: "addr" }, { name: "measured", slot: "peer", bits: 16, show: "dec" }, { name: "incoming", slot: "aux", bits: 32, show: "dec" }] },
  49: { name: "ROUTE", level: "info", levels: {}, sub: "route", text: "route to {dst} via {next}: {status}", args: [{ name: "status", slot: "detail", bits: 8, show: "enum", values: "route" }, { name: "many_to_one", slot: "seq", bits: 8, show: "dec" }, { name: "dst", slot: "src", bits: 16, show: "addr" }, { name: "next", slot: "peer", bits: 16, show: "addr" }] },
  50: { name: "ROUTE_EXPIRED", level: "debug", levels: {}, sub: "route", text: "route discovery for {dst} ran out", args: [{ name: "dst", slot: "src", bits: 16, show: "addr" }] },
  51: { name: "ROUTE_DROPPED", level: "info", levels: {}, sub: "route", text: "route to {dst} via {next} dropped", args: [{ name: "dst", slot: "src", bits: 16, show: "addr" }, { name: "next", slot: "peer", bits: 16, show: "addr" }] },
  53: { name: "ROUTE_REQUEST_DROPPED", level: "debug", levels: {}, sub: "route", text: "route request {id} of {src} for {dst} heard from {from} dropped: {why}", args: [{ name: "why", slot: "detail", bits: 8, show: "enum", values: "rreq" }, { name: "id", slot: "seq", bits: 8, show: "dec" }, { name: "src", slot: "src", bits: 16, show: "addr" }, { name: "from", slot: "peer", bits: 16, show: "addr" }, { name: "dst", slot: "aux", bits: 32, show: "addr" }] },
  54: { name: "ROUTE_REPLY", level: "debug", levels: {}, sub: "route", text: "route reply of {resp} for {orig} heard from {from}, path cost {cost}: {what}", args: [{ name: "what", slot: "detail", bits: 8, show: "enum", values: "rrep" }, { name: "cost", slot: "seq", bits: 8, show: "dec" }, { name: "resp", slot: "src", bits: 16, show: "addr" }, { name: "from", slot: "peer", bits: 16, show: "addr" }, { name: "orig", slot: "aux", bits: 32, show: "addr" }] },
  52: { name: "ADDRESS", level: "warn", levels: {}, sub: "net", text: "its address {old} is taken, now {new}", args: [{ name: "old", slot: "src", bits: 16, show: "addr" }, { name: "new", slot: "peer", bits: 16, show: "addr" }] },
  56: { name: "CHILD_JOINED", level: "info", levels: {}, sub: "child", text: "child {short} ({router}) {how}", args: [{ name: "how", slot: "detail", bits: 8, show: "enum", values: "childhow" }, { name: "router", slot: "seq", bits: 8, show: "enum", values: "device" }, { name: "short", slot: "src", bits: 16, show: "addr" }] },
  57: { name: "CHILD_GONE", level: "info", levels: {}, sub: "child", text: "child {short} removed", args: [{ name: "short", slot: "src", bits: 16, show: "addr" }] },
  58: { name: "CHILD_AGED", level: "warn", levels: {}, sub: "child", text: "child {short} silent for {silent_s} s, aged out", args: [{ name: "short", slot: "src", bits: 16, show: "addr" }, { name: "silent_s", slot: "aux", bits: 32, show: "dec" }] },
  64: { name: "KEY", level: "info", levels: {}, sub: "sec", text: "network key {seq} from the trust centre {how}", args: [{ name: "how", slot: "detail", bits: 8, show: "enum", values: "keyhow" }, { name: "seq", slot: "seq", bits: 8, show: "dec" }] },
  65: { name: "TCLK", level: "info", levels: { 1: "warn", 3: "warn" }, sub: "sec", text: "trust centre link key {what}", args: [{ name: "what", slot: "detail", bits: 8, show: "enum", values: "tclk" }] },
  66: { name: "COUNTERS", level: "info", levels: {}, sub: "sec", text: "outgoing frame counters continue past the stored mark: NWK at {nwk}", args: [{ name: "nwk", slot: "aux", bits: 32, show: "dec" }] },
  67: { name: "COUNTERS_AHEAD", level: "debug", levels: {}, sub: "sec", text: "frame counters stored ahead up to {nwk}", args: [{ name: "nwk", slot: "aux", bits: 32, show: "dec" }] },
  72: { name: "NV_STORE", level: "debug", levels: {}, sub: "nv", text: "NV record {item} written, {len} B", args: [{ name: "item", slot: "detail", bits: 8, show: "enum", values: "nv" }, { name: "len", slot: "src", bits: 16, show: "dec" }] },
  73: { name: "NV_PAIR", level: "debug", levels: {}, sub: "nv", text: "NV records {a} and {b} written, {len} B", args: [{ name: "a", slot: "detail", bits: 8, show: "enum", values: "nv" }, { name: "b", slot: "seq", bits: 8, show: "enum", values: "nv" }, { name: "len", slot: "src", bits: 16, show: "dec" }] },
  74: { name: "NV_ERASE", level: "warn", levels: {}, sub: "nv", text: "NV erased but for the frame counters", args: [] },
  80: { name: "ZCL", level: "info", levels: {}, sub: "zcl", text: "{cluster}: {cmd} from {src} to endpoint {ep}", args: [{ name: "cmd", slot: "detail", bits: 8, show: "command" }, { name: "ep", slot: "seq", bits: 8, show: "dec" }, { name: "src", slot: "src", bits: 16, show: "addr" }, { name: "cluster", slot: "peer", bits: 16, show: "cluster" }, { name: "fc", slot: "aux", bits: 32, show: "hex" }] },
  81: { name: "LIGHT", level: "info", levels: {}, sub: "light", text: "light {on}, level {level}, {mireds} mireds, {mode}", args: [{ name: "on", slot: "detail", bits: 8, show: "enum", values: "onoff" }, { name: "level", slot: "seq", bits: 8, show: "dec" }, { name: "mireds", slot: "src", bits: 16, show: "dec" }, { name: "mode", slot: "peer", bits: 16, show: "enum", values: "colour" }] },
  82: { name: "REPORT", level: "debug", levels: {}, sub: "report", text: "report of {cluster} attribute {attr} = {value} from endpoint {ep}", args: [{ name: "ep", slot: "detail", bits: 8, show: "dec" }, { name: "cluster", slot: "src", bits: 16, show: "cluster" }, { name: "attr", slot: "peer", bits: 16, show: "hex" }, { name: "value", slot: "aux", bits: 32, show: "dec" }] },
  83: { name: "REPORT_HELD", level: "info", levels: {}, sub: "report", text: "report of {cluster} from endpoint {ep} held for bindings {bindings}, their addresses unknown", args: [{ name: "ep", slot: "detail", bits: 8, show: "dec" }, { name: "cluster", slot: "src", bits: 16, show: "cluster" }, { name: "bindings", slot: "peer", bits: 16, show: "hex" }] },
  84: { name: "REPORT_LATE", level: "info", levels: {}, sub: "report", text: "held report of {cluster} attribute {attr} from endpoint {ep} sent to {dst}, its address learnt", args: [{ name: "ep", slot: "detail", bits: 8, show: "dec" }, { name: "cluster", slot: "src", bits: 16, show: "cluster" }, { name: "dst", slot: "peer", bits: 16, show: "addr" }, { name: "attr", slot: "aux", bits: 32, show: "hex" }] },
  88: { name: "OTA_QUERY", level: "debug", levels: {}, sub: "ota", text: "OTA: asks for a newer image", args: [] },
  89: { name: "OTA_START", level: "info", levels: {}, sub: "ota", text: "OTA: downloads version {version}, {kib} KiB, from {at_kib} KiB", args: [{ name: "kib", slot: "src", bits: 16, show: "dec" }, { name: "at_kib", slot: "peer", bits: 16, show: "dec" }, { name: "version", slot: "aux", bits: 32, show: "hex" }] },
  90: { name: "OTA_PROGRESS", level: "info", levels: {}, sub: "ota", text: "OTA: {percent} % ({offset} B)", args: [{ name: "percent", slot: "detail", bits: 8, show: "dec" }, { name: "offset", slot: "aux", bits: 32, show: "dec" }] },
  91: { name: "OTA_END", level: "info", levels: { 0: "error" }, sub: "ota", text: "OTA: downloaded image {good}, upgrade end sent", args: [{ name: "good", slot: "detail", bits: 8, show: "enum", values: "good" }] },
  92: { name: "OTA_WAIT", level: "info", levels: {}, sub: "ota", text: "OTA: the server says upgrade in {seconds} s", args: [{ name: "seconds", slot: "aux", bits: 32, show: "dec" }] },
  93: { name: "OTA_APPLY", level: "warn", levels: {}, sub: "ota", text: "OTA: activates the new image and restarts", args: [] },
  94: { name: "OTA_FAIL", level: "info", levels: { 0: "warn", 1: "warn", 4: "warn" }, sub: "ota", text: "OTA: stops, {why}", args: [{ name: "why", slot: "detail", bits: 8, show: "enum", values: "otafail" }] },
  96: { name: "BOOT", level: "info", levels: {}, sub: "sys", text: "boot after {cause} ({warm} start), power cycle step {step}, factory reset {factory_reset}", args: [{ name: "cause", slot: "detail", bits: 8, show: "enum", values: "reset" }, { name: "warm", slot: "seq", bits: 8, show: "enum", values: "start" }, { name: "step", slot: "src", bits: 16, show: "dec" }, { name: "factory_reset", slot: "peer", bits: 16, show: "enum", values: "onoff" }] },
  97: { name: "LOOP_SLOW", level: "warn", levels: { 1: "error" }, sub: "sys", text: "main loop took {ms} ms (watchdog at {watchdog_ms} ms)", args: [{ name: "late", slot: "detail", bits: 8, show: "dec" }, { name: "ms", slot: "src", bits: 16, show: "dec" }, { name: "watchdog_ms", slot: "peer", bits: 16, show: "dec" }] },
  129: { name: "DIAG_START", level: "info", levels: {}, sub: "sys", text: "stack starts after {cause}, reset {resets}", args: [{ name: "cause", slot: "src", bits: 16, show: "enum", values: "reset" }, { name: "resets", slot: "peer", bits: 16, show: "dec" }] },
  130: { name: "DIAG_UP", level: "info", levels: {}, sub: "net", text: "network up as {short}, parent {parent}", args: [{ name: "short", slot: "src", bits: 16, show: "addr" }, { name: "parent", slot: "peer", bits: 16, show: "addr" }] },
  131: { name: "DIAG_REJOIN", level: "warn", levels: {}, sub: "net", text: "rejoins, {secure}", args: [{ name: "secure", slot: "src", bits: 16, show: "enum", values: "rejoin" }] },
  132: { name: "DIAG_LEFT", level: "warn", levels: {}, sub: "net", text: "left the network as {short}", args: [{ name: "short", slot: "src", bits: 16, show: "addr" }] },
  133: { name: "DIAG_NEIGHBOR_ADDED", level: "info", levels: {}, sub: "nbr", text: "neighbour {short} added, LQI {lqi}", args: [{ name: "short", slot: "src", bits: 16, show: "addr" }, { name: "lqi", slot: "peer", bits: 16, show: "dec" }] },
  134: { name: "DIAG_NEIGHBOR_STALE", level: "warn", levels: {}, sub: "nbr", text: "neighbour {short} silent, LQI {lqi}", args: [{ name: "short", slot: "src", bits: 16, show: "addr" }, { name: "lqi", slot: "peer", bits: 16, show: "dec" }] },
  135: { name: "DIAG_NEIGHBOR_REMOVED", level: "info", levels: {}, sub: "nbr", text: "neighbour {short} removed, LQI {lqi}", args: [{ name: "short", slot: "src", bits: 16, show: "addr" }, { name: "lqi", slot: "peer", bits: 16, show: "dec" }] },
  136: { name: "DIAG_ROUTE_DISCOVERY", level: "info", levels: {}, sub: "route", text: "route discovery for {dst}", args: [{ name: "dst", slot: "src", bits: 16, show: "addr" }] },
  137: { name: "DIAG_STATUS_RX", level: "warn", levels: {}, sub: "net", text: "network status received: {status} about {about}", args: [{ name: "status", slot: "src", bits: 16, show: "enum", values: "nwkstatus" }, { name: "about", slot: "peer", bits: 16, show: "addr" }] },
  138: { name: "DIAG_STATUS_TX", level: "info", levels: {}, sub: "net", text: "network status sent: {status} about {about}", args: [{ name: "status", slot: "src", bits: 16, show: "enum", values: "nwkstatus" }, { name: "about", slot: "peer", bits: 16, show: "addr" }] },
  139: { name: "DIAG_KEY_SWITCH", level: "info", levels: {}, sub: "sec", text: "switched to network key {seq}", args: [{ name: "seq", slot: "src", bits: 16, show: "dec" }] },
  140: { name: "DIAG_CHANNEL", level: "warn", levels: {}, sub: "net", text: "moves to channel {channel}", args: [{ name: "channel", slot: "src", bits: 16, show: "dec" }] },
  141: { name: "DIAG_PAN", level: "warn", levels: {}, sub: "net", text: "PAN identifier now {pan}", args: [{ name: "pan", slot: "src", bits: 16, show: "hex" }] },
  142: { name: "DIAG_CONFLICT", level: "warn", levels: {}, sub: "net", text: "address conflict on {short}", args: [{ name: "short", slot: "src", bits: 16, show: "addr" }] },
  143: { name: "DIAG_BLE_CONNECT", level: "info", levels: {}, sub: "ble", text: "BLE connection {n}", args: [{ name: "n", slot: "src", bits: 16, show: "dec" }] },
  144: { name: "DIAG_BLE_DISCONNECT", level: "info", levels: {}, sub: "ble", text: "BLE disconnection {n}", args: [{ name: "n", slot: "src", bits: 16, show: "dec" }] },
  145: { name: "DIAG_BLE_LOST", level: "warn", levels: {}, sub: "ble", text: "BLE link lost ({n})", args: [{ name: "n", slot: "src", bits: 16, show: "dec" }] },
  146: { name: "DIAG_TX_FAIL", level: "warn", levels: {}, sub: "frame", text: "delivery to {to} failed: {status}", args: [{ name: "to", slot: "src", bits: 16, show: "addr" }, { name: "status", slot: "peer", bits: 16, show: "enum", values: "tx" }] },
  147: { name: "DIAG_IDENTIFY", level: "info", levels: {}, sub: "zcl", text: "identifies itself", args: [] },
};

export const ENUMS: Readonly<Record<string, Readonly<Record<number, string>>>> = {
  state: { 0: "down", 1: "scan", 2: "association poll", 3: "association wait", 4: "waiting for the key", 5: "up", 6: "on its network, rejoining" },
  why: { 0: "boot", 1: "no network yet, tries again in a few seconds", 2: "looking for its network", 3: "back on its network", 4: "next channel", 5: "association request sent", 6: "polled for the response", 7: "associated", 8: "rejoined", 9: "network key", 10: "network restored from NV", 11: "looks for a network to join", 12: "started on its network, rejoins it first", 13: "no parent answered, rejoins again later", 14: "its parent failed it too often in a row, looks for a parent in a scan of its network", 15: "its parent may have forgotten it and it has a frame to send, rejoins it first", 16: "told by its parent to leave and rejoin, looks for a parent in a scan of its network", 17: "its parent left the network, looks for a parent in a scan of its network", 18: "another device has its address: waits for its parent to give it a new one, then rejoins through a scan for one", 19: "its parent speaks under a newer network key, or answers no longer come: rejoins it first, then through the Trust Center" },
  tx: { 0: "ok", 1: "no ACK", 2: "channel busy", 3: "held for a sleepy child", 4: "too long, not sent", 5: "its frame counter not stored in NV, not sent" },
  drop: { 1: "radius spent", 2: "bad source route index", 3: "route reply not ours", 4: "unauthenticated child", 5: "too long to hold", 6: "towards a concentrator, no other router", 7: "no route", 8: "route record with no way on", 9: "failed, reported to nobody", 10: "channel busy", 11: "not acknowledged by the parent (parent link failure)", 12: "its parent may have forgotten it, rejoins first", 13: "no parent: rejoining, or waiting for its next try" },
  held: { 1: "expired", 2: "evicted", 3: "no room" },
  rx: { 1: "replayed frame counter", 2: "bad MIC", 3: "unknown key", 4: "our own frame", 5: "from our address", 6: "not secured", 7: "not in a network", 8: "not a child of ours", 9: "for another device, and an end device relays nothing", 10: "sent by an end device to its parent", 11: "a command for routers only", 12: "a leave request an end device takes only from its parent" },
  bcast: { 1: "dropped, broadcast table full", 2: "sent at once, broadcast queue full" },
  nwkstatus: { 0: "no route", 1: "tree link failure", 2: "link failure", 11: "source route failure", 12: "many-to-one route failure", 13: "address conflict", 19: "unknown command" },
  reset: { 0: "power on", 1: "watchdog", 2: "software" },
  nv: { 1: "Network", 2: "Counters", 3: "Tables", 4: "Children", 5: "Scenes (light)", 6: "Proxy0", 7: "OtaProgress", 8: "Proxy1", 9: "Proxy2", 10: "Proxy3", 11: "Proxy4", 12: "GpKeys", 13: "Children1", 14: "Children2", 15: "Diagnostics", 16: "Boot", 17: "Reports", 18: "Settings (light)", 19: "Sense (light)", 23: "Reports1" },
  bdb: { 0: "success", 1: "in progress", 2: "not capable of the method", 3: "no network found", 4: "target failure", 5: "formation failure", 6: "no identify query response", 7: "binding table full", 8: "no scan response", 9: "not permitted", 10: "trust centre link key exchange failed", 11: "not on a network", 12: "on a network" },
  link: { 0: "up", 1: "searching", 2: "down" },
  flash: { 0: "program", 1: "erase" },
  ble: { 0: "advertising", 1: "connection event", 2: "mesh send", 3: "mesh listen" },
  onoff: { 0: "off", 1: "on" },
  colour: { 0: "hue and saturation", 1: "xy", 2: "colour temperature" },
  route: { 1: "active", 2: "being discovered" },
  rreq: { 0: "the sender is not its neighbour (R22 3.6.3.5.2)", 1: "outgoing cost 0, no link status of the sender lists it (R22 3.6.3.5.2)", 2: "a copy no cheaper than one taken", 3: "no room in the route discovery table" },
  rrep: { 0: "its route is found", 1: "passed on towards the originator", 2: "no discovery of it under way", 3: "no route entry waits for it", 4: "no cheaper than one taken" },
  rejoin: { 0: "unsecured", 1: "secured" },
  start: { 0: "cold", 1: "warm" },
  good: { 0: "bad", 1: "good" },
  childhow: { 0: "associated", 1: "rejoined unsecured", 2: "rejoined secured" },
  device: { 0: "end device", 1: "router" },
  keyhow: { 0: "while joining", 1: "for a key update" },
  keepalive: { 1: "a data poll", 2: "an end device timeout request" },
  tclk: { 0: "received", 1: "refused: the same as the old one", 2: "verified", 3: "given up" },
  otafail: { 0: "no answer to its block requests", 1: "the server aborted", 2: "no image for it", 3: "no server found", 4: "the image does not fit", 5: "the staging area is taken by another transfer" },
};
