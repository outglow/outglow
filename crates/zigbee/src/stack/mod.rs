mod app;
mod aps;
#[doc = include_str!("../../docs/bdb.md")]
pub mod bdb;
pub mod blackbox;
mod ble_diag;
mod diag;
mod frag;
mod gp;
mod join;
#[cfg(test)]
mod link_eval;
mod lost;
#[cfg(test)]
pub(crate) mod address_tests;
#[cfg(test)]
mod neighbor_tests;
mod net;
mod nv;
mod objects;
mod ota;
#[cfg(feature = "parent")]
mod parent;
#[cfg(not(feature = "parent"))]
#[path = "parent_off.rs"]
mod parent;
mod poll;
mod reporting;
mod timeout;
mod touchlink;
mod zcl;
mod zdo;

use bulb_core::colour::ColorMode;
use bulb_core::command::{Command, StateReport};

pub use app::{Application, Attr, AttrInfo, Cx, DiagCounter, Endpoint, ReportDefault, Status, ZclCommand};
pub use ble_diag::{ble_ev, BleCounters};
pub use bdb::{Commissioning, CommissioningStatus, JoinLinkKey, Mode, Start};
pub use deadline::MAX_SLEEP_MS;
pub use diag::{ev, LoggedEvent, MacCounters, NeighborCounts, DIAG_COUNTERS_MAX, EVENTS_LEN as DIAG_EVENTS_LEN};
pub use ota::OtaState;
pub use timeout::EndDeviceTimeout;
pub use zcl::LightSettings;

use crate::aes::Aes128;
use crate::hal::Hal;
use crate::nwk;
use crate::util::{due, elapsed};
use reporting::{Report, REPORTS};

#[doc = include_str!("../../docs/limits.md")]
pub mod limits;
pub(crate) use limits::NEIGHBORS;
pub(crate) use limits::ROUTES;
pub(crate) use limits::DISCOVERIES;
pub(crate) use limits::BTT;
pub(crate) use limits::{BCAST, HELD};
pub(crate) use limits::APS_DUPS;
pub(crate) use limits::{BINDINGS, GROUPS};
pub(crate) use limits::ADDR_MAP;
pub(crate) const CMDS: usize = 8;
const CMDS_PER_POLL: usize = 5;
const READ_ROOM_SLOT: usize = 3;
const _: () = assert!(READ_ROOM_SLOT + CMDS_PER_POLL == CMDS, "a frame is read only while the commands one poll can queue still fit");
pub use limits::CHILDREN;
pub use limits::INDIRECT;
pub use limits::INDIRECT_PER_CHILD;
pub use limits::PENDING_SHORTS;
const _: () = assert!(PENDING_SHORTS == CHILDREN + INDIRECT, "a short address for every child and every frame kept");
pub const RETAIN_MAX: usize = diag::SNAPSHOT_LEN + diag::EVENTS_LEN;
pub(crate) const MAX_NWK_PAYLOAD: usize = 90;

pub(crate) const LINK_STATUS_MS: u32 = 15_000;
pub(crate) const AGE_LIMIT: u8 = 3;
const SILENCE_MS: u32 = 180_000;
const ADDR_QUERY_MS: u32 = 10_000;
const KEY_MISSED_MS: u32 = 30_000;
const COUNTER_STEP: u32 = 1024;
#[doc = include_str!("../../docs/node-info.md")]
#[derive(Clone, Copy)]
pub struct NodeInfo {
    pub manufacturer: &'static str,
    pub model: &'static str,
    pub sw_build: &'static str,
    pub manufacturer_code: u16,
    pub app_version: u8,
    pub hw_version: u8,
    pub image_type: u16,
    pub file_version: u32,
    pub touchlink_master_key: Option<[u8; 16]>,
    pub install_code: Option<[u8; 16]>,
    pub role: crate::mac::Role,
    pub mains_powered: bool,
}
#[doc = include_str!("../../docs/identity.md")]
#[derive(Clone, Copy)]
pub struct Identity {
    pub manufacturer: &'static str,
    pub model: &'static str,
    pub sw_build: &'static str,
    pub manufacturer_code: u16,
    pub app_version: u8,
    pub hw_version: u8,
    pub color_temperature: bool,
    pub ct_min: u16,
    pub ct_max: u16,
    pub color: bool,
    pub image_type: u16,
    pub file_version: u32,
    pub touchlink_master_key: Option<[u8; 16]>,
    pub install_code: Option<[u8; 16]>,
    pub role: crate::mac::Role,
    pub mains_powered: bool,
    pub ble: bool,
}

