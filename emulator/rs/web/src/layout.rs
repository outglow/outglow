use std::fmt::Write as _;

pub const API_VERSION: u32 = 11;

pub const OBS_LEN: usize = 80;
pub const OBS_PINS: usize = 32;

pub const O_NOW: usize = 0;
pub const O_CYCLES: usize = 1;
pub const O_RESETS: usize = 2;
pub const O_FRAMES: usize = 3;
pub const O_JOINED: usize = 4;
pub const O_SHORT: usize = 5;
pub const O_AWAKE_MS: usize = 6;
pub const O_SLEEP_MS: usize = 7;
pub const O_STALL_MS: usize = 8;
pub const O_RX_ON_MS: usize = 9;
pub const O_TX_MS: usize = 10;
pub const O_PADS: usize = 11;
pub const O_DUTY: usize = 15;
pub const O_PWM_EN: usize = 21;
pub const O_DUT_FRAMES: usize = 22;
pub const O_LOG_BYTES: usize = 23;
pub const O_PC: usize = 24;
pub const O_VERSION: usize = 25;
pub const O_RECORDS: usize = 26;
pub const O_RECORDS_DROPPED: usize = 27;
pub const O_RING_BYTES: usize = 28;
pub const O_LOG_DROPPED: usize = 29;
pub const O_PCAP_FRAMES: usize = 30;
pub const O_PCAP_DROPPED: usize = 31;
pub const O_POWER: usize = 32;
pub const O_CAUSE: usize = 33;
pub const O_COUNTER: usize = 34;
pub const O_UP_MS: usize = 35;
pub const O_PLAN_MS: usize = 36;
pub const O_PLAN_DONE_MS: usize = 37;
pub const O_PLAN_STEP: usize = 38;
pub const O_PLAN_STEPS: usize = 39;
pub const O_SLEEP: usize = 40;
pub const O_SLEEP_SINCE: usize = 41;
pub const O_WAKES: usize = 42;
pub const O_WAKE_AT: usize = 43;
pub const O_WAKE_SOURCE: usize = 44;
pub const O_NODE: usize = 45;
pub const O_NODES: usize = 46;
pub const O_PINS: usize = OBS_LEN - OBS_PINS;

pub struct Field {
    pub name: &'static str,
    pub index: usize,
    pub len: usize,
    pub unit: &'static str,
}

const fn f(name: &'static str, index: usize, len: usize, unit: &'static str) -> Field {
    Field { name, index, len, unit }
}

pub const OBS: [Field; 40] = [
    f("now", O_NOW, 1, "ms"),
    f("cycles", O_CYCLES, 1, "cycles"),
    f("resets", O_RESETS, 1, "count"),
    f("frames", O_FRAMES, 1, "count"),
    f("joined", O_JOINED, 1, "bool"),
    f("short", O_SHORT, 1, "address, -1 when not joined"),
    f("awakeMs", O_AWAKE_MS, 1, "ms"),
    f("sleepMs", O_SLEEP_MS, 1, "ms"),
    f("stallMs", O_STALL_MS, 1, "ms"),
    f("rxOnMs", O_RX_ON_MS, 1, "ms"),
    f("txMs", O_TX_MS, 1, "ms"),
    f("pads", O_PADS, 4, "bits of ports A..D"),
    f("duty", O_DUTY, 6, "fraction of PWM0..PWM5"),
    f("pwmEn", O_PWM_EN, 1, "bits of PWM0..PWM5"),
    f("dutFrames", O_DUT_FRAMES, 1, "count"),
    f("logBytes", O_LOG_BYTES, 1, "bytes"),
    f("pc", O_PC, 1, "address"),
    f("version", O_VERSION, 1, "API version"),
    f("records", O_RECORDS, 1, "count"),
    f("recordsDropped", O_RECORDS_DROPPED, 1, "count"),
    f("ringBytes", O_RING_BYTES, 1, "bytes"),
    f("logDropped", O_LOG_DROPPED, 1, "bytes"),
    f("pcapFrames", O_PCAP_FRAMES, 1, "frames held for sim_pcap, at most PCAP_FRAMES"),
    f("pcapDropped", O_PCAP_DROPPED, 1, "frames gone from the pcap ring, the oldest first"),
    f("power", O_POWER, 1, "bool: the TLSR8258 has its supply (ESP32-C3 GPIO0 high on the LILYGO)"),
    f("cause", O_CAUSE, 1, "what started the chip last (CAUSE)"),
    f("counter", O_COUNTER, 1, "the firmware's power-on counter in flash (bulb_core::reset::count), -1 when unknown"),
    f("upMs", O_UP_MS, 1, "ms since the last start, 0 without power"),
    f("planMs", O_PLAN_MS, 1, "ms the factory reset's power-ons take, 0 when none runs or waits"),
    f("planDoneMs", O_PLAN_DONE_MS, 1, "ms of them done, 0 while the last power-on is still counted"),
    f("planStep", O_PLAN_STEP, 1, "power-ons of the sequence done, 0 while waiting"),
    f("planSteps", O_PLAN_STEPS, 1, "power-ons of the sequence, the last one resets and ends it"),
    f("sleep", O_SLEEP, 1, "the SLEEP kind the chip is in now, -1 while it runs or stalls"),
    f("sleepSince", O_SLEEP_SINCE, 1, "ms, when the sleep it is in began, -1 while it runs or stalls"),
    f("wakes", O_WAKES, 1, "count of wakes from a sleep since the page started the image"),
    f("wakeAt", O_WAKE_AT, 1, "ms, when it last woke, -1 before the first wake"),
    f("wakeSource", O_WAKE_SOURCE, 1, "the WAKE bits of the last wake (analog 0x44), 0 before the first"),
    f("node", O_NODE, 1, "the node these numbers are of, the one sim_select chose"),
    f("nodes", O_NODES, 1, "count of the nodes of the world, the removed ones among them"),
    f("pins", O_PINS, OBS_PINS, "drive of PA0..PD7, 0..1"),
];

