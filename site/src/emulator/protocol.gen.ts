// Generated from emulator/rs/web/src/layout.rs by its test protocol_gen_ts_is_current;
// WEBEMU_WRITE_PROTOCOL=1 cargo test --manifest-path emulator/rs/web/Cargo.toml rewrites it.

export const API_VERSION = 11;
export const OBS_LEN = 80;
export const OBS_PINS = 32;

export const O = {
  now: 0,
  cycles: 1,
  resets: 2,
  frames: 3,
  joined: 4,
  short: 5,
  awakeMs: 6,
  sleepMs: 7,
  stallMs: 8,
  rxOnMs: 9,
  txMs: 10,
  pads: 11,
  duty: 15,
  pwmEn: 21,
  dutFrames: 22,
  logBytes: 23,
  pc: 24,
  version: 25,
  records: 26,
  recordsDropped: 27,
  ringBytes: 28,
  logDropped: 29,
  pcapFrames: 30,
  pcapDropped: 31,
  power: 32,
  cause: 33,
  counter: 34,
  upMs: 35,
  planMs: 36,
  planDoneMs: 37,
  planStep: 38,
  planSteps: 39,
  sleep: 40,
  sleepSince: 41,
  wakes: 42,
  wakeAt: 43,
  wakeSource: 44,
  node: 45,
  nodes: 46,
  pins: 48,
} as const;

export const O_LEN = {
  now: 1,
  cycles: 1,
  resets: 1,
  frames: 1,
  joined: 1,
  short: 1,
  awakeMs: 1,
  sleepMs: 1,
  stallMs: 1,
  rxOnMs: 1,
  txMs: 1,
  pads: 4,
  duty: 6,
  pwmEn: 1,
  dutFrames: 1,
  logBytes: 1,
  pc: 1,
  version: 1,
  records: 1,
  recordsDropped: 1,
  ringBytes: 1,
  logDropped: 1,
  pcapFrames: 1,
  pcapDropped: 1,
  power: 1,
  cause: 1,
  counter: 1,
  upMs: 1,
  planMs: 1,
  planDoneMs: 1,
  planStep: 1,
  planSteps: 1,
  sleep: 1,
  sleepSince: 1,
  wakes: 1,
  wakeAt: 1,
  wakeSource: 1,
  node: 1,
  nodes: 1,
  pins: 32,
} as const;

export const O_UNIT = {
  now: "ms",
  cycles: "cycles",
  resets: "count",
  frames: "count",
  joined: "bool",
  short: "address, -1 when not joined",
  awakeMs: "ms",
  sleepMs: "ms",
  stallMs: "ms",
  rxOnMs: "ms",
  txMs: "ms",
  pads: "bits of ports A..D",
  duty: "fraction of PWM0..PWM5",
  pwmEn: "bits of PWM0..PWM5",
  dutFrames: "count",
  logBytes: "bytes",
  pc: "address",
  version: "API version",
  records: "count",
  recordsDropped: "count",
  ringBytes: "bytes",
  logDropped: "bytes",
  pcapFrames: "frames held for sim_pcap, at most PCAP_FRAMES",
  pcapDropped: "frames gone from the pcap ring, the oldest first",
  power: "bool: the TLSR8258 has its supply (ESP32-C3 GPIO0 high on the LILYGO)",
  cause: "what started the chip last (CAUSE)",
  counter: "the firmware's power-on counter in flash (bulb_core::reset::count), -1 when unknown",
  upMs: "ms since the last start, 0 without power",
  planMs: "ms the factory reset's power-ons take, 0 when none runs or waits",
  planDoneMs: "ms of them done, 0 while the last power-on is still counted",
  planStep: "power-ons of the sequence done, 0 while waiting",
  planSteps: "power-ons of the sequence, the last one resets and ends it",
  sleep: "the SLEEP kind the chip is in now, -1 while it runs or stalls",
  sleepSince: "ms, when the sleep it is in began, -1 while it runs or stalls",
  wakes: "count of wakes from a sleep since the page started the image",
  wakeAt: "ms, when it last woke, -1 before the first wake",
  wakeSource: "the WAKE bits of the last wake (analog 0x44), 0 before the first",
  node: "the node these numbers are of, the one sim_select chose",
  nodes: "count of the nodes of the world, the removed ones among them",
  pins: "drive of PA0..PD7, 0..1",
} as const;

