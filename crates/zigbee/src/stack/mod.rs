mod app;
mod aps;
#[doc = include_str!("../../docs/bdb.md")]
pub mod bdb;
#[cfg_attr(not(feature = "blackbox"), path = "blackbox_off.rs")] pub mod blackbox;
#[cfg_attr(not(feature = "diagnostics"), path = "diag_off.rs")] mod diag;
#[cfg_attr(not(feature = "fragmentation"), path = "frag_off.rs")] mod frag;
#[cfg_attr(not(feature = "green-power-proxy"), path = "gp_off.rs")] mod gp;
mod join;
#[cfg(all(test, feature = "router"))]
mod link_eval;
mod lost;
#[cfg(test)]
pub(crate) mod address_tests;
#[cfg(test)]
pub(crate) use address_tests::{Identity, TestApp};
#[cfg(all(test, feature = "router"))]
mod neighbor_tests;
mod net;
mod nv;
#[cfg_attr(not(feature = "ota-client"), path = "ota_off.rs")] mod ota;
mod ota_policy;
#[cfg(feature = "parent")]
mod parent;
#[cfg(not(feature = "parent"))]
#[path = "parent_off.rs"]
mod parent;
mod poll;
mod reporting;
#[cfg(feature = "router")]
mod routing;
#[cfg(not(feature = "router"))]
#[path = "routing_off.rs"]
mod routing;
mod timeout;
#[cfg_attr(not(feature = "touchlink-target"), path = "touchlink_off.rs")] mod touchlink;
mod upstream;
mod zcl;
mod zdo;


pub use app::{Application, Attr, AttrInfo, Cx, DiagCounter, Endpoint, Peer, ReportDefault, Request, Status, ZclCommand};
#[doc = include_str!("../../docs/ble-ev.md")]
pub mod ble_ev {
    pub const CONNECT: u8 = 15;
    pub const DISCONNECT: u8 = 16;
    pub const LOST: u8 = 17;
}

pub use bdb::{Commissioning, CommissioningStatus, JoinLinkKey, Mode, Start};
pub use deadline::{soonest, MAX_SLEEP_MS};
pub use diag::{ev, SERVED as DIAGNOSTICS_SERVED};
pub use net::NeighborCounts;
#[cfg(feature = "diagnostics")]
pub use diag::{LoggedEvent, MacCounters, DIAG_COUNTERS_MAX, EVENTS_LEN as DIAG_EVENTS_LEN};
pub use ota::{OtaState, OUT_CLUSTERS as OTA_OUT_CLUSTERS};
pub use ota_policy::{OtaPolicy, OtaStage};
pub use timeout::{EndDeviceTimeout, KEEPALIVES_PER_TIMEOUT, KEEPALIVE_POLL as PARENT_INFO_KEEPALIVE_POLL, KEEPALIVE_TIMEOUT_REQUEST as PARENT_INFO_KEEPALIVE_TIMEOUT_REQUEST};
#[cfg(feature = "sleepy")]
pub use poll::ANSWER_POLL_MS;
#[cfg(feature = "sleepy")]
pub use window::WINDOW_MS as COMMISSIONING_WINDOW_MS;
pub use touchlink::SERVED as TOUCHLINK_SERVED;
pub use zdo::PowerDescriptor;

use crate::aes::Aes128;
use crate::hal::Hal;
use crate::nwk;
use crate::util::{due, elapsed};
use reporting::{Report, REPORTS};
pub use reporting::DEFAULT_REPORTS_MAX;
pub(crate) use routing::{Discovery, Held, Route};

#[doc = include_str!("../../docs/limits.md")]
pub mod limits;
pub(crate) use frag::MAX_ASDU;
pub(crate) use limits::NEIGHBORS;
pub(crate) use limits::HEARD;
pub(crate) use limits::ROUTES;
pub(crate) use limits::DISCOVERIES;
pub(crate) use limits::BTT;
pub(crate) use limits::{BCAST, HELD};
pub(crate) use limits::APS_DUPS;
pub(crate) use limits::{BINDINGS, GROUPS, GROUP_TABLE};
pub(crate) use limits::ADDR_MAP;
pub use limits::CHILDREN;
pub use limits::INDIRECT;
pub use limits::INDIRECT_PER_CHILD;
pub use limits::PENDING_SHORTS;
const _: () = assert!(PENDING_SHORTS == CHILDREN + INDIRECT, "a short address for every child and every frame kept");
pub const RETAIN_MAX: usize = diag::SNAPSHOT_LEN + diag::EVENTS_LEN;

pub(crate) const AGE_LIMIT: u8 = 3;
const SILENCE_MS: u32 = 180_000;
const ADDR_QUERY_MS: u32 = 10_000;
const KEY_MISSED_MS: u32 = 30_000;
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