pub const PIN_STRIDE: usize = 8;
pub const PWM_STRIDE: usize = 8;
pub const PWM_CHANNELS: usize = 6;
pub const PINS_PWM_AT: usize = OBS_PINS * PIN_STRIDE;
pub const PINS_LEN: usize = PINS_PWM_AT + PWM_CHANNELS * PWM_STRIDE;

pub const F_GPIO_IN: u8 = 0;
pub const F_GPIO_OUT: u8 = 1;
pub const F_PWM: u8 = 2;
pub const F_OTHER: u8 = 3;

pub const FUNCS: [(&str, u8); 4] = [("gpioIn", F_GPIO_IN), ("gpioOut", F_GPIO_OUT), ("pwm", F_PWM), ("other", F_OTHER)];
pub const PULLS: [(&str, u8); 4] = [("none", 0), ("up1M", 1), ("down100k", 2), ("up10k", 3)];

pub const PIN: [Field; 8] = [
    f("func", 0, 1, "gpioIn, gpioOut, pwm or other (FUNC)"),
    f("mux", 1, 1, "the pin's mux value 0..3"),
    f("outLevel", 2, 1, "the GPIO output register, 0 or 1"),
    f("level", 3, 1, "the pad's level as the chip reads it, 0 or 1"),
    f("floating", 4, 1, "bool: nothing drives or pulls the pad"),
    f("pull", 5, 1, "the analog pull setting (PULL)"),
    f("pwm", 6, 1, "the PWM channel of the pin, -1 when none"),
    f("inverted", 7, 1, "bool: the PWM output is the inverted one (_N)"),
];

pub const PWM: [Field; 8] = [
    f("enabled", 0, 1, "bool"),
    f("inverted", 1, 1, "bool: the channel's polarity bit (0x784)"),
    f("max", 2, 1, "period in PWM clock ticks"),
    f("cmp", 3, 1, "compare value in PWM clock ticks"),
    f("hz", 4, 1, "frequency of the period, Hz"),
    f("duty", 5, 1, "fraction of the period the channel is high, after its polarity"),
    f("clockHz", 6, 1, "the PWM clock, Hz"),
    f("held", 7, 1, "unused, 0"),
];

pub const ACT_PINS: usize = 32;
pub const SLEEP_KINDS: usize = 5;

pub const A_T: usize = 0;
pub const A_OFF_MS: usize = 1;
pub const A_AWAKE_MS: usize = 2;
pub const A_STALL_MS: usize = 3;
pub const A_SLEPT: usize = 4;
pub const A_RX_ON_MS: usize = A_SLEPT + 2 * SLEEP_KINDS;
pub const A_TX_MODE_MS: usize = A_RX_ON_MS + 1;
pub const A_TX_MS: usize = A_TX_MODE_MS + 1;
pub const A_FLASH_PROGRAM_MS: usize = A_TX_MS + 1;
pub const A_FLASH_ERASE_MS: usize = A_FLASH_PROGRAM_MS + 1;
pub const A_TX_LEVEL: usize = A_FLASH_ERASE_MS + 1;
pub const A_PIN_DRIVEN_MS: usize = A_TX_LEVEL + 1;
pub const ACT_LEN: usize = A_PIN_DRIVEN_MS + ACT_PINS;

pub const ACT: [Field; 12] = [
    f("t", A_T, 1, "ms, the emulated time of these totals"),
    f("offMs", A_OFF_MS, 1, "ms without supply"),
    f("awakeMs", A_AWAKE_MS, 1, "ms the CPU ran (everything powered but sleep and stall)"),
    f("stallMs", A_STALL_MS, 1, "ms the CPU stalled until an interrupt"),
    f("slept", A_SLEPT, 2 * SLEEP_KINDS, "ms in each SLEEP kind, pads alone then with the 32 k clock running"),
    f("rxOnMs", A_RX_ON_MS, 1, "ms the receiver was on and the chip awake"),
    f("txModeMs", A_TX_MODE_MS, 1, "ms the radio was in TX mode by its registers"),
    f("txMs", A_TX_MS, 1, "ms on air of the chip's own frames"),
    f("flashProgramMs", A_FLASH_PROGRAM_MS, 1, "ms the flash was busy programming"),
    f("flashEraseMs", A_FLASH_ERASE_MS, 1, "ms the flash was busy erasing"),
    f("txLevel", A_TX_LEVEL, 1, "the TX power level now, as rf_set_power_level writes it (0x80 VANT, 0x3f the level)"),
    f("pinDrivenMs", A_PIN_DRIVEN_MS, ACT_PINS, "ms times the level each of PA0..PD7 was driven at, as an output or by PWM"),
];

pub const NODES_MAX: usize = 16;
pub const NODE_FIRST: u8 = 0;
pub const NODE_COORD: u8 = 1;

pub const N_DEVICE: u8 = 0;
pub const N_COORD: u8 = 1;
pub const N_ROUTER: u8 = 2;
pub const N_END_DEVICE: u8 = 3;
pub const N_SLEEPY: u8 = 4;

pub const NODE_KINDS: [(&str, u8); 5] =
    [("device", N_DEVICE), ("coord", N_COORD), ("router", N_ROUTER), ("endDevice", N_END_DEVICE), ("sleepy", N_SLEEPY)];