export const E = {
  ok: 0,
  noSim: 1,
  image: 2,
  stopped: 3,
  notJoined: 4,
  arg: 5,
  off: 6,
  full: 7,
  cpi: 8,
  ble: 9,
} as const;

export const ACT_LEN = 52;
export const ACT_PINS = 32;
export const METER_STEP_MS = 10.0;

export const A = {
  t: 0,
  offMs: 1,
  awakeMs: 2,
  stallMs: 3,
  slept: 4,
  rxOnMs: 14,
  txModeMs: 15,
  txMs: 16,
  flashProgramMs: 17,
  flashEraseMs: 18,
  txLevel: 19,
  pinDrivenMs: 20,
} as const;

export const A_LEN = {
  t: 1,
  offMs: 1,
  awakeMs: 1,
  stallMs: 1,
  slept: 10,
  rxOnMs: 1,
  txModeMs: 1,
  txMs: 1,
  flashProgramMs: 1,
  flashEraseMs: 1,
  txLevel: 1,
  pinDrivenMs: 32,
} as const;

export const A_UNIT = {
  t: "ms, the emulated time of these totals",
  offMs: "ms without supply",
  awakeMs: "ms the CPU ran (everything powered but sleep and stall)",
  stallMs: "ms the CPU stalled until an interrupt",
  slept: "ms in each SLEEP kind, pads alone then with the 32 k clock running",
  rxOnMs: "ms the receiver was on and the chip awake",
  txModeMs: "ms the radio was in TX mode by its registers",
  txMs: "ms on air of the chip's own frames",
  flashProgramMs: "ms the flash was busy programming",
  flashEraseMs: "ms the flash was busy erasing",
  txLevel: "the TX power level now, as rf_set_power_level writes it (0x80 VANT, 0x3f the level)",
  pinDrivenMs: "ms times the level each of PA0..PD7 was driven at, as an output or by PWM",
} as const;

export const NODES_MAX = 16;
export const NODE_STRIDE = 16;
export const NODES_LEN = 256;
export const NODE_FIRST = 0;
export const NODE_COORD = 1;
export const NODE_NONE = 255;

export const NODE = {
  present: 0,
  kind: 1,
  x: 2,
  y: 3,
  power: 4,
  joined: 5,
  short: 6,
  parent: 7,
  router: 8,
  sleep: 9,
  sent: 10,
  lastSent: 11,
  resets: 12,
} as const;

export const NODE_KIND = {
  device: 0,
  coord: 1,
  router: 2,
  endDevice: 3,
  sleepy: 4,
} as const;

export const LINKS_MAX = 120;
export const LINK_STRIDE = 10;
export const LINKS_LEN = 1201;

export const LINK = {
  a: 0,
  b: 1,
  rssi: 2,
  lqi: 3,
  reach: 4,
  loss: 5,
  heardAb: 6,
  heardBa: 7,
  countAb: 8,
  countBa: 9,
} as const;

export const RADIO = {
  rssiAt1m: -40.0,
  pathExponent: 2.5,
  defaultWalls: 2.0,
  maxWalls: 6.0,
  rssiFloor: -97.0,
  rssiEdgeDb: 6.0,
} as const;

export const SLEEP = {
  suspend: 0,
  deep: 1,
  deep8k: 2,
  deep16k: 3,
  deep32k: 4,
} as const;