impl NodeInfo {
    #[doc = include_str!("../../docs/node-info-new.md")]
    pub const fn new(manufacturer: &'static str, model: &'static str, role: crate::mac::Role) -> NodeInfo {
        NodeInfo {
            manufacturer,
            model,
            sw_build: "",
            manufacturer_code: 0,
            app_version: 0,
            hw_version: 0,
            image_type: 0,
            file_version: 0,
            touchlink_master_key: None,
            install_code: None,
            role,
            mains_powered: role.routes(),
        }
    }
}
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
    #[cfg(any(feature = "router", feature = "diagnostics"))]
    pub listed: bool,
    pub relays: bool,
    #[cfg(any(feature = "router", feature = "diagnostics"))]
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
    #[cfg(feature = "router")]
    pub ls: routing::LinkStatus,
    #[cfg(any(feature = "router", feature = "blackbox"))]
    pub heard: u16,
    #[cfg(any(feature = "router", feature = "blackbox"))]
    pub heard_n: u8,
}

pub(crate) const DELIVERY_SAMPLES: u8 = 16;
const DELIVERY_SHIFT: u32 = 7;
const DELIVERY_MARGIN: u16 = 3932;
#[cfg(any(feature = "router", feature = "blackbox"))]
pub(crate) const HEARD_SAMPLES: u8 = 8;
#[cfg(feature = "blackbox")]
pub(crate) const UNKNOWN_HEARD: u8 = 0xFF;

pub(crate) fn toward(p: u16, got: bool, shift: u32) -> u16 {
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

    #[cfg(any(feature = "router", feature = "diagnostics"))]
    pub(crate) fn link_cost(&self) -> u8 {
        if self.measured() {
            self.cost
        } else {
            nwk::cost_from_lqi(self.lqi).max(self.out_cost)
        }
    }

    #[cfg(any(feature = "router", feature = "blackbox"))]
    pub(crate) fn heard_known(&self) -> bool {
        self.heard_n >= HEARD_SAMPLES
    }

    #[cfg(feature = "blackbox")]
    pub(crate) fn heard_percent(&self) -> u8 {
        match self.heard_known() {
            true => ((self.heard as u32 * 100 + 32767) / 65535) as u8,
            false => UNKNOWN_HEARD,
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
            #[cfg(any(feature = "router", feature = "diagnostics"))]
            listed: false,
            relays: false,
            #[cfg(any(feature = "router", feature = "diagnostics"))]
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
            #[cfg(feature = "router")]
            ls: routing::LinkStatus::EMPTY,
            #[cfg(any(feature = "router", feature = "blackbox"))]
            heard: 0,
            #[cfg(any(feature = "router", feature = "blackbox"))]
            heard_n: 0,
        };
}

#[cfg(any(feature = "router", feature = "fwlog", test, doc))]
pub(crate) const ROUTE_ACTIVE: u8 = 1;
#[cfg(any(feature = "router", feature = "fwlog", test, doc))]
pub(crate) const ROUTE_DISCOVERY: u8 = 2;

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
    pub(crate) install_key: Option<[u8; 16]>,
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
    pub(crate) upstream: upstream::Upstream,
    pub(crate) routing: routing::Routing,
    pub(crate) seen: [Seen; BTT],
    pub(crate) aps_dups: [Seen; APS_DUPS],
    pub(crate) groups: [u16; GROUP_TABLE],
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
    pub(crate) reports_spilled: bool,
    pub(crate) bindings_spilled: bool,
    pub(crate) report_at: u32,
    pub(crate) rx_signal: (u8, i8),
    pub(crate) tables_dirty: bool,
    pub(crate) nv_owed: u8,
    pub(crate) nv_waits: bool,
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
    pub(crate) client: client::Client,
    pub(crate) identify: [identify::Identifying; identify::SLOTS],
    pub(crate) fb: finding_binding::FindBind,
    pub(crate) sender: sender::Sender,
}

#[doc = include_str!("../../docs/stack-type.md")]
pub struct Stack<H: Hal, A: Application> {
    pub(crate) core: Core<H>,
    pub(crate) app: A,
}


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
    #[doc = include_str!("../../docs/with-cx.md")]
    #[inline(always)]
    pub fn with_cx<R>(&mut self, f: impl FnOnce(&mut A, &mut Cx<'_, H>) -> R) -> R {
        f(&mut self.app, &mut Cx::new(&mut self.core))
    }
    #[doc = include_str!("../../docs/reports-take-values.md")]
    pub fn reports_take_values(&mut self) {
        self.core.reports_take_values(&mut self.app);
    }
}