pub const NODE_STRIDE: usize = 16;
pub const NODES_LEN: usize = NODES_MAX * NODE_STRIDE;

pub const NODE: [Field; 13] = [
    f("present", 0, 1, "bool: the node is in the world (a removed one is switched off and off the air)"),
    f("kind", 1, 1, "NODE_KIND"),
    f("x", 2, 1, "m"),
    f("y", 3, 1, "m"),
    f("power", 4, 1, "bool"),
    f("joined", 5, 1, "bool: in the coordinator's network"),
    f("short", 6, 1, "address, -1 when not joined"),
    f("parent", 7, 1, "the short address of its parent, -1 when none is known"),
    f("router", 8, 1, "1 a router or the coordinator, 0 an end device, -1 not known yet"),
    f("sleep", 9, 1, "the SLEEP kind an emulated chip is in now, -1 while it runs"),
    f("sent", 10, 1, "count of frames it sent"),
    f("lastSent", 11, 1, "ms, when it last began to send, -1 before"),
    f("resets", 12, 1, "count of restarts of an emulated chip"),
];

pub const LINKS_MAX: usize = NODES_MAX * (NODES_MAX - 1) / 2;
pub const LINK_STRIDE: usize = 10;
pub const LINKS_LEN: usize = 1 + LINKS_MAX * LINK_STRIDE;

pub const LINK: [Field; 10] = [
    f("a", 0, 1, "node"),
    f("b", 1, 1, "node, above a"),
    f("rssi", 2, 1, "dBm one hears of the other by the model of the places"),
    f("lqi", 3, 1, "the LQI our firmware makes of that RSSI"),
    f("reach", 4, 1, "0 out of reach, 1 at the edge (frames lost), 2 in reach"),
    f("loss", 5, 1, "share of frames lost at that RSSI"),
    f("heardAb", 6, 1, "ms, when b last heard a frame of a, -1 never"),
    f("heardBa", 7, 1, "ms, when a last heard a frame of b, -1 never"),
    f("countAb", 8, 1, "frames of a b heard"),
    f("countBa", 9, 1, "frames of b a heard"),
];

pub const RSSI_AT_1M: f64 = -40.0;
pub const PATH_EXPONENT: f64 = 2.5;
pub const DEFAULT_WALLS: f64 = 2.0;
pub const MAX_WALLS: f64 = 6.0;
pub const RSSI_FLOOR: f64 = -97.0;
pub const RSSI_EDGE_DB: f64 = 6.0;

pub const SLEEPS: [(&str, u8); SLEEP_KINDS] = [("suspend", 0), ("deep", 1), ("deep8k", 2), ("deep16k", 3), ("deep32k", 4)];

pub const E_OK: i32 = 0;
pub const E_NO_SIM: i32 = 1;
pub const E_IMAGE: i32 = 2;
pub const E_STOPPED: i32 = 3;
pub const E_NOT_JOINED: i32 = 4;
pub const E_ARG: i32 = 5;

pub const E_OFF: i32 = 6;

pub const E_FULL: i32 = 7;

pub const E_CPI: i32 = 8;

pub const E_BLE: i32 = 9;

pub const ERRORS: [(&str, i32); 10] = [
    ("ok", E_OK),
    ("noSim", E_NO_SIM),
    ("image", E_IMAGE),
    ("stopped", E_STOPPED),
    ("notJoined", E_NOT_JOINED),
    ("arg", E_ARG),
    ("off", E_OFF),
    ("full", E_FULL),
    ("cpi", E_CPI),
    ("ble", E_BLE),
];

pub const C_POWER_ON: u8 = 0;
pub const C_RESETB: u8 = 1;
pub const C_WATCHDOG: u8 = 2;
pub const C_SOFTWARE: u8 = 3;

pub const CAUSES: [(&str, u8); 4] = [("powerOn", C_POWER_ON), ("resetb", C_RESETB), ("watchdog", C_WATCHDOG), ("software", C_SOFTWARE)];

pub const NO_COUNTER: u8 = 0xFF;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    U8,
    U16,
    U32,
    U64,
    F64,
    Bytes,
}

impl Ty {
    pub const fn size(self) -> usize {
        match self {
            Ty::U8 => 1,
            Ty::U16 => 2,
            Ty::U32 => 4,
            Ty::U64 | Ty::F64 => 8,
            Ty::Bytes => 0,
        }
    }

    fn ts(self) -> &'static str {
        match self {
            Ty::U8 => "u8",
            Ty::U16 => "u16",
            Ty::U32 => "u32",
            Ty::U64 => "u64",
            Ty::F64 => "f64",
            Ty::Bytes => "bytes",
        }
    }
}

pub struct Slot {
    pub name: &'static str,
    pub at: usize,
    pub ty: Ty,
}

const fn s(name: &'static str, at: usize, ty: Ty) -> Slot {
    Slot { name, at, ty }
}

pub const BUF_HEAD: [Slot; 4] = [s("count", 0, Ty::U32), s("dropped", 4, Ty::U32), s("firstSeq", 8, Ty::U32), s("bytes", 12, Ty::U32)];
pub const BUF_HEAD_LEN: usize = 16;

pub const REC_HEAD: [Slot; 5] = [s("kind", 0, Ty::U8), s("node", 1, Ty::U8), s("len", 2, Ty::U16), s("seq", 4, Ty::U32), s("t", 8, Ty::F64)];
pub const NODE_NONE: u8 = 0xFF;
pub const REC_HEAD_LEN: usize = 16;