export const WAKE_BIT = {
  comparator: 1,
  timer: 2,
  core: 4,
  pin: 8,
} as const;

export const PIN_STRIDE = 8;
export const PWM_STRIDE = 8;
export const PINS_PWM_AT = 256;
export const PINS_LEN = 304;

export const PIN = {
  func: 0,
  mux: 1,
  outLevel: 2,
  level: 3,
  floating: 4,
  pull: 5,
  pwm: 6,
  inverted: 7,
} as const;

export const PWM = {
  enabled: 0,
  inverted: 1,
  max: 2,
  cmp: 3,
  hz: 4,
  duty: 5,
  clockHz: 6,
  held: 7,
} as const;

export const FUNC = {
  gpioIn: 0,
  gpioOut: 1,
  pwm: 2,
  other: 3,
} as const;

export const PULL = {
  none: 0,
  up1M: 1,
  down100k: 2,
  up10k: 3,
} as const;

export const KIND = {
  frame: 1,
  layers: 2,
  world: 3,
  reset: 4,
  joined: 5,
  stopped: 6,
  firmware: 7,
  zcl: 8,
  attrs: 9,
  wake: 10,
  ble: 11,
  bleApp: 12,
} as const;

export const WHO = {
  dut: 0,
  coord: 1,
  peer: 2,
  bulb: 3,
  coord2: 4,
} as const;

export const LAYER = {
  mac: 1,
  nwk: 2,
  nwkPlain: 4,
  aps: 8,
  apsPlain: 16,
  zcl: 32,
} as const;

export const FLAG = {
  macSec: 1,
  macPending: 2,
  macAckReq: 4,
  macPanComp: 8,
  nwkSecured: 1,
  nwkMulticast: 2,
  nwkSourceRoute: 4,
  apsSecured: 1,
  apsAckReq: 2,
  apsFragment: 4,
} as const;

export const ADDR = {
  device: 0,
  group: 1,
} as const;

export const CAUSE = {
  powerOn: 0,
  resetb: 1,
  watchdog: 2,
  software: 3,
} as const;

export const NO_COUNTER = 255;

export const FACTORY = {
  longMs: 6000,
  commitMs: 30000,
  cutMs: 1000,
  shortOnMs: 1000,
  longOnMs: 7500,
  settleMs: 30500,
  planMs: 24000,
  sequence: [false, false, false, true, true],
} as const;

export const ATTR_NONE = 255;
export const ATTRS_TRUNCATED = 1;
export const ATTRS_LEN = 8;
export const ATTR_LEN = 6;
export const PCAP_FRAMES = 10000;
export const FIRMWARE_LEN = 20;
export const WAKE_LEN = 16;
/** The network key of the emulated coordinator: a test key of the emulator, for Wireshark. */
export const NWK_KEY = "01:03:05:07:09:0b:0d:0f:00:02:04:06:08:0a:0c:0d";

export const BLE_OBS_LEN = 24;

export const B = {
  state: 0,
  node: 1,
  cpi: 2,
  cpiMax: 3,
  since: 4,
  intervalMs: 5,
  events: 6,
  missed: 7,
  handles: 8,
  commands: 9,
  notifications: 10,
  statuses: 11,
  statusAt: 12,
  statusFlags: 13,
  statusLevel: 14,
  statusMireds: 15,
  statusHue: 16,
  statusSat: 17,
  statusAddr: 18,
  statusProduct: 19,
  loggedIn: 20,
  addr: 21,
  rssi: 22,
  pending: 23,
} as const;

export const BLE = {
  cpiMax: 3,
  interval: 24,
  scanMs: 400.0,
  connectMs: 15000.0,
  attMs: 3000.0,
} as const;

export const BLE_STATE = {
  none: 0,
  connecting: 1,
  discovering: 2,
  login: 3,
  ready: 4,
  closing: 5,
  closed: 6,
  failed: 7,
} as const;