impl<H: Hal> Core<H> {
    #[inline(always)]
    fn blank(hal: H, node: NodeInfo, ext: u64, now: u32, seed: u32) -> Self {
        Core {
            hal,
            node,
            install_key: node.install_code.map(|code| crate::crypto::install_code_key(&code)),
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
            upstream: upstream::Upstream::new(),
            routing: routing::Routing::new(now, (seed >> 24) as u8),
            seen: [Seen::EMPTY; BTT],
            aps_dups: [Seen::EMPTY; APS_DUPS],
            groups: [0; GROUP_TABLE],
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
            reports_spilled: false,
            bindings_spilled: false,
            report_at: now,
            rx_signal: (0, 0),
            tables_dirty: false,
            nv_owed: 0,
            nv_waits: false,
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
            client: client::Client::new(),
            identify: [identify::Identifying::NONE; identify::SLOTS],
            fb: finding_binding::FindBind::new(),
            sender: sender::Sender::new(),
        }
    }

    fn restore(&mut self, app: &mut impl Application, now: u32) {
        self.ota_client = app::endpoints(app).find(|e| e.out_clusters.contains(&ota::OTA)).map(|e| (e.id, e.profile));
        self.client_endpoints(app);
        self.bdb.configure(app.commissioning());
        self.report_defaults = app.default_reports();
        assert!(self.report_defaults.len() <= reporting::DEFAULT_REPORTS_MAX, "the application has more default reports than the reporting table takes");
        self.reset_default_reports();
        let thawed = self.thaw_counters();
        let joined = self.load_network();
        if joined {
            self.load_tables(app);
            self.load_reports(app, now);
        }
        if joined && !self.routes() {
            self.load_end_device();
        }
        app.restore(&mut Cx::new(self), joined);
        self.reports_restarted(app, now, joined);
        if joined {
            if self.routes() {
                self.load_proxies();
            }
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
    #[doc = include_str!("../../docs/factory-reset.md")]
    pub fn factory_reset(&mut self) {
        self.bdb.forget();
        self.steering = 0;
        self.leave_rejoin = false;
        self.leave_at = Some(self.hal.now_ms());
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
                if self.leave_rejoin && !self.routes() {
                    self.forget_parent_information();
                }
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
        if self.routes()
            && self.unknown_key_frames >= 5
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
        self.ota_timers(app, now);
        self.tclk_timers(now);
        self.timeout_timers(now);
        self.report_timers(app, now);
        self.fb_timers(app, now);
        self.nv_flush(app);
        app.tick(&mut Cx::new(self), now);
    }

    pub(crate) fn next_fc(&mut self) -> u32 {
        let v = self.fc_out;
        self.fc_out = v.wrapping_add(1);
        if self.fc_out >= self.fc_stored {
            let ahead = self.fc_out.saturating_add(self.counter_step());
            crate::fwlog!(self.hal, counters_ahead(ahead));
            self.reserve(ahead, self.aps_fc_stored);
        }
        v
    }

    pub(crate) fn next_aps_fc(&mut self) -> Option<u32> {
        let v = self.aps_fc_out;
        self.aps_fc_out = v.checked_add(1)?;
        if self.aps_fc_out >= self.aps_fc_stored {
            self.reserve(self.fc_stored, self.aps_fc_out.saturating_add(self.counter_step()));
        }
        Some(v)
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
mod sender;
#[doc = include_str!("../../docs/client.md")]
pub mod client;
#[doc = include_str!("../../docs/basic.md")]
pub mod basic;
#[doc = include_str!("../../docs/groups.md")]
pub mod groups;
#[doc = include_str!("../../docs/zcl-codes.md")]
pub mod zcl_codes;
pub mod identify;
#[doc = include_str!("../../docs/finding-binding.md")]
#[cfg(feature = "finding-binding")]
pub mod finding_binding;
#[cfg(not(feature = "finding-binding"))]
#[path = "finding_binding_off.rs"]
mod finding_binding;
#[doc = include_str!("../../docs/power-config.md")]
#[cfg(any(feature = "power-config", doc))]
pub mod power_config;
#[doc = include_str!("../../docs/poll-control.md")]
#[cfg(any(feature = "poll-control", doc))]
pub mod poll_control;
mod events;

pub use awake::{Holder, PollRate};
pub use events::{Dest, Event, Handle, Link, Outcome, SendError, SendOptions};
mod sleep;

pub use nv::{counter_step, snapshot_every_ms, Blob as NvBlob, ITEM_MAX as NV_ITEM_MAX, LIFETIME_COLD_STARTS};
pub use sleep::{deep_sleep_from_ms, depth, run, run_once, Idle};
mod hibernate;

pub use hibernate::HIBERNATE_MAX;