pub const K_FRAME: u8 = 1;
pub const K_LAYERS: u8 = 2;
pub const K_WORLD: u8 = 3;
pub const K_RESET: u8 = 4;
pub const K_JOINED: u8 = 5;
pub const K_STOPPED: u8 = 6;
pub const K_FIRMWARE: u8 = 7;
pub const K_ZCL: u8 = 8;
pub const K_ATTRS: u8 = 9;
pub const K_WAKE: u8 = 10;
pub const K_BLE: u8 = 11;
pub const K_BLE_APP: u8 = 12;

pub const KINDS: [(&str, u8); 12] = [
    ("frame", K_FRAME),
    ("layers", K_LAYERS),
    ("world", K_WORLD),
    ("reset", K_RESET),
    ("joined", K_JOINED),
    ("stopped", K_STOPPED),
    ("firmware", K_FIRMWARE),
    ("zcl", K_ZCL),
    ("attrs", K_ATTRS),
    ("wake", K_WAKE),
    ("ble", K_BLE),
    ("bleApp", K_BLE_APP),
];

pub const WHO: [(&str, u8); 5] = [("dut", 0), ("coord", 1), ("peer", 2), ("bulb", 3), ("coord2", 4)];

pub const FRAME: [Slot; 6] = [
    s("t1", 0, Ty::F64),
    s("ch", 8, Ty::U8),
    s("who", 9, Ty::U8),
    s("whoIndex", 10, Ty::U8),
    s("psduLen", 11, Ty::U8),
    s("psdu", 12, Ty::Bytes),
];
pub const FRAME_LEN: usize = 12;

pub const L_MAC: u8 = 1;
pub const L_NWK: u8 = 2;
pub const L_NWK_PLAIN: u8 = 4;
pub const L_APS: u8 = 8;
pub const L_APS_PLAIN: u8 = 16;
pub const L_ZCL: u8 = 32;

pub const LAYER_BITS: [(&str, u8); 6] =
    [("mac", L_MAC), ("nwk", L_NWK), ("nwkPlain", L_NWK_PLAIN), ("aps", L_APS), ("apsPlain", L_APS_PLAIN), ("zcl", L_ZCL)];

pub const LAYERS: [Slot; 36] = [
    s("frame", 0, Ty::U32),
    s("layers", 4, Ty::U8),
    s("macType", 5, Ty::U8),
    s("macSeq", 6, Ty::U8),
    s("macFlags", 7, Ty::U8),
    s("macDstMode", 8, Ty::U8),
    s("macSrcMode", 9, Ty::U8),
    s("macDstPan", 10, Ty::U16),
    s("macDst", 12, Ty::U64),
    s("macSrc", 20, Ty::U64),
    s("macSrcPan", 28, Ty::U16),
    s("nwkType", 30, Ty::U8),
    s("nwkCmd", 31, Ty::U8),
    s("nwkDst", 32, Ty::U16),
    s("nwkSrc", 34, Ty::U16),
    s("nwkRadius", 36, Ty::U8),
    s("nwkSeq", 37, Ty::U8),
    s("nwkFlags", 38, Ty::U8),
    s("apsType", 39, Ty::U8),
    s("apsCounter", 40, Ty::U8),
    s("apsDstEp", 41, Ty::U8),
    s("apsSrcEp", 42, Ty::U8),
    s("apsCmd", 43, Ty::U8),
    s("apsCluster", 44, Ty::U16),
    s("apsProfile", 46, Ty::U16),
    s("apsGroup", 48, Ty::U16),
    s("apsFlags", 50, Ty::U8),
    s("zclFc", 51, Ty::U8),
    s("zclSeq", 52, Ty::U8),
    s("zclCmd", 53, Ty::U8),
    s("zclMfg", 54, Ty::U16),
    s("payloadLen", 56, Ty::U8),
    s("macPayloadLen", 57, Ty::U8),
    s("nwkPayloadLen", 58, Ty::U8),
    s("apsPayloadLen", 59, Ty::U8),
    s("payload", 60, Ty::Bytes),
];
pub const LAYERS_LEN: usize = 60;

pub const MAC_SEC: u8 = 1;
pub const MAC_PENDING: u8 = 2;
pub const MAC_ACK_REQ: u8 = 4;
pub const MAC_PAN_COMP: u8 = 8;
pub const NWK_SECURED: u8 = 1;
pub const NWK_MULTICAST: u8 = 2;
pub const NWK_SOURCE_ROUTE: u8 = 4;
pub const APS_SECURED: u8 = 1;
pub const APS_ACK_REQ: u8 = 2;
pub const APS_FRAGMENT: u8 = 4;

pub const FLAGS: [(&str, u8); 10] = [
    ("macSec", MAC_SEC),
    ("macPending", MAC_PENDING),
    ("macAckReq", MAC_ACK_REQ),
    ("macPanComp", MAC_PAN_COMP),
    ("nwkSecured", NWK_SECURED),
    ("nwkMulticast", NWK_MULTICAST),
    ("nwkSourceRoute", NWK_SOURCE_ROUTE),
    ("apsSecured", APS_SECURED),
    ("apsAckReq", APS_ACK_REQ),
    ("apsFragment", APS_FRAGMENT),
];

pub const ZCL: [Slot; 10] = [
    s("src", 0, Ty::U16),
    s("srcEp", 2, Ty::U8),
    s("dstEp", 3, Ty::U8),
    s("cluster", 4, Ty::U16),
    s("profile", 6, Ty::U16),
    s("fc", 8, Ty::U8),
    s("seq", 9, Ty::U8),
    s("cmd", 10, Ty::U8),
    s("mfg", 12, Ty::U16),
    s("payload", 14, Ty::Bytes),
];
pub const ZCL_LEN: usize = 14;