export const BLE_DIR = {
  toBulb: 0,
  fromBulb: 1,
} as const;

export const BLE_LAYER = {
  link: 0,
  att: 1,
  l2cap: 2,
  smp: 3,
  adv: 4,
} as const;

export const BLE_WHAT = {
  state: 1,
  login: 2,
  command: 3,
  status: 4,
  notify: 5,
  att: 6,
  error: 7,
} as const;

export const BLE_OP = {
  status: 0,
  off: 1,
  on: 2,
  toggle: 3,
  level: 4,
  mireds: 5,
  colour: 6,
  animate: 7,
  still: 8,
  candle: 9,
  steady: 10,
} as const;

export const ADV_FLAG = {
  connectable: 1,
  scanRsp: 2,
  connected: 4,
} as const;

export const BLE_PDU_LEN = 8;
export const NO_EVENT = 4294967295;
export const BLE_APP_LEN = 4;
export const ADV_LEN = 40;
export const NO_MESH = 65535;
export const CHR_LEN = 24;
export const CHR_UUID_MAX = 16;

export const BUF_HEAD_LEN = 16;
export const REC_HEAD_LEN = 16;

export type SlotType = "u8" | "u16" | "u32" | "u64" | "f64" | "bytes";
export interface Slot {
  readonly at: number;
  readonly ty: SlotType;
}

export const BUF_HEAD = {
  count: { at: 0, ty: "u32" },
  dropped: { at: 4, ty: "u32" },
  firstSeq: { at: 8, ty: "u32" },
  bytes: { at: 12, ty: "u32" },
} as const;

export const REC_HEAD = {
  kind: { at: 0, ty: "u8" },
  node: { at: 1, ty: "u8" },
  len: { at: 2, ty: "u16" },
  seq: { at: 4, ty: "u32" },
  t: { at: 8, ty: "f64" },
} as const;

export const FRAME = {
  t1: { at: 0, ty: "f64" },
  ch: { at: 8, ty: "u8" },
  who: { at: 9, ty: "u8" },
  whoIndex: { at: 10, ty: "u8" },
  psduLen: { at: 11, ty: "u8" },
  psdu: { at: 12, ty: "bytes" },
} as const;

export const LAYERS = {
  frame: { at: 0, ty: "u32" },
  layers: { at: 4, ty: "u8" },
  macType: { at: 5, ty: "u8" },
  macSeq: { at: 6, ty: "u8" },
  macFlags: { at: 7, ty: "u8" },
  macDstMode: { at: 8, ty: "u8" },
  macSrcMode: { at: 9, ty: "u8" },
  macDstPan: { at: 10, ty: "u16" },
  macDst: { at: 12, ty: "u64" },
  macSrc: { at: 20, ty: "u64" },
  macSrcPan: { at: 28, ty: "u16" },
  nwkType: { at: 30, ty: "u8" },
  nwkCmd: { at: 31, ty: "u8" },
  nwkDst: { at: 32, ty: "u16" },
  nwkSrc: { at: 34, ty: "u16" },
  nwkRadius: { at: 36, ty: "u8" },
  nwkSeq: { at: 37, ty: "u8" },
  nwkFlags: { at: 38, ty: "u8" },
  apsType: { at: 39, ty: "u8" },
  apsCounter: { at: 40, ty: "u8" },
  apsDstEp: { at: 41, ty: "u8" },
  apsSrcEp: { at: 42, ty: "u8" },
  apsCmd: { at: 43, ty: "u8" },
  apsCluster: { at: 44, ty: "u16" },
  apsProfile: { at: 46, ty: "u16" },
  apsGroup: { at: 48, ty: "u16" },
  apsFlags: { at: 50, ty: "u8" },
  zclFc: { at: 51, ty: "u8" },
  zclSeq: { at: 52, ty: "u8" },
  zclCmd: { at: 53, ty: "u8" },
  zclMfg: { at: 54, ty: "u16" },
  payloadLen: { at: 56, ty: "u8" },
  macPayloadLen: { at: 57, ty: "u8" },
  nwkPayloadLen: { at: 58, ty: "u8" },
  apsPayloadLen: { at: 59, ty: "u8" },
  payload: { at: 60, ty: "bytes" },
} as const;