impl Identity {
    #[doc = include_str!("../../docs/identity-node.md")]
    pub const fn node(&self) -> NodeInfo {
        NodeInfo {
            manufacturer: self.manufacturer,
            model: self.model,
            sw_build: self.sw_build,
            manufacturer_code: self.manufacturer_code,
            app_version: self.app_version,
            hw_version: self.hw_version,
            image_type: self.image_type,
            file_version: self.file_version,
            touchlink_master_key: self.touchlink_master_key,
            install_code: self.install_code,
            role: self.role,
            mains_powered: self.mains_powered,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BleMode {
    On,
    Window,
    Off,
}

impl BleMode {
    pub(crate) fn from_u8(v: u8) -> Option<BleMode> {
        match v {
            0 => Some(BleMode::On),
            1 => Some(BleMode::Window),
            2 => Some(BleMode::Off),
            _ => None,
        }
    }

    pub(crate) fn to_u8(self) -> u8 {
        match self {
            BleMode::On => 0,
            BleMode::Window => 1,
            BleMode::Off => 2,
        }
    }
}

pub const BLE_WINDOW_DEFAULT_MIN: u16 = 20;
pub const BLE_WINDOW_MAX_MIN: u16 = 1440;
#[doc = include_str!("../../docs/state.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Down,
    Scan,
    AssocPoll,
    AssocWait,
    WaitKey,
    Up,
    Rejoin,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Nib {
    pub channel: u8,
    pub pan: u16,
    pub short: u16,
    pub ext_pan: u64,
    pub update_id: u8,
    pub depth: u8,
    pub parent: u16,
    pub key: [u8; 16],
    pub key_seq: u8,
    pub alt_valid: bool,
    pub alt_old: bool,
    pub alt_seq: u8,
    pub alt_key: [u8; 16],
    pub tc_ext: u64,
    pub tclk: [u8; 16],
    pub tclk_new: [u8; 16],
    pub tclk_state: u8,
    pub parent_info: u8,
}

pub(crate) const DEFAULT_TCLK: [u8; 16] = *b"ZigBeeAlliance09";
pub(crate) const DISTRIBUTED_LINK_KEY: [u8; 16] =
    [0xD0, 0xD1, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA, 0xDB, 0xDC, 0xDD, 0xDE, 0xDF];
pub(crate) const NO_TRUST_CENTER: u64 = 0xFFFF_FFFF_FFFF_FFFF;

impl Nib {
    pub(crate) const fn empty() -> Nib {
        Nib {
            channel: 11,
            pan: 0xFFFF,
            short: 0xFFFF,
            ext_pan: 0,
            update_id: 0,
            depth: 1,
            parent: 0xFFFF,
            key: [0; 16],
            key_seq: 0,
            alt_valid: false,
            alt_old: false,
            alt_seq: 0,
            alt_key: [0; 16],
            tc_ext: 0,
            tclk: DEFAULT_TCLK,
            tclk_new: [0; 16],
            tclk_state: 0,
            parent_info: 0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Neighbor {
    pub used: bool,
    pub short: u16,
    pub ext: u64,
    pub lqi: u8,
    pub out_cost: u8,
    pub age: u8,
    pub fc_next: u32,
    pub fc_seq: u8,
    pub failures: u8,
    pub listed: bool,
    pub relays: bool,
    pub stales: u8,
    pub rx: u16,
    pub rssi_avg: i8,
    pub rssi_min: i8,
    pub tx: u16,
    pub retries: u16,
    pub fails: u16,
    pub delivery: u16,
    pub delivered: u8,
    pub attempts: u8,
    pub cost: u8,
    pub confirmed: bool,
    pub acked_at: u32,
    pub ls_at: u32,
    pub ls_seen: bool,
    pub ls_gaps: [u16; 2],
    pub ls_cycles: u8,
    pub heard: u16,
    pub heard_n: u8,
    pub heard_hits: u8,
}

pub(crate) const DELIVERY_SAMPLES: u8 = 16;
const DELIVERY_SHIFT: u32 = 7;
const DELIVERY_MARGIN: u16 = 3932;
pub(crate) const HEARD_SAMPLES: u8 = 8;
const HEARD_SHIFT: u32 = 4;
const LS_WINDOW: u8 = 16;
pub(crate) const LS_MIN_GAP_MS: u32 = LINK_STATUS_MS * 3 / 4;
const _: () = assert!(LINK_STATUS_MS <= u16::MAX as u32, "a gap kept in a u16 of milliseconds");
const LS_MISSED_MAX: u32 = 16;
pub(crate) const ACTIVE_MS: u32 = 60_000;
pub(crate) const UNKNOWN_HEARD: u8 = 0xFF;

fn toward(p: u16, got: bool, shift: u32) -> u16 {
    let p = p as i32;
    let d = if got { 65535 } else { 0 } - p;
    let half = 1 << (shift - 1);
    let step = if d >= 0 { (d + half) >> shift } else { -((-d + half) >> shift) };
    (p + step) as u16
}

impl Neighbor {
    pub(crate) fn delivery_sample(&mut self, attempts: u8, ok: bool) {
        for k in 0..attempts {
            let got = ok && k + 1 == attempts;
            if self.attempts < DELIVERY_SAMPLES {
                self.attempts += 1;
                self.delivered += got as u8;
                if self.attempts == DELIVERY_SAMPLES {
                    self.delivery = (self.delivered as u32 * 65535 / DELIVERY_SAMPLES as u32) as u16;
                }
            } else {
                self.delivery = toward(self.delivery, got, DELIVERY_SHIFT);
            }
            if self.measured() {
                let p = self.delivery;
                let new = nwk::cost_from_delivery(p);
                let cur = self.cost;
                let moves = cur == 0
                    || match new.cmp(&cur) {
                        core::cmp::Ordering::Less => nwk::cost_from_delivery(p.saturating_sub(DELIVERY_MARGIN)) < cur,
                        core::cmp::Ordering::Greater => nwk::cost_from_delivery(p.saturating_add(DELIVERY_MARGIN)) > cur,
                        core::cmp::Ordering::Equal => false,
                    };
                if moves {
                    self.cost = new;
                }
            }
        }
    }

    pub(crate) fn measured(&self) -> bool {
        self.attempts >= DELIVERY_SAMPLES
    }

    pub(crate) fn forget_link(&mut self) {
        (self.delivery, self.delivered, self.attempts, self.cost) = (0, 0, 0, 0);
        (self.heard, self.heard_n, self.heard_hits, self.ls_seen) = (0, 0, 0, false);
    }

    pub(crate) fn link_cost(&self) -> u8 {
        if self.measured() {
            self.cost
        } else {
            nwk::cost_from_lqi(self.lqi).max(self.out_cost)
        }
    }

    fn heard_sample(&mut self, got: bool) {
        if self.heard_n < HEARD_SAMPLES {
            self.heard_n += 1;
            self.heard_hits += got as u8;
            if self.heard_n == HEARD_SAMPLES {
                self.heard = (self.heard_hits as u32 * 65535 / HEARD_SAMPLES as u32) as u16;
            }
        } else {
            self.heard = toward(self.heard, got, HEARD_SHIFT);
        }
    }

    pub(crate) fn heard_known(&self) -> bool {
        self.heard_n >= HEARD_SAMPLES
    }

    pub(crate) fn heard_percent(&self) -> u8 {
        match self.heard_known() {
            true => ((self.heard as u32 * 100 + 32767) / 65535) as u8,
            false => UNKNOWN_HEARD,
        }
    }

    pub(crate) fn link_status_period(&self) -> u32 {
        self.ls_gaps.iter().copied().filter(|&g| g != 0).min().map_or(LINK_STATUS_MS, u32::from)
    }

    pub(crate) fn link_status_heard(&mut self, now: u32, idle: bool) {
        let gap = now.wrapping_sub(self.ls_at);
        let seen = self.ls_seen;
        (self.ls_seen, self.ls_at) = (true, now);
        if !seen {
            return;
        }
        if (LS_MIN_GAP_MS..=LINK_STATUS_MS).contains(&gap) {
            let g = self.ls_gaps[0];
            self.ls_gaps[0] = if g == 0 { gap as u16 } else { g.min(gap as u16) };
        }
        self.ls_cycles += 1;
        if self.ls_cycles == LS_WINDOW {
            (self.ls_cycles, self.ls_gaps) = (0, [0, self.ls_gaps[0]]);
        }
        let period = self.link_status_period();
        let cycles = (gap + period / 2) / period;
        if cycles == 0 {
            return;
        }
        (1..cycles.min(LS_MISSED_MAX)).for_each(|_| self.heard_sample(false));
        self.heard_sample(true);
        if idle && self.heard_known() && self.measured() {
            (self.delivery, self.cost) = (self.heard, nwk::cost_from_delivery(self.heard));
        }
    }
}

impl Neighbor {
    pub(crate) const EMPTY: Neighbor =
        Neighbor {
            used: false,
            short: 0,
            ext: 0,
            lqi: 0,
            out_cost: 0,
            age: 0,
            fc_next: 0,
            fc_seq: 0,
            failures: 0,
            listed: false,
            relays: false,
            stales: 0,
            rx: 0,
            rssi_avg: 0,
            rssi_min: 0,
            tx: 0,
            retries: 0,
            fails: 0,
            delivery: 0,
            delivered: 0,
            attempts: 0,
            cost: 0,
            confirmed: false,
            acked_at: 0,
            ls_at: 0,
            ls_seen: false,
            ls_gaps: [0; 2],
            ls_cycles: 0,
            heard: 0,
            heard_n: 0,
            heard_hits: 0,
        };
}

pub(crate) const ROUTE_FREE: u8 = 0;
pub(crate) const ROUTE_ACTIVE: u8 = 1;
pub(crate) const ROUTE_DISCOVERY: u8 = 2;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Route {
    pub status: u8,
    pub dst: u16,
    pub next: u16,
    pub many_to_one: bool,
    pub no_cache: bool,
    pub record_due: bool,
    pub at: u32,
}

impl Route {
    const EMPTY: Route =
        Route { status: ROUTE_FREE, dst: 0, next: 0, many_to_one: false, no_cache: false, record_due: false, at: 0 };
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Discovery {
    pub used: bool,
    pub id: u8,
    pub src: u16,
    pub sender: u16,
    pub forward_cost: u8,
    pub residual_cost: u8,
    pub expires: u32,
}

impl Discovery {
    const EMPTY: Discovery =
        Discovery { used: false, id: 0, src: 0, sender: 0, forward_cost: 0, residual_cost: 0xFF, expires: 0 };
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Seen {
    pub used: bool,
    pub src: u16,
    pub seq: u8,
    pub expires: u32,
}

impl Seen {
    const EMPTY: Seen = Seen { used: false, src: 0, seq: 0, expires: 0 };
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Held {
    pub used: bool,
    pub header: nwk::Header,
    pub len: u8,
    pub payload: [u8; MAX_NWK_PAYLOAD],
    pub at: u32,
    pub left: u8,
    pub next: u16,
    pub heard: u16,
}

pub(crate) const ROUTED: u16 = 0xFFFF;

impl Held {
    const EMPTY: Held = Held {
        used: false,
        header: nwk::Header {
            frame_type: 0,
            discover: 0,
            security: true,
            dst: 0,
            src: 0,
            radius: 0,
            seq: 0,
            dst_ext: None,
            src_ext: None,
            multicast: None,
            relays: None,
            end_device_initiator: false,
        },
        len: 0,
        payload: [0; MAX_NWK_PAYLOAD],
        at: 0,
        left: 0,
        next: ROUTED,
        heard: 0,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Binding {
    pub used: bool,
    pub src_ep: u8,
    pub cluster: u16,
    pub group: bool,
    pub dst: u64,
    pub dst_ep: u8,
}

impl Binding {
    const EMPTY: Binding = Binding { used: false, src_ep: aps::ENDPOINT, cluster: 0, group: false, dst: 0, dst_ep: 0 };
}

pub(crate) const SCENES: usize = 8;
pub(crate) const APS_BROADCAST_RX_ON: u16 = nwk::BROADCAST_RX_ON;

pub(crate) const DEFERRED_MAX: usize = 8;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Deferred {
    pub dst: u16,
    pub dst_ep: u8,
    pub ep: u8,
    pub cluster: u16,
    pub profile: u16,
    pub secured: bool,
    pub len: u8,
    pub data: [u8; DEFERRED_MAX],
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct LightState {
    pub on: bool,
    pub level: u8,
    pub power_on: u8,
    pub startup_level: u8,
    pub color_temp: u16,
    pub startup_color_temp: u16,
    pub color_mode: u8,
    pub hue: u8,
    pub sat: u8,
    pub x: u16,
    pub y: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SceneColour {
    pub mode: u8,
    pub hue: u8,
    pub sat: u8,
    pub x: u16,
    pub y: u16,
}

impl SceneColour {
    pub(crate) const TEMPERATURE: SceneColour = SceneColour { mode: 2, hue: 0, sat: 0, x: 0, y: 0 };
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Scene {
    pub used: bool,
    pub group: u16,
    pub id: u8,
    pub on: bool,
    pub level: u8,
    pub color_temp: u16,
    pub colour: SceneColour,
    pub transition: u16,
    pub tenths: u8,
    pub omitted: u8,
}

impl Scene {
    pub(crate) const EMPTY: Scene =
        Scene { used: false, group: 0, id: 0, on: false, level: 0, color_temp: 0, colour: SceneColour::TEMPERATURE, transition: 0, tenths: 0, omitted: 0 };
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Stats {
    pub rx: u32,
    pub tx: u32,
    pub tx_failed: u32,
    pub relayed: u32,
    pub bad_mic: u32,
    pub replays: u32,
    pub joins: u32,
    pub indirect_dropped: u32,
    pub indirect_expired: u32,
}
#[doc = include_str!("../../docs/core.md")]
pub struct Core<H: Hal> {
    pub hal: H,
    pub(crate) node: NodeInfo,
    pub(crate) ext: u64,
    pub(crate) state: State,
    pub(crate) timer: u32,
    pub(crate) scan_index: u8,
    pub(crate) scan_found: [Option<join::Candidate>; join::CANDIDATES],
    pub(crate) join_lqi: u8,
    pub(crate) steering: u8,
    pub(crate) bdb: bdb::Bdb,
    pub(crate) nib: Nib,
    pub(crate) key: Aes128,
    pub(crate) fc_out: u32,
    pub(crate) fc_stored: u32,
    pub(crate) aps_fc_out: u32,
    pub(crate) aps_fc_stored: u32,
    pub(crate) tc_fc_next: u32,
    pub(crate) mac_seq: u8,
    pub(crate) nwk_seq: u8,
    pub(crate) aps_counter: u8,
    pub(crate) zdo_seq: u8,
    pub(crate) zcl_seq: u8,
    pub(crate) neighbors: [Neighbor; NEIGHBORS],
    pub(crate) routing: net::Routing,
    pub(crate) seen: [Seen; BTT],
    pub(crate) aps_dups: [Seen; APS_DUPS],
    pub(crate) groups: [u16; GROUPS],
    pub(crate) bindings: [Binding; BINDINGS],
    pub(crate) addr_map: [(u64, u16); ADDR_MAP],
    pub(crate) addr_next: u8,
    pub(crate) addr_asked_at: u32,
    pub(crate) addr_asked_slot: u8,
    pub(crate) parent: parent::Parent,
    pub(crate) ota: ota::Ota,
    pub(crate) ota_client: Option<(u8, u16)>,
    pub(crate) gp: gp::Gp,
    pub(crate) conflict: (u16, u32),
    pub(crate) conflict_due: Option<u32>,
    pub(crate) pan_report_at: Option<u32>,
    pub(crate) manager: u16,
    pub(crate) booted: u32,
    pub(crate) touchlink: Option<touchlink::Transaction>,
    pub(crate) frag: frag::Frag,
    pub(crate) reports: [Report; REPORTS],
    pub(crate) report_defaults: &'static [ReportDefault],
    pub(crate) reports_dirty: bool,
    pub(crate) report_at: u32,
    pub(crate) rx_signal: (u8, i8),
    pub(crate) tables_dirty: bool,
    pub(crate) reply_secured: bool,
    pub(crate) deferred: Option<Deferred>,
    pub(crate) announce_at: Option<u32>,
    pub(crate) beacon_at: Option<u32>,
    pub(crate) heard_at: u32,
    pub(crate) searching: Option<u8>,
    pub(crate) leave_at: Option<u32>,
    pub(crate) leave_rejoin: bool,
    pub(crate) rejoin: Option<bool>,
    pub(crate) rejoin_wait: Option<(bool, u32, u16, u8)>,
    pub(crate) unknown_key_frames: u8,
    pub(crate) channel_at: Option<(u32, u8)>,
    pub(crate) pan_at: Option<(u32, u16)>,
    pub(crate) tclk_step: u8,
    pub(crate) tclk_at: u32,
    pub(crate) tclk_tries: u8,
    pub(crate) ed_timeout: timeout::Timeout,
    pub stats: Stats,
    pub(crate) diag: diag::Diag,
    pub(crate) rx_drained: bool,
    pub(crate) awake: awake::Awake,
    pub(crate) window: window::Window,
    pub(crate) poll: poll::Poll,
}

#[derive(Clone, Copy)]
pub(crate) struct LightConfig {
    pub color_temperature: bool,
    pub ct_min: u16,
    pub ct_max: u16,
    pub color: bool,
    pub ble: bool,
    pub manufacturer_code: u16,
}
#[doc = include_str!("../../docs/light-app.md")]
pub struct LightApp {
    pub(crate) config: LightConfig,
    pub(crate) scenes: [Scene; SCENES],
    pub(crate) scene_current: (u16, u8),
    pub(crate) scene_valid: bool,
    pub(crate) level_options: u8,
    pub(crate) color_options: u8,
    pub(crate) on_level: u8,
    pub(crate) global_scene_control: bool,
    pub(crate) on_time: u16,
    pub(crate) off_wait: u16,
    pub(crate) tenths_since: u32,
    pub(crate) level_until: Option<u32>,
    pub(crate) level_off_until: Option<u32>,
    pub(crate) color_until: Option<u32>,
    pub(crate) level_from: u8,
    pub(crate) level_to: u8,
    pub(crate) stopped_level: Option<u8>,
    pub(crate) colour_target: (ColorMode, u16, u16),
    pub(crate) stopped_colour: (u16, u8, u8),
    pub(crate) level_since: u32,
    pub(crate) ct_from: u16,
    pub(crate) sat_from: u8,
    pub(crate) color_since: u32,
    pub(crate) hue_move: Option<(u8, u32, i32)>,
    pub(crate) scenes_dirty: bool,
    pub(crate) light: LightState,
    pub(crate) cmds: [Option<Command>; CMDS],
    pub(crate) identify_until: Option<u32>,
    pub(crate) ble_mode: BleMode,
    pub(crate) ble_window: u16,
    pub(crate) ble_active: bool,
    pub(crate) ble_counters: BleCounters,
    pub(crate) light_known: bool,
}
#[doc = include_str!("../../docs/stack-type.md")]
pub struct Stack<H: Hal, A: Application = LightApp> {
    pub(crate) core: Core<H>,
    pub(crate) app: A,
}

pub type LightStack<H> = Stack<H, LightApp>;

impl<H: Hal, A: Application> core::ops::Deref for Stack<H, A> {
    type Target = Core<H>;

    fn deref(&self) -> &Core<H> {
        &self.core
    }
}

impl<H: Hal, A: Application> core::ops::DerefMut for Stack<H, A> {
    fn deref_mut(&mut self) -> &mut Core<H> {
        &mut self.core
    }
}

impl<H: Hal, A: Application> Stack<H, A> {
    pub fn with(hal: H, node: NodeInfo, app: impl FnOnce(u32) -> A) -> Self {
        let mut s = Self::blank(hal, node, app);
        let now = s.core.timer;
        s.core.restore(&mut s.app, now);
        s
    }

    #[inline(always)]
    fn blank(mut hal: H, node: NodeInfo, app: impl FnOnce(u32) -> A) -> Self {
        let ext = hal.ieee();
        let now = hal.now_ms();
        let seed = hal.random();
        Stack { core: Core::blank(hal, node, ext, now, seed), app: app(now) }
    }

    pub fn app(&self) -> &A {
        &self.app
    }

    pub fn app_mut(&mut self) -> &mut A {
        &mut self.app
    }

    pub fn step(&mut self) {
        self.core.step_told(&mut self.app);
    }
}

impl<H: Hal> Stack<H, LightApp> {
    pub fn new(hal: H, identity: Identity) -> Self {
        Self::with(hal, identity.node(), |now| LightApp::new(now, &identity))
    }

    pub fn new_in(slot: &mut Option<Self>, hal: H, identity: Identity) -> &mut Self {
        Self::with_in(slot, hal, identity.node(), |now| LightApp::new(now, &identity))
    }
}
#[doc = include_str!("../../docs/light.md")]
pub trait Light: Application {
    fn lamp(&self) -> &LightApp;

    fn lamp_mut(&mut self) -> &mut LightApp;

    fn shown<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _s: &StateReport) {}
}

impl Light for LightApp {
    #[inline(always)]
    fn lamp(&self) -> &LightApp {
        self
    }

    #[inline(always)]
    fn lamp_mut(&mut self) -> &mut LightApp {
        self
    }
}

impl<H: Hal, A: Light> Stack<H, A> {
    pub fn ble_mode(&self) -> BleMode {
        self.app.lamp().ble_mode
    }

    pub fn ble_window_minutes(&self) -> u16 {
        self.app.lamp().ble_window
    }

    pub fn set_ble_active(&mut self, active: bool) {
        self.app.lamp_mut().ble_active = active;
    }
    #[doc = include_str!("../../docs/set-ble-counters.md")]
    pub fn set_ble_counters(&mut self, c: BleCounters) {
        self.app.lamp_mut().ble_counted(&mut Cx::new(&mut self.core), c);
    }

    pub fn ble_counters(&self) -> BleCounters {
        self.app.lamp().ble_counters
    }

    pub fn set_light(&mut self, s: &StateReport) {
        if self.app.lamp_mut().set_light(&mut Cx::new(&mut self.core), s) {
            self.core.reports_take_values(&mut self.app);
        }
        self.app.shown(&mut Cx::new(&mut self.core), s);
    }

    pub fn poll(&mut self) -> Option<Command> {
        self.core.step_told(&mut self.app);
        self.app.lamp_mut().take_command()
    }

    pub fn light_settings(&mut self) -> LightSettings {
        self.app.lamp_mut().light_settings(&mut Cx::new(&mut self.core))
    }

    pub fn set_level_options(&mut self, options: u8) -> bool {
        self.app.lamp_mut().write_options(&mut Cx::new(&mut self.core), zcl::LEVEL, options)
    }

    pub fn set_color_options(&mut self, options: u8) -> bool {
        self.app.lamp_mut().write_options(&mut Cx::new(&mut self.core), zcl::COLOR, options)
    }
}

impl<H: Hal> Core<H> {
    #[inline(always)]
    fn blank(hal: H, node: NodeInfo, ext: u64, now: u32, seed: u32) -> Self {
        Core {
            hal,
            node,
            ext,
            state: State::Down,
            timer: now,
            scan_index: 0,
            scan_found: [None; join::CANDIDATES],
            join_lqi: 0,
            steering: 0,
            bdb: bdb::Bdb::new(),
            nib: Nib::empty(),
            key: Aes128::with_engine(&[0; 16], H::AES),
            fc_out: 0,
            fc_stored: 0,
            aps_fc_out: 0,
            aps_fc_stored: 0,
            tc_fc_next: 0,
            mac_seq: seed as u8,
            nwk_seq: (seed >> 8) as u8,
            aps_counter: (seed >> 16) as u8,
            zdo_seq: (seed >> 24) as u8,
            zcl_seq: 0,
            neighbors: [Neighbor::EMPTY; NEIGHBORS],
            routing: net::Routing::new(now),
            seen: [Seen::EMPTY; BTT],
            aps_dups: [Seen::EMPTY; APS_DUPS],
            groups: [0; GROUPS],
            bindings: [Binding::EMPTY; BINDINGS],
            addr_map: [(0, 0xFFFF); ADDR_MAP],
            addr_next: 0,
            addr_asked_at: now.wrapping_sub(ADDR_QUERY_MS),
            addr_asked_slot: 0,
            parent: parent::Parent::new(),
            ota: ota::Ota::new(now),
            ota_client: None,
            gp: gp::Gp::new(),
            conflict: (0xFFFF, now),
            conflict_due: None,
            pan_report_at: None,
            manager: 0x0000,
            booted: now,
            touchlink: None,
            frag: frag::Frag::new(),
            reports: [Report { last_sent: now, ..Report::EMPTY }; REPORTS],
            report_defaults: &[],
            reports_dirty: false,
            report_at: now,
            rx_signal: (0, 0),
            tables_dirty: false,
            reply_secured: false,
            deferred: None,
            announce_at: None,
            beacon_at: None,
            heard_at: now,
            searching: None,
            leave_at: None,
            leave_rejoin: false,
            rejoin: None,
            rejoin_wait: None,
            unknown_key_frames: 0,
            channel_at: None,
            pan_at: None,
            tclk_step: 0,
            tclk_at: now,
            tclk_tries: 0,
            ed_timeout: timeout::Timeout::new(),
            stats: Stats::default(),
            diag: diag::Diag::new(now),
            rx_drained: false,
            awake: awake::Awake::new(),
            window: window::Window::new(),
            poll: poll::Poll::new(now),
        }
    }

    fn restore(&mut self, app: &mut impl Application, now: u32) {
        self.ota_client = app::endpoints(app).find(|e| e.out_clusters.contains(&ota::OTA)).map(|e| (e.id, e.profile));
        self.bdb.configure(app.commissioning());
        self.report_defaults = app.default_reports();
        self.reset_default_reports();
        let thawed = self.thaw_counters();
        let joined = self.load_network();
        if joined {
            self.load_tables(app);
            self.load_reports(now);
        }
        app.restore(&mut Cx::new(self), joined);
        self.reports_restarted(app, now, joined);
        if joined {
            self.load_proxies();
            self.load_children(now);
            match thawed.is_some() || self.routes() {
                true => self.resume(now),
                false => self.rejoin_at_start(now),
            }
        } else {
            self.hal.set_filter(0xFFFF, 0xFFFF);
            self.bdb.off_network(); crate::fwlog!(if self.bdb.rounds == Some(0), self.hal, commissioning(self.bdb.status));
        }
        match thawed {
            Some(h) => self.thaw(h),
            None => self.diag_started(),
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn is_joined(&self) -> bool {
        self.state == State::Up
    }

    pub fn short_address(&self) -> u16 {
        self.nib.short
    }

    pub fn pan_id(&self) -> u16 {
        self.nib.pan
    }

    pub fn channel(&self) -> u8 {
        self.nib.channel
    }

    pub fn leave(&mut self) {
        if self.state == State::Up {
            self.leave_rejoin = false;
            self.leave_at = Some(self.hal.now_ms());
        }
    }

    pub(crate) fn step(&mut self, app: &mut impl Application) {
        if app.settled() {
            self.send_deferred();
        }
        self.rx_drained = false;
        for _ in 0..4 {
            if !app.ready() {
                break;
            }
            let mut buf = [0u8; 127];
            match self.hal.receive(&mut buf) {
                Some(meta) => {
                    if app.raw_frame(&mut Cx::new(self), buf.get(..meta.len).unwrap_or(&[]), meta.rssi) {
                        continue;
                    }
                    self.stats.rx = self.stats.rx.wrapping_add(1);
                    if let Some(mpdu) = buf.get(..meta.len) {
                        self.rx_signal = (meta.lqi, meta.rssi);
                        self.diag.rssi_add(meta.rssi);
                        self.on_mpdu(app, mpdu, meta.lqi, meta.end_us);
                        self.children_to_publish();
                    }
                }
                None => {
                    self.rx_drained = true;
                    break;
                }
            }
        }
        let now = self.hal.now_ms();
        self.timers(app, now);
    }
}

impl LightApp {
    #[inline(always)]
    pub fn new(now: u32, identity: &Identity) -> Self {
        let config = LightConfig {
            color_temperature: identity.color_temperature,
            ct_min: identity.ct_min,
            ct_max: identity.ct_max,
            color: identity.color,
            ble: identity.ble,
            manufacturer_code: identity.manufacturer_code,
        };
        LightApp {
            config,
            scenes: [Scene::EMPTY; SCENES],
            scene_current: (0, 0),
            scene_valid: false,
            level_options: 0,
            color_options: zcl::COLOR_OPTIONS_DEFAULT,
            on_level: 0xFF,
            global_scene_control: true,
            on_time: 0,
            off_wait: 0,
            tenths_since: now,
            level_until: None,
            level_off_until: None,
            color_until: None,
            level_from: 0,
            level_to: 0,
            stopped_level: None,
            colour_target: (ColorMode::Temperature, 0, 0),
            stopped_colour: (0, 0, 0),
            level_since: now,
            ct_from: 0,
            sat_from: 0,
            color_since: now,
            hue_move: None,
            scenes_dirty: false,
            light: LightState {
                on: false,
                level: 254,
                power_on: 0xFF,
                startup_level: 0xFF,
                color_temp: bulb_core::CT_DEFAULT,
                startup_color_temp: 0xFFFF,
                color_mode: 2,
                hue: 170,
                sat: 254,
                x: 0,
                y: 0,
            },
            cmds: [None; CMDS],
            identify_until: None,
            ble_mode: BleMode::On,
            ble_window: BLE_WINDOW_DEFAULT_MIN,
            ble_active: false,
            ble_counters: BleCounters::default(),
            light_known: false,
        }
    }
    pub(crate) fn set_light<H: Hal>(&mut self, cx: &mut Cx<'_, H>, s: &StateReport) -> bool {
        let before = self.reported();
        let l = LightState {
            on: s.on,
            level: s.level,
            power_on: s.power_on_behavior.to_u8(),
            startup_level: s.startup_level,
            color_temp: s.color_temp,
            startup_color_temp: s.startup_color_temp,
            color_mode: s.color_mode as u8,
            hue: s.hue,
            sat: s.sat,
            x: s.x,
            y: s.y,
        };
        let now = cx.now();
        self.settle_counts(now);
        let was_on = self.light.on;
        let queued = |f: fn(&Command) -> bool| self.cmds.iter().flatten().any(f);
        let level = s.level_fade.filter(|_| s.on);
        let settled = !queued(|c| matches!(c, Command::MoveToLevel { .. } | Command::On | Command::Off | Command::FadeOff { .. } | Command::Toggle | Command::StopTransition));
        if settled && level.map(|f| f.to) != self.level_until.map(|_| self.level_to) {
            self.level_until = level.map(|f| now.wrapping_add(f.left_ms));
            if let Some(f) = level {
                (self.level_from, self.level_to, self.level_since) = (f.at, f.to, now);
            }
        }
        if let (true, false) = (settled, s.on) {
            self.level_off_until = s.level_fade.map(|f| now.wrapping_add(f.left_ms));
            (self.level_from, self.level_since) = (s.level_fade.map_or(0, |f| f.at), now);
        }
        let hue = if s.hue_moving { self.colour_target.1 } else { s.hue as u16 };
        let aim = colour_aim(s.color_mode, s.color_temp, hue, s.sat, s.x, s.y);
        let fading = s.ct_fade_ms.is_some() || s.colour_fading;
        if !queued(|c| matches!(c, Command::MoveToColorTemperature { .. } | Command::MoveToHueSaturation { .. } | Command::MoveToXy { .. } | Command::MoveHue { .. } | Command::StopColorTransition)) && fading.then_some(aim) != self.color_until.map(|_| self.colour_target) {
            self.color_until = None;
            if let ((ColorMode::Temperature, ..), Some(left)) = (aim, s.ct_fade_ms) {
                (self.ct_from, self.sat_from, self.color_since, self.color_until, self.colour_target) = (s.shown.mireds, s.sat, now, Some(now.wrapping_add(left)), aim);
            }
        }
        self.light = l;
        for c in self.cmds.into_iter().flatten() {
            self.predict(c, self.hue_now(now), self.sat_now(now));
        }
        if was_on && !self.light.on {
            self.on_time = 0;
        }
        if !s.hue_moving && self.cmds.iter().flatten().all(|c| matches!(c, Command::Identify { .. })) {
            self.hue_move = None;
        }
        self.announce(cx, before);
        !core::mem::replace(&mut self.light_known, true)
    }

    pub(crate) fn push_command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: Command) {
        let now = cx.now();
        let (level, ct, hue, sat) = (self.level_now(now), self.ct_now(now), self.hue_now(now), self.sat_now(now));
        match c {
            Command::MoveToLevel { level: to, transition_ms } => {
                self.level_from = match (self.light.on, self.level_off_until.take()) {
                    (true, _) => level,
                    (false, until) => fade(self.level_from as u16, 0, self.level_since, until, now) as u8,
                };
                self.level_since = now;
                self.level_until = (transition_ms != 0 && (self.light.on || to != 0)).then(|| now.wrapping_add(transition_ms));
                self.level_to = to;
            }
            Command::MoveToColorTemperature { transition_ms, .. } | Command::MoveToHueSaturation { transition_ms, .. } => self.colour_fade(now, ct, sat, transition_ms),
            Command::MoveToXy { x: 0, y: 0, .. } => {}
            Command::MoveToXy { transition_ms, .. } => self.colour_fade(now, ct, sat, transition_ms),
            Command::MoveHue { up, rate } => self.hue_move = Some((hue, now, if up { rate as i32 } else { -(rate as i32) })),
            Command::StopTransition => {
                self.level_until = None;
                self.stopped_level = match (level, self.level_to) {
                    (0, 0) => None,
                    (reached, _) => Some(reached.max(1)),
                };
            }
            Command::FadeOff { transition_ms } => (self.level_until, self.level_from, self.level_since, self.level_off_until) = (None, level, now, Some(now.wrapping_add(transition_ms))),
            Command::Off | Command::On => (self.level_until, self.level_off_until) = (None, None),
            Command::StopColorTransition => (self.color_until, self.hue_move, self.stopped_colour) = (None, None, (ct, hue, sat)),
            _ => {}
        }
        let before = self.reported();
        self.predict(c, hue, sat);
        self.announce(cx, before);
        match c {
            Command::MoveToColorTemperature { .. } | Command::MoveToHueSaturation { .. } | Command::MoveToXy { .. } | Command::MoveHue { .. } => {
                let l = &self.light;
                self.colour_target = colour_aim(ColorMode::from_u8(l.color_mode), l.color_temp, l.hue as u16, l.sat, l.x, l.y);
            }
            _ => {}
        }
        if matches!(c, Command::SetPowerOnBehavior(_) | Command::SetStartupLevel(_) | Command::SetStartupColorTemperature(_) | Command::Identify { .. }) {
            let same = core::mem::discriminant(&c);
            if let Some(i) = self.cmds.iter().position(|q| q.is_some_and(|q| core::mem::discriminant(&q) == same)) {
                self.cmds[i] = None;
                self.cmds[i..].rotate_left(1);
            }
        }
        if let Some(slot) = self.cmds.iter_mut().find(|s| s.is_none()) {
            *slot = Some(c);
        }
    }

    fn predict(&mut self, c: Command, hue: u8, sat: u8) {
        match c {
            Command::MoveToLevel { level: 0, transition_ms } => self.light.on &= transition_ms != 0,
            Command::MoveToLevel { level: to, .. } => (self.light.on, self.light.level) = (true, to),
            Command::MoveToColorTemperature { mireds, .. } => {
                if self.light.color_mode == 1 {
                    (self.light.x, self.light.y) = (0, 0);
                }
                (self.light.color_temp, self.light.hue, self.light.color_mode) = (mireds, hue, 2);
            }
            Command::MoveToHueSaturation { hue, sat, .. } => (self.light.hue, self.light.sat, self.light.color_mode) = (hue, sat, 0),
            Command::MoveToXy { x: 0, y: 0, .. } => {}
            Command::MoveToXy { x, y, .. } => {
                (self.light.hue, self.light.sat) = bulb_core::colour::xy_hue_sat(x, y);
                (self.light.x, self.light.y, self.light.color_mode) = (x, y, 1);
            }
            Command::MoveHue { .. } => (self.light.color_mode, self.light.sat, self.sat_from) = (0, sat, sat),
            Command::SetLevelWhileOff(to) => self.light.level = to,
            Command::StopTransition => match self.stopped_level {
                None => self.light.on = false,
                Some(reached) => self.light.level = reached,
            },
            Command::StopColorTransition => (self.light.color_temp, self.light.hue, self.light.sat) = self.stopped_colour,
            Command::FadeOff { .. } | Command::Off => self.light.on = false,
            Command::On => self.light.on = true,
            Command::SetPowerOnBehavior(b) => self.light.power_on = b.to_u8(),
            Command::SetStartupLevel(v) => self.light.startup_level = v,
            Command::SetStartupColorTemperature(v) => self.light.startup_color_temp = v,
            _ => {}
        }
    }

    fn colour_fade(&mut self, now: u32, ct: u16, sat: u8, transition_ms: u32) {
        self.ct_from = ct;
        self.sat_from = sat;
        self.color_since = now;
        self.color_until = Some(now.wrapping_add(transition_ms));
        self.hue_move = None;
    }

    pub(crate) fn level_now(&self, now: u32) -> u8 {
        match self.level_until {
            None => self.light.level,
            until => fade(self.level_from as u16, self.level_to as u16, self.level_since, until, now) as u8,
        }
    }

    pub(crate) fn ct_now(&self, now: u32) -> u16 {
        fade(self.ct_from, self.light.color_temp, self.color_since, self.color_until, now)
    }

    pub(crate) fn sat_now(&self, now: u32) -> u8 {
        fade(self.sat_from as u16, self.light.sat as u16, self.color_since, self.color_until, now) as u8
    }

    pub(crate) fn hue_now(&self, now: u32) -> u8 {
        match self.hue_move {
            None => self.light.hue,
            Some((from, since, rate)) => {
                let enhanced = ((from as i64) << 8) + rate as i64 * now.wrapping_sub(since) as i64 / 1000;
                (enhanced.rem_euclid(1 << 16) >> 8).min(254) as u8
            }
        }
    }

    pub(crate) fn take_command(&mut self) -> Option<Command> {
        let c = self.cmds[0].take();
        if c.is_some() {
            self.cmds.rotate_left(1);
        }
        c
    }

    pub(crate) fn forget(&mut self) {
        self.ble_mode = BleMode::On;
        self.ble_window = BLE_WINDOW_DEFAULT_MIN;
        self.scenes = [Scene::EMPTY; SCENES];
        self.scene_valid = false;
    }
}

impl<H: Hal> Core<H> {
    fn run_timers(&mut self, app: &mut impl Application, now: u32) {
        self.diag_timers(now);
        if self.state == State::Up {
            self.diag_noise(now);
        }
        self.box_timers(now);
        if let Some(at) = self.leave_at {
            if due(now, at) {
                self.leave_at = None;
                self.send_leave();
                if core::mem::take(&mut self.leave_rejoin) {
                    match self.routes() {
                        true => self.start_rejoin(now, true),
                        false => self.lose_parent(now, lost::Seek::Left),
                    }
                } else {
                    self.leave_network(app, now);
                }
                return;
            }
        }
        if let Some((at, channel)) = self.channel_at {
            if due(now, at) {
                self.channel_at = None;
                self.nib.channel = channel;
                self.hal.set_channel(channel);
                self.log_event(diag::ev::CHANNEL, channel as u16, 0);
                self.store_network();
            }
        }
        if let Some((at, pan)) = self.pan_at {
            if due(now, at) {
                self.pan_at = None;
                self.nib.pan = pan;
                self.log_event(diag::ev::PAN, pan, 0);
                self.hal.set_filter(pan, self.nib.short);
                self.store_network();
            }
        }
        if let Some(at) = self.announce_at {
            if due(now, at) {
                self.announce_at = None;
                self.device_announce();
            }
        }
        if self.steering == join::STEERING_OPEN_DUE && self.announce_at.is_none() {
            self.open_after_join(now);
        }
        self.parent_annce_timer(now);
        if let Some(at) = self.beacon_at {
            if due(now, at) {
                self.beacon_at = None;
                self.send_beacon();
            }
        }
        if let Some((secure, until, ..)) = self.rejoin_wait {
            if due(now, until) {
                self.rejoin_wait = None;
                self.rejoin_next(now, secure);
            }
        }
        if self.unknown_key_frames >= 5
            && elapsed(now, self.heard_at) > KEY_MISSED_MS
            && self.rejoin_wait.is_none()
            && self.nib.tc_ext != NO_TRUST_CENTER
        {
            self.unknown_key_frames = 0;
            self.start_rejoin(now, false);
            return;
        }
        if self.lost_timers(now) {
            return;
        }
        if self.routes() && elapsed(now, self.heard_at) > SILENCE_MS {
            self.search_network(now);
            return;
        }
        if self.routes() {
            self.routing_timers(now);
        }
        self.net_timers(now);
        self.key_timer(now);
        self.parent_timers(now);
        if self.children_published() && self.routes() {
            self.publish_children();
        }
        self.frag_timers(now);
        self.gp_timers(now);
        self.ota_timers(now);
        self.tclk_timers(now);
        self.timeout_timers(now);
        self.report_timers(app, now);
        if self.tables_dirty {
            self.tables_dirty = false;
            self.store_tables(app);
        }
        app.tick(&mut Cx::new(self), now);
    }

    pub(crate) fn next_fc(&mut self) -> u32 {
        let v = self.fc_out;
        self.fc_out = v.wrapping_add(1);
        if self.fc_out >= self.fc_stored {
            self.fc_stored = self.fc_out.wrapping_add(COUNTER_STEP);
            crate::fwlog!(self.hal, counters_ahead(self.fc_stored));
            self.store_counters();
        }
        v
    }

    pub(crate) fn next_aps_fc(&mut self) -> u32 {
        let v = self.aps_fc_out;
        self.aps_fc_out = v.wrapping_add(1);
        if self.aps_fc_out >= self.aps_fc_stored {
            self.aps_fc_stored = self.aps_fc_out.wrapping_add(COUNTER_STEP);
            self.store_counters();
        }
        v
    }

    pub(crate) fn next_mac_seq(&mut self) -> u8 {
        self.mac_seq = self.mac_seq.wrapping_add(1);
        self.mac_seq
    }

    pub(crate) fn next_nwk_seq(&mut self) -> u8 {
        self.nwk_seq = self.nwk_seq.wrapping_add(1);
        self.nwk_seq
    }
}

fn colour_aim(mode: ColorMode, ct: u16, hue: u16, sat: u8, x: u16, y: u16) -> (ColorMode, u16, u16) {
    match mode {
        ColorMode::HueSaturation => (mode, hue, sat as u16),
        ColorMode::Xy => (mode, x, y),
        ColorMode::Temperature => (mode, ct, 0),
    }
}

fn fade(from: u16, to: u16, since: u32, until: Option<u32>, now: u32) -> u16 {
    let span = until.map_or(0, |at| at.wrapping_sub(since));
    match now.wrapping_sub(since) {
        gone if gone >= span => to,
        gone => (from as i64 + (to as i64 - from as i64) * gone as i64 / span as i64) as u16,
    }
}

pub mod memory;
mod deadline;

impl<H: Hal, A: Application> Stack<H, A> {
    #[doc = include_str!("../../docs/with-in.md")]
    #[inline(always)]
    pub fn with_in(slot: &mut Option<Self>, hal: H, node: NodeInfo, app: impl FnOnce(u32) -> A) -> &mut Self {
        let s = slot.get_or_insert_with(|| Self::blank(hal, node, app));
        let now = s.core.timer;
        s.core.restore(&mut s.app, now);
        s
    }
}

mod awake;
mod window;
#[doc = include_str!("../../docs/basic.md")]
pub mod basic;
#[doc = include_str!("../../docs/power-config.md")]
#[cfg(any(feature = "power-config", doc))]
pub mod power_config;
mod events;

pub use awake::{Holder, PollRate};
pub use events::{Dest, Event, Handle, Link, Outcome, SendError, SendOptions};
mod sleep;

pub use sleep::{deep_sleep_from_ms, depth, run, run_once, Idle};
mod hibernate;

pub use hibernate::HIBERNATE_MAX;