pub const ADDR_DEVICE: u8 = 0;
pub const ADDR_GROUP: u8 = 1;
pub const ADDRS: [(&str, u8); 2] = [("device", ADDR_DEVICE), ("group", ADDR_GROUP)];

pub const ATTR_NONE: u8 = 0xFF;
pub const ATTRS_TRUNCATED: u8 = 1;

pub const ATTRS: [Slot; 6] = [
    s("frame", 0, Ty::U32),
    s("count", 4, Ty::U8),
    s("status", 5, Ty::U8),
    s("ofCmd", 6, Ty::U8),
    s("flags", 7, Ty::U8),
    s("entries", 8, Ty::Bytes),
];
pub const ATTRS_LEN: usize = 8;

pub const ATTR: [Slot; 6] = [
    s("attr", 0, Ty::U16),
    s("status", 2, Ty::U8),
    s("type", 3, Ty::U8),
    s("dir", 4, Ty::U8),
    s("len", 5, Ty::U8),
    s("value", 6, Ty::Bytes),
];
pub const ATTR_LEN: usize = 6;

pub const PCAP_FRAMES: usize = 10_000;
pub const PSDU_MAX: usize = 127;

pub const RESET: [Slot; 3] = [s("resets", 0, Ty::U32), s("cause", 4, Ty::U8), s("counter", 5, Ty::U8)];
pub const RESET_LEN: usize = 6;
pub const JOINED: [Slot; 2] = [s("short", 0, Ty::U16), s("ext", 2, Ty::U64)];
pub const TEXT: [Slot; 1] = [s("text", 0, Ty::Bytes)];

pub const FIRMWARE: [Slot; 8] = [
    s("kind", 0, Ty::U8),
    s("detail", 1, Ty::U8),
    s("seq", 2, Ty::U8),
    s("src", 4, Ty::U16),
    s("peer", 6, Ty::U16),
    s("aux", 8, Ty::U32),
    s("lost", 12, Ty::U32),
    s("tick", 16, Ty::U32),
];
pub const FIRMWARE_LEN: usize = 20;

pub const WAKE: [Slot; 3] = [s("source", 0, Ty::U8), s("sleep", 1, Ty::U8), s("from", 8, Ty::F64)];
pub const WAKE_LEN: usize = 16;

pub const W_COMPARATOR: u8 = 1;
pub const W_TIMER: u8 = 2;
pub const W_CORE: u8 = 4;
pub const W_PIN: u8 = 8;

pub const WAKE_BITS: [(&str, u8); 4] = [("comparator", W_COMPARATOR), ("timer", W_TIMER), ("core", W_CORE), ("pin", W_PIN)];

pub const BLE_CPI_MAX: i64 = 3;
pub const BLE_INTERVAL: i64 = 24;
pub const BLE_SCAN_MS: f64 = 400.0;
pub const BLE_CONNECT_MS: f64 = 15_000.0;
pub const BLE_ATT_MS: f64 = 3_000.0;

pub const BS_NONE: u8 = 0;
pub const BS_CONNECTING: u8 = 1;
pub const BS_DISCOVERING: u8 = 2;
pub const BS_LOGIN: u8 = 3;
pub const BS_READY: u8 = 4;
pub const BS_CLOSING: u8 = 5;
pub const BS_CLOSED: u8 = 6;
pub const BS_FAILED: u8 = 7;

pub const BLE_STATES: [(&str, u8); 8] = [
    ("none", BS_NONE),
    ("connecting", BS_CONNECTING),
    ("discovering", BS_DISCOVERING),
    ("login", BS_LOGIN),
    ("ready", BS_READY),
    ("closing", BS_CLOSING),
    ("closed", BS_CLOSED),
    ("failed", BS_FAILED),
];

pub const B_STATE: usize = 0;
pub const B_NODE: usize = 1;
pub const B_CPI: usize = 2;
pub const B_CPI_MAX: usize = 3;
pub const B_SINCE: usize = 4;
pub const B_INTERVAL_MS: usize = 5;
pub const B_EVENTS: usize = 6;
pub const B_MISSED: usize = 7;
pub const B_HANDLES: usize = 8;
pub const B_COMMANDS: usize = 9;
pub const B_NOTIFICATIONS: usize = 10;
pub const B_STATUSES: usize = 11;
pub const B_STATUS_AT: usize = 12;
pub const B_STATUS_FLAGS: usize = 13;
pub const B_STATUS_LEVEL: usize = 14;
pub const B_STATUS_MIREDS: usize = 15;
pub const B_STATUS_HUE: usize = 16;
pub const B_STATUS_SAT: usize = 17;
pub const B_STATUS_ADDR: usize = 18;
pub const B_STATUS_PRODUCT: usize = 19;
pub const B_LOGGED_IN: usize = 20;
pub const B_ADDR: usize = 21;
pub const B_RSSI: usize = 22;
pub const B_PENDING: usize = 23;
pub const BLE_OBS_LEN: usize = 24;