export const RESET = {
  resets: { at: 0, ty: "u32" },
  cause: { at: 4, ty: "u8" },
  counter: { at: 5, ty: "u8" },
} as const;

export const JOINED = {
  short: { at: 0, ty: "u16" },
  ext: { at: 2, ty: "u64" },
} as const;

export const WORLD = {
  text: { at: 0, ty: "bytes" },
} as const;

export const STOPPED = {
  text: { at: 0, ty: "bytes" },
} as const;

export const FIRMWARE = {
  kind: { at: 0, ty: "u8" },
  detail: { at: 1, ty: "u8" },
  seq: { at: 2, ty: "u8" },
  src: { at: 4, ty: "u16" },
  peer: { at: 6, ty: "u16" },
  aux: { at: 8, ty: "u32" },
  lost: { at: 12, ty: "u32" },
  tick: { at: 16, ty: "u32" },
} as const;

export const ZCL = {
  src: { at: 0, ty: "u16" },
  srcEp: { at: 2, ty: "u8" },
  dstEp: { at: 3, ty: "u8" },
  cluster: { at: 4, ty: "u16" },
  profile: { at: 6, ty: "u16" },
  fc: { at: 8, ty: "u8" },
  seq: { at: 9, ty: "u8" },
  cmd: { at: 10, ty: "u8" },
  mfg: { at: 12, ty: "u16" },
  payload: { at: 14, ty: "bytes" },
} as const;

export const ATTRS = {
  frame: { at: 0, ty: "u32" },
  count: { at: 4, ty: "u8" },
  status: { at: 5, ty: "u8" },
  ofCmd: { at: 6, ty: "u8" },
  flags: { at: 7, ty: "u8" },
  entries: { at: 8, ty: "bytes" },
} as const;

export const ATTR = {
  attr: { at: 0, ty: "u16" },
  status: { at: 2, ty: "u8" },
  type: { at: 3, ty: "u8" },
  dir: { at: 4, ty: "u8" },
  len: { at: 5, ty: "u8" },
  value: { at: 6, ty: "bytes" },
} as const;

export const WAKE = {
  source: { at: 0, ty: "u8" },
  sleep: { at: 1, ty: "u8" },
  from: { at: 8, ty: "f64" },
} as const;

export const BLE_PDU = {
  dir: { at: 0, ty: "u8" },
  layer: { at: 1, ty: "u8" },
  ch: { at: 2, ty: "u8" },
  event: { at: 4, ty: "u32" },
  text: { at: 8, ty: "bytes" },
} as const;

export const BLE_APP = {
  what: { at: 0, ty: "u8" },
  op: { at: 1, ty: "u8" },
  handle: { at: 2, ty: "u16" },
  data: { at: 4, ty: "bytes" },
} as const;

export const ADV = {
  node: { at: 0, ty: "u8" },
  flags: { at: 1, ty: "u8" },
  nameLen: { at: 2, ty: "u8" },
  product: { at: 4, ty: "u16" },
  mesh: { at: 6, ty: "u16" },
  count: { at: 8, ty: "u32" },
  addr: { at: 16, ty: "u64" },
  t: { at: 24, ty: "f64" },
  rssi: { at: 32, ty: "f64" },
  name: { at: 40, ty: "bytes" },
} as const;

export const CHR = {
  handle: { at: 0, ty: "u16" },
  props: { at: 2, ty: "u8" },
  role: { at: 3, ty: "u8" },
  uuidLen: { at: 4, ty: "u8" },
  uuid: { at: 8, ty: "bytes" },
} as const;
