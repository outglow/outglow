extern crate std;
use std::vec::Vec;

use super::{Application, Attr, AttrInfo, Cx, Endpoint, NodeInfo, ReportDefault, Stack, Status, ZclCommand};
use crate::util::Long;
use crate::hal::{
    BlackBoxStore, Clock, Entropy, ExtraPanRadio, HalCounters, NoiseRadio, Nv, NvId, OtaStorage, ParentRadio, Platform, Radio, ResetCause, Retain, RxMeta, TimedRadio, TxStatus, ZclObserver,
};

pub(crate) struct Scripted {
    pub random: Vec<u32>,
    pub now: u32,
    pub sent: Vec<Vec<u8>>,
    pub deaf: Vec<u16>,
    pub busy: bool,
    pub attempts: u8,
    pub bx: Option<std::boxed::Box<crate::BlackBox>>,
}

impl Clock for Scripted {
    fn now_ms(&mut self) -> u32 {
        self.now
    }
}

impl Entropy for Scripted {
    fn random(&mut self) -> u32 {
        if self.random.is_empty() {
            7
        } else {
            self.random.remove(0)
        }
    }
}

impl Radio for Scripted {
    fn ieee(&mut self) -> u64 {
        0x00124B0000000042
    }
    fn set_channel(&mut self, _channel: u8) {}
    fn set_filter(&mut self, _pan: u16, _short: u16) {}
    fn transmit(&mut self, mpdu: &[u8]) -> TxStatus {
        self.sent.push(mpdu.to_vec());
        match mpdu.get(5..7) {
            _ if self.busy => TxStatus::ChannelBusy,
            Some(&[lo, hi]) if self.deaf.contains(&u16::from_le_bytes([lo, hi])) => TxStatus::NoAck,
            _ if mpdu.first().is_some_and(|fc| fc & 0x20 != 0) => TxStatus::Acked { frame_pending: true },
            _ => TxStatus::Sent,
        }
    }
    fn receive(&mut self, _buf: &mut [u8; 127]) -> Option<RxMeta> {
        None
    }
    fn tx_attempts(&mut self) -> u8 {
        self.attempts
    }
    fn energy_detect(&mut self, _channel: u8) -> u8 {
        0
    }
}

impl ParentRadio for Scripted {
    fn indirect_pending(&mut self, _short: &[u16], _ext: &[u64]) {}
    fn poll_children(&mut self, _short: &[u16]) {}
}

impl TimedRadio for Scripted {
    fn transmit_at(&mut self, _mpdu: &[u8], _at_us: u32) {}
}

impl NoiseRadio for Scripted {
    fn noise_dbm(&mut self) -> Option<i8> {
        None
    }
}

impl ExtraPanRadio for Scripted {
    fn extra_pan(&mut self, _pan: u16) {}
}

impl Nv for Scripted {
    fn nv_load(&mut self, _item: NvId, _buf: &mut [u8]) -> Option<usize> {
        None
    }
    fn nv_store(&mut self, _item: NvId, _data: &[u8]) {}
    fn nv_store_pair(&mut self, _a: NvId, _a_data: &[u8], _b: NvId, _b_data: &[u8]) {}
    fn nv_erase(&mut self) {}
}

impl OtaStorage for Scripted {
    fn ota_begin(&mut self, _size: u32) -> bool {
        false
    }
    fn ota_resume(&mut self, _image_len: u32) -> bool {
        false
    }
    fn ota_write(&mut self, _offset: u32, _data: &[u8]) {}
    fn ota_activate(&mut self) {}
}

impl Platform for Scripted {
    fn reset_cause(&mut self) -> ResetCause {
        ResetCause::PowerOn
    }
    fn counters(&mut self) -> HalCounters {
        HalCounters::default()
    }
}

impl Retain for Scripted {
    fn retain(&mut self, _data: &[u8]) {}
    fn retained(&mut self, _buf: &mut [u8]) -> Option<usize> {
        None
    }
}

impl BlackBoxStore for Scripted {
    fn black_box(&mut self) -> Option<&mut crate::BlackBox> {
        self.bx.as_deref_mut()
    }

    fn black_box_ref(&self) -> Option<&crate::BlackBox> {
        self.bx.as_deref()
    }
}

impl ZclObserver for Scripted {
    fn zcl_received(&mut self, _src: u16, _cluster: u16, _cmd: u8, _frame_control: u8, _lqi: u8, _rssi: i8) {}
}