pub const BLE_OBS: [Field; 24] = [
    f("state", B_STATE, 1, "BLE_STATE of the page's central"),
    f("node", B_NODE, 1, "the node it is connected to (or connecting, or was), -1 before the first"),
    f("cpi", B_CPI, 1, "the world's cpi"),
    f("cpiMax", B_CPI_MAX, 1, "the highest cpi BLE connection events keep their windows at"),
    f("since", B_SINCE, 1, "ms, when the central came to this state"),
    f("intervalMs", B_INTERVAL_MS, 1, "ms, the connection interval"),
    f("events", B_EVENTS, 1, "count of connection events of the central"),
    f("missed", B_MISSED, 1, "count of its packets the peripheral missed"),
    f("handles", B_HANDLES, 1, "count of the characteristics discovered (sim_ble_gatt)"),
    f("commands", B_COMMANDS, 1, "count of the app's commands written"),
    f("notifications", B_NOTIFICATIONS, 1, "count of notifications received"),
    f("statuses", B_STATUSES, 1, "count of the app's status notifications (0x80) received"),
    f("statusAt", B_STATUS_AT, 1, "ms, when the last status came, -1 before the first"),
    f("statusFlags", B_STATUS_FLAGS, 1, "its flags: bit 0 on, 1 hue and saturation, 2 the hue turns, 4 candle"),
    f("statusLevel", B_STATUS_LEVEL, 1, "its level 0..254"),
    f("statusMireds", B_STATUS_MIREDS, 1, "its colour temperature in mireds, 65535 when none is shown"),
    f("statusHue", B_STATUS_HUE, 1, "its hue 0..254, 255 when none is shown"),
    f("statusSat", B_STATUS_SAT, 1, "its saturation 0..254, 255 when none is shown"),
    f("statusAddr", B_STATUS_ADDR, 1, "the bulb's mesh address in it"),
    f("statusProduct", B_STATUS_PRODUCT, 1, "the BLE product in it"),
    f("loggedIn", B_LOGGED_IN, 1, "bool: the mesh login gave a session key"),
    f("addr", B_ADDR, 1, "the bulb's BLE address as a 48-bit number, -1 when not known"),
    f("rssi", B_RSSI, 1, "dBm the phone hears the bulb at by the model of the places (the phone stands at the coordinator)"),
    f("pending", B_PENDING, 1, "count of ATT requests waiting for their response"),
];

pub const BD_TO_BULB: u8 = 0;
pub const BD_FROM_BULB: u8 = 1;
pub const BLE_DIRS: [(&str, u8); 2] = [("toBulb", BD_TO_BULB), ("fromBulb", BD_FROM_BULB)];

pub const BL_LINK: u8 = 0;
pub const BL_ATT: u8 = 1;
pub const BL_L2CAP: u8 = 2;
pub const BL_SMP: u8 = 3;
pub const BL_ADV: u8 = 4;
pub const BLE_LAYERS: [(&str, u8); 5] = [("link", BL_LINK), ("att", BL_ATT), ("l2cap", BL_L2CAP), ("smp", BL_SMP), ("adv", BL_ADV)];

pub const BLE_PDU: [Slot; 5] = [s("dir", 0, Ty::U8), s("layer", 1, Ty::U8), s("ch", 2, Ty::U8), s("event", 4, Ty::U32), s("text", 8, Ty::Bytes)];
pub const BLE_PDU_LEN: usize = 8;
pub const NO_EVENT: u32 = u32::MAX;

pub const BA_STATE: u8 = 1;
pub const BA_LOGIN: u8 = 2;
pub const BA_COMMAND: u8 = 3;
pub const BA_STATUS: u8 = 4;
pub const BA_NOTIFY: u8 = 5;
pub const BA_ATT: u8 = 6;
pub const BA_ERROR: u8 = 7;
pub const BLE_WHATS: [(&str, u8); 7] =
    [("state", BA_STATE), ("login", BA_LOGIN), ("command", BA_COMMAND), ("status", BA_STATUS), ("notify", BA_NOTIFY), ("att", BA_ATT), ("error", BA_ERROR)];

pub const BLE_APP: [Slot; 4] = [s("what", 0, Ty::U8), s("op", 1, Ty::U8), s("handle", 2, Ty::U16), s("data", 4, Ty::Bytes)];
pub const BLE_APP_LEN: usize = 4;

pub const BO_STATUS: u8 = 0;
pub const BO_OFF: u8 = 1;
pub const BO_ON: u8 = 2;
pub const BO_TOGGLE: u8 = 3;
pub const BO_LEVEL: u8 = 4;
pub const BO_MIREDS: u8 = 5;
pub const BO_COLOUR: u8 = 6;
pub const BO_ANIMATE: u8 = 7;
pub const BO_STILL: u8 = 8;
pub const BO_CANDLE: u8 = 9;
pub const BO_STEADY: u8 = 10;
pub const BLE_OPS: [(&str, u8); 11] = [
    ("status", BO_STATUS),
    ("off", BO_OFF),
    ("on", BO_ON),
    ("toggle", BO_TOGGLE),
    ("level", BO_LEVEL),
    ("mireds", BO_MIREDS),
    ("colour", BO_COLOUR),
    ("animate", BO_ANIMATE),
    ("still", BO_STILL),
    ("candle", BO_CANDLE),
    ("steady", BO_STEADY),
];

pub const AF_CONNECTABLE: u8 = 1;
pub const AF_SCAN_RSP: u8 = 2;
pub const AF_CONNECTED: u8 = 4;
pub const ADV_FLAGS: [(&str, u8); 3] = [("connectable", AF_CONNECTABLE), ("scanRsp", AF_SCAN_RSP), ("connected", AF_CONNECTED)];
pub const NO_MESH: u16 = 0xFFFF;

pub const ADV: [Slot; 10] = [
    s("node", 0, Ty::U8),
    s("flags", 1, Ty::U8),
    s("nameLen", 2, Ty::U8),
    s("product", 4, Ty::U16),
    s("mesh", 6, Ty::U16),
    s("count", 8, Ty::U32),
    s("addr", 16, Ty::U64),
    s("t", 24, Ty::F64),
    s("rssi", 32, Ty::F64),
    s("name", 40, Ty::Bytes),
];
pub const ADV_LEN: usize = 40;

pub const CHR: [Slot; 5] = [s("handle", 0, Ty::U16), s("props", 2, Ty::U8), s("role", 3, Ty::U8), s("uuidLen", 4, Ty::U8), s("uuid", 8, Ty::Bytes)];
pub const CHR_LEN: usize = 24;
pub const CHR_UUID_MAX: usize = 16;

pub const RECORDS: [(&str, &[Slot]); 17] = [
    ("BUF_HEAD", &BUF_HEAD),
    ("REC_HEAD", &REC_HEAD),
    ("FRAME", &FRAME),
    ("LAYERS", &LAYERS),
    ("RESET", &RESET),
    ("JOINED", &JOINED),
    ("WORLD", &TEXT),
    ("STOPPED", &TEXT),
    ("FIRMWARE", &FIRMWARE),
    ("ZCL", &ZCL),
    ("ATTRS", &ATTRS),
    ("ATTR", &ATTR),
    ("WAKE", &WAKE),
    ("BLE_PDU", &BLE_PDU),
    ("BLE_APP", &BLE_APP),
    ("ADV", &ADV),
    ("CHR", &CHR),
];

fn consts(out: &mut String, name: &str, items: &[(&str, impl std::fmt::Display)]) {
    let _ = writeln!(out, "\nexport const {name} = {{");
    for (k, v) in items {
        let _ = writeln!(out, "  {k}: {v},");
    }
    let _ = writeln!(out, "}} as const;");
}