impl crate::hal::Hal for Scripted {
    type ParentRadio = crate::hal::Present;
    type TimedRadio = crate::hal::Present;
    type NoiseRadio = crate::hal::Present;
    type SleepyRadio = crate::hal::Absent;
    type ExtraPanRadio = crate::hal::Present;
    type OtaStorage = crate::hal::Present;
    type Retain = crate::hal::Present;
    type BlackBoxStore = crate::hal::Present;
    type ZclObserver = crate::hal::Present;
}

pub(crate) type Identity = NodeInfo;

pub(crate) const IDENTITY: Identity = NodeInfo {
    manufacturer: "t",
    model: "t",
    sw_build: "t",
    manufacturer_code: 0x1141,
    app_version: 1,
    hw_version: 1,
    image_type: 0x0390,
    file_version: 1,
    touchlink_master_key: None,
    install_code: None,
    role: match crate::mac::Role::ROUTER {
        Some(router) => router,
        None => crate::mac::Role::EndDevice { rx_on_when_idle: true },
    },
    mains_powered: true,
};

pub(crate) static TEST_CLUSTERS: [u16; 5] = [0x0000, 0x0003, 0x0006, 0x0008, 0x000C];
pub(crate) static TEST_CLUSTERS_COLOUR: [u16; 6] = [0x0000, 0x0003, 0x0006, 0x0008, 0x000C, 0x0300];

const fn reported(cluster: u16, id: u16, min_s: u16, change: u32) -> ReportDefault {
    ReportDefault::new(Attr { ep: 1, cluster, id, mfr: None }, min_s, 3600, change)
}

pub(crate) static TEST_REPORTS: [ReportDefault; 3] = [reported(0x0006, 0x0000, 0, 0), reported(0x0008, 0x0000, 1, 1), reported(0x0300, 0x0007, 1, 1)];

pub(crate) struct TestApp {
    pub on: bool,
    pub level: u8,
    pub mireds: u16,
    pub analog: f32,
    pub colour: bool,
    pub at: Option<u32>,
    pub joined_at: Option<u32>,
    pub queued: Option<u8>,
    pub dirty: bool,
}

impl Default for TestApp {
    fn default() -> Self {
        TestApp { on: false, level: 254, mireds: 250, analog: 0.0, colour: false, at: None, joined_at: None, queued: None, dirty: false }
    }
}

impl TestApp {
    fn has(&self, at: Attr) -> bool {
        (at.ep, at.mfr) == (1, None) && matches!((at.cluster, at.id, self.colour), (0x0006 | 0x0008, 0x0000, _) | (0x0008, 0x0011, _) | (0x000C, 0x0055, _) | (0x0300, 0x0007, true))
    }
}

impl Application for TestApp {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        let in_clusters: &'static [u16] = if self.colour { &TEST_CLUSTERS_COLOUR } else { &TEST_CLUSTERS };
        (index == 0).then_some(Endpoint { id: 1, profile: 0x0104, device_id: 0x0100, device_version: 1, in_clusters, out_clusters: super::ota::OUT_CLUSTERS })
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        for (c, id, ty, reportable) in [(0x0006, 0x0000, 0x10, true), (0x0008, 0x0000, 0x20, true), (0x0008, 0x0011, 0x20, false), (0x000C, 0x0055, 0x39, true), (0x0300, 0x0007, 0x21, true)] {
            if c == cluster && self.has(Attr { ep, cluster, id, mfr }) {
                each(id, AttrInfo { ty, writable: false, reportable });
            }
        }
    }

    fn read<H: crate::hal::Hal>(&mut self, _cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        match (at.cluster, at.id) {
            (0x0006, _) => out.u8(self.on as u8),
            (0x0008, _) => out.u8(self.level),
            (0x000C, _) => out.u32(self.analog.to_bits()),
            _ => out.u16(self.mireds),
        }
    }

    fn write<H: crate::hal::Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: crate::hal::Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }

    fn tick<H: crate::hal::Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        if self.at.is_some_and(|at| crate::util::due(now, at)) {
            self.at = None;
        }
        if !cx.joined() {
            return;
        }
        if self.joined_at.is_some_and(|at| crate::util::due(now, at)) {
            self.joined_at = None;
        }
        self.dirty = false;
    }

    fn settled(&self) -> bool {
        self.queued.is_none()
    }

    fn next_deadline(&self, now: u32, joined: bool) -> Option<u32> {
        super::deadline::soonest(now, self.at.into_iter().chain(self.joined_at.filter(|_| joined)))
    }

    fn wants_poll(&self, joined: bool) -> bool {
        self.queued.is_some() || (joined && self.dirty)
    }

    fn announces(&self, at: Attr) -> bool {
        TEST_REPORTS.iter().any(|d| d.at == at)
    }

    fn spreads_reports(&self) -> bool {
        false
    }

    fn default_reports(&self) -> &'static [ReportDefault] {
        &TEST_REPORTS
    }

    fn dump_state(&self, w: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let TestApp { on, level, mireds, analog, colour, at, joined_at, queued, dirty } = self;
        writeln!(w, "app {on} {level} {mireds} {analog} {colour} {at:?} {joined_at:?}")?;
        writeln!(w, "queued {queued:?}")?;
        writeln!(w, "dirty {dirty}")
    }
}