pub fn protocol_ts() -> String {
    let mut o = String::new();
    o.push_str("// Generated from emulator/rs/web/src/layout.rs by its test protocol_gen_ts_is_current;\n");
    o.push_str("// WEBEMU_WRITE_PROTOCOL=1 cargo test --manifest-path emulator/rs/web/Cargo.toml rewrites it.\n");
    let _ = writeln!(o, "\nexport const API_VERSION = {API_VERSION};");
    let _ = writeln!(o, "export const OBS_LEN = {OBS_LEN};");
    let _ = writeln!(o, "export const OBS_PINS = {OBS_PINS};");
    let idx: Vec<(&str, usize)> = OBS.iter().map(|x| (x.name, x.index)).collect();
    consts(&mut o, "O", &idx);
    let lens: Vec<(&str, usize)> = OBS.iter().map(|x| (x.name, x.len)).collect();
    consts(&mut o, "O_LEN", &lens);
    let units: Vec<(&str, String)> = OBS.iter().map(|x| (x.name, format!("{:?}", x.unit))).collect();
    consts(&mut o, "O_UNIT", &units);
    consts(&mut o, "E", &ERRORS);
    let _ = writeln!(o, "\nexport const ACT_LEN = {ACT_LEN};");
    let _ = writeln!(o, "export const ACT_PINS = {ACT_PINS};");
    let _ = writeln!(o, "export const METER_STEP_MS = {:?};", crate::meter::METER_STEP_MS);
    let idx: Vec<(&str, usize)> = ACT.iter().map(|x| (x.name, x.index)).collect();
    consts(&mut o, "A", &idx);
    let lens: Vec<(&str, usize)> = ACT.iter().map(|x| (x.name, x.len)).collect();
    consts(&mut o, "A_LEN", &lens);
    let units: Vec<(&str, String)> = ACT.iter().map(|x| (x.name, format!("{:?}", x.unit))).collect();
    consts(&mut o, "A_UNIT", &units);
    let _ = writeln!(o, "\nexport const NODES_MAX = {NODES_MAX};");
    let _ = writeln!(o, "export const NODE_STRIDE = {NODE_STRIDE};");
    let _ = writeln!(o, "export const NODES_LEN = {NODES_LEN};");
    let _ = writeln!(o, "export const NODE_FIRST = {NODE_FIRST};");
    let _ = writeln!(o, "export const NODE_COORD = {NODE_COORD};");
    let _ = writeln!(o, "export const NODE_NONE = {NODE_NONE};");
    let idx: Vec<(&str, usize)> = NODE.iter().map(|x| (x.name, x.index)).collect();
    consts(&mut o, "NODE", &idx);
    consts(&mut o, "NODE_KIND", &NODE_KINDS);
    let _ = writeln!(o, "\nexport const LINKS_MAX = {LINKS_MAX};");
    let _ = writeln!(o, "export const LINK_STRIDE = {LINK_STRIDE};");
    let _ = writeln!(o, "export const LINKS_LEN = {LINKS_LEN};");
    let idx: Vec<(&str, usize)> = LINK.iter().map(|x| (x.name, x.index)).collect();
    consts(&mut o, "LINK", &idx);
    let radio = [
        ("rssiAt1m", RSSI_AT_1M),
        ("pathExponent", PATH_EXPONENT),
        ("defaultWalls", DEFAULT_WALLS),
        ("maxWalls", MAX_WALLS),
        ("rssiFloor", RSSI_FLOOR),
        ("rssiEdgeDb", RSSI_EDGE_DB),
    ];
    let radio: Vec<(&str, String)> = radio.iter().map(|(k, v)| (*k, format!("{v:?}"))).collect();
    consts(&mut o, "RADIO", &radio);
    consts(&mut o, "SLEEP", &SLEEPS);
    consts(&mut o, "WAKE_BIT", &WAKE_BITS);
    let _ = writeln!(o, "\nexport const PIN_STRIDE = {PIN_STRIDE};");
    let _ = writeln!(o, "export const PWM_STRIDE = {PWM_STRIDE};");
    let _ = writeln!(o, "export const PINS_PWM_AT = {PINS_PWM_AT};");
    let _ = writeln!(o, "export const PINS_LEN = {PINS_LEN};");
    let pin: Vec<(&str, usize)> = PIN.iter().map(|x| (x.name, x.index)).collect();
    consts(&mut o, "PIN", &pin);
    let pwm: Vec<(&str, usize)> = PWM.iter().map(|x| (x.name, x.index)).collect();
    consts(&mut o, "PWM", &pwm);
    consts(&mut o, "FUNC", &FUNCS);
    consts(&mut o, "PULL", &PULLS);
    consts(&mut o, "KIND", &KINDS);
    consts(&mut o, "WHO", &WHO);
    consts(&mut o, "LAYER", &LAYER_BITS);
    consts(&mut o, "FLAG", &FLAGS);
    consts(&mut o, "ADDR", &ADDRS);
    consts(&mut o, "CAUSE", &CAUSES);
    let _ = writeln!(o, "\nexport const NO_COUNTER = {NO_COUNTER};");
    let long = |l: bool| if l { "true" } else { "false" };
    let seq: Vec<&str> = bulb_core::reset::SEQUENCE.iter().map(|l| long(*l)).collect();
    let factory = [
        ("longMs", bulb_core::reset::LONG_MS.to_string()),
        ("commitMs", bulb_core::reset::COMMIT_MS.to_string()),
        ("cutMs", crate::CUT_MS.to_string()),
        ("shortOnMs", crate::SHORT_ON_MS.to_string()),
        ("longOnMs", crate::LONG_ON_MS.to_string()),
        ("settleMs", crate::SETTLE_MS.to_string()),
        ("planMs", crate::PLAN_MS.to_string()),
        ("sequence", format!("[{}]", seq.join(", "))),
    ];
    consts(&mut o, "FACTORY", &factory);
    let _ = writeln!(o, "\nexport const ATTR_NONE = {ATTR_NONE};");
    let _ = writeln!(o, "export const ATTRS_TRUNCATED = {ATTRS_TRUNCATED};");
    let _ = writeln!(o, "export const ATTRS_LEN = {ATTRS_LEN};");
    let _ = writeln!(o, "export const ATTR_LEN = {ATTR_LEN};");
    let _ = writeln!(o, "export const PCAP_FRAMES = {PCAP_FRAMES};");
    let _ = writeln!(o, "export const FIRMWARE_LEN = {FIRMWARE_LEN};");
    let _ = writeln!(o, "export const WAKE_LEN = {WAKE_LEN};");
    let key: Vec<String> = scenarios::coord::NWK_KEY.iter().map(|b| format!("{b:02x}")).collect();
    let _ = writeln!(o, "/** The network key of the emulated coordinator: a test key of the emulator, for Wireshark. */");
    let _ = writeln!(o, "export const NWK_KEY = \"{}\";", key.join(":"));
    let _ = writeln!(o, "\nexport const BLE_OBS_LEN = {BLE_OBS_LEN};");
    let idx: Vec<(&str, usize)> = BLE_OBS.iter().map(|x| (x.name, x.index)).collect();
    consts(&mut o, "B", &idx);
    let ble = [
        ("cpiMax", BLE_CPI_MAX.to_string()),
        ("interval", BLE_INTERVAL.to_string()),
        ("scanMs", format!("{BLE_SCAN_MS:?}")),
        ("connectMs", format!("{BLE_CONNECT_MS:?}")),
        ("attMs", format!("{BLE_ATT_MS:?}")),
    ];
    consts(&mut o, "BLE", &ble);
    consts(&mut o, "BLE_STATE", &BLE_STATES);
    consts(&mut o, "BLE_DIR", &BLE_DIRS);
    consts(&mut o, "BLE_LAYER", &BLE_LAYERS);
    consts(&mut o, "BLE_WHAT", &BLE_WHATS);
    consts(&mut o, "BLE_OP", &BLE_OPS);
    consts(&mut o, "ADV_FLAG", &ADV_FLAGS);
    let _ = writeln!(o, "\nexport const BLE_PDU_LEN = {BLE_PDU_LEN};");
    let _ = writeln!(o, "export const NO_EVENT = {NO_EVENT};");
    let _ = writeln!(o, "export const BLE_APP_LEN = {BLE_APP_LEN};");
    let _ = writeln!(o, "export const ADV_LEN = {ADV_LEN};");
    let _ = writeln!(o, "export const NO_MESH = {NO_MESH};");
    let _ = writeln!(o, "export const CHR_LEN = {CHR_LEN};");
    let _ = writeln!(o, "export const CHR_UUID_MAX = {CHR_UUID_MAX};");
    let _ = writeln!(o, "\nexport const BUF_HEAD_LEN = {BUF_HEAD_LEN};");
    let _ = writeln!(o, "export const REC_HEAD_LEN = {REC_HEAD_LEN};");
    let _ = writeln!(o, "\nexport type SlotType = \"u8\" | \"u16\" | \"u32\" | \"u64\" | \"f64\" | \"bytes\";");
    let _ = writeln!(o, "export interface Slot {{\n  readonly at: number;\n  readonly ty: SlotType;\n}}");
    for (name, slots) in RECORDS.iter() {
        let items: Vec<(&str, String)> = slots.iter().map(|x| (x.name, format!("{{ at: {}, ty: \"{}\" }}", x.at, x.ty.ts()))).collect();
        consts(&mut o, name, &items);
    }
    o
}