impl<H: crate::hal::Hal> Stack<H, TestApp> {
    pub(crate) fn new(hal: H, node: NodeInfo) -> Self {
        Stack::with(hal, node, |_| TestApp::default())
    }

    pub(crate) fn poll(&mut self) -> Option<u8> {
        self.step();
        self.app.queued.take()
    }
}

#[test]
fn the_scripted_hal_has_no_energy_scan_no_timed_transmission_no_image_store_and_no_retained_memory() {
    let mut h = Scripted { random: Vec::new(), now: 0, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None };
    assert_eq!(h.energy_detect(11), 0);
    h.transmit_at(&[1], 10);
    assert!(!h.ota_begin(16));
    assert!(!h.ota_resume(16));
    h.ota_write(0, &[1]);
    h.ota_activate();
    h.retain(&[1]);
    assert_eq!(h.retained(&mut [0; 4]), None);
    assert!(h.sent.is_empty());
    assert!(h.nv_ready() && h.nv_fits(64, 1_024), "an NV without gating takes every write");
    assert!(!h.ota_busy());
}

#[cfg(feature = "parent")]
#[test]
fn a_new_address_is_none_of_those_in_use_and_never_a_reserved_one() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 0, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    s.nib.short = 0x0101;
    s.parent.children[3].used = true;
    s.parent.children[3].short = 0x0202;
    s.parent.children[4].short = 0x0606;
    s.neighbors[2].used = true;
    s.neighbors[2].short = 0x0303;
    s.routing.routes[1].status = super::ROUTE_ACTIVE;
    s.routing.routes[1].dst = 0x0404;
    s.addr_map[0] = (0x00124B0000000099, 0x0505);
    s.addr_map[1] = (0, 0x0707);
    s.hal.random = [0xFFF7, 0x0101, 0x0202, 0x0303, 0x0404, 0x0505, 0xFFF7 + 0x0606].to_vec();
    assert_eq!(s.new_address(), 0x0606, "0, its own, a child's, a neighbour's, a route's and a known address are taken; a free slot's is not");
    s.hal.random = [0x0707].to_vec();
    assert_eq!(s.new_address(), 0x0707, "an address map entry without an extended address holds no address");
    s.hal.random = [0xFFFF + 0xFFF7].to_vec();
    assert!(s.new_address() < 0xFFF7);
}

#[cfg(feature = "parent")]
#[test]
fn after_eight_taken_draws_the_lowest_free_address_is_given() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 0, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    s.nib.short = 0x0001;
    s.parent.children[0].used = true;
    s.parent.children[0].short = 0x0002;
    s.hal.random = [0x0001, 0x0002, 0x0001, 0x0002, 0x0001, 0x0002, 0x0001, 0x0002, 0x0909].to_vec();
    assert_eq!(s.new_address(), 0x0003);
    assert_eq!(s.hal.random, [0x0909].to_vec(), "eight draws and no more");
}

#[test]
fn the_sequence_numbers_start_from_the_bytes_of_one_random_number() {
    let s = Stack::new(Scripted { random: [0x1234_5678].to_vec(), now: 0, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    assert_eq!((s.mac_seq, s.nwk_seq, s.aps_counter, s.zdo_seq), (0x78, 0x56, 0x34, 0x12));
    #[cfg(feature = "router")]
    assert_eq!(s.routing.rreq_id, 0x12, "a neighbour that remembers the last identifier drops a route request under it again");
}

#[cfg(feature = "parent")]
#[test]
fn the_network_opens_after_a_join_only_once_the_device_announce_is_out() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    s.state = super::State::Up;
    s.steering = super::join::STEERING_OPEN_DUE;
    s.announce_at = Some(50_000);
    s.core.run_timers(&mut s.app, 1_000);
    assert_eq!((s.steering, s.parent.permit_until), (super::join::STEERING_OPEN_DUE, None));
    s.announce_at = None;
    s.core.run_timers(&mut s.app, 1_000);
    assert_eq!(s.steering, 0);
    assert!(s.parent.permit_until.is_some());
    s.parent.permit_until = None;
    s.core.run_timers(&mut s.app, 1_000);
    assert_eq!(s.parent.permit_until, None, "once");
}
