#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]
#![doc = include_str!("../README.md")]
#[cfg(test)]
use memcap as _;

use bulb_core::command::StateReport;
use sense::probe::{self, Heard};
use sense::{Core, LINES, NO_SRC};
use zigbee::hal::{AppItem, Hal, TxStatus};
use zigbee::stack::basic::BasicInfo;
use zigbee::stack::{
    Application, Attr, AttrInfo, Commissioning, CommissioningStatus, Cx, Endpoint, Event, Light, LightApp, NodeInfo, OtaState, ReportDefault, Status, ZclCommand,
};
use zigbee::util::{due, elapsed, le, pack, Long};

pub const RECORD: AppItem = AppItem::new(19);
pub const NV_LAST: u8 = if RECORD.get() > LightApp::NV_LAST { RECORD.get() } else { LightApp::NV_LAST };
pub const OCCUPANCY: u16 = 0x0406;
pub const SENSE: u16 = 0xFC5E;
pub const CLUSTERS: [u16; 2] = [OCCUPANCY, SENSE];
pub const ENDPOINT: u8 = 1;
const PROFILE_HA: u16 = 0x0104;

const A_OCCUPANCY: u16 = 0x0000;
const A_SENSOR_TYPE: u16 = 0x0001;
const A_SENSOR_TYPE_BITMAP: u16 = 0x0002;
const A_OFF_DELAY: u16 = 0x0010;
const A_SENSITIVITY: u16 = 0x0000;
const A_RATE: u16 = 0x0001;
const A_LINES: u16 = 0x0002;
const A_CALIBRATE: u16 = 0x0003;
const A_SELF_TUNE: u16 = 0x0004;
const A_LINE_SENS: u16 = 0x0005;
const A_AUTO_CAL: u16 = 0x0006;
const A_ACTIVITY_RATE: u16 = 0x0007;
const A_ZONE: u16 = 0xFF43;
const A_LINE_STATE: u16 = 0xFF46;
const A_LINE_ACTIVITY: u16 = 0xFF47;
const REVISION: u16 = 0xFFFD;

const T_BITMAP8: u8 = 0x18;
const T_BITMAP16: u8 = 0x19;
const T_U8: u8 = 0x20;
const T_U16: u8 = 0x21;
const T_ENUM8: u8 = 0x30;
const T_OCTETS: u8 = 0x41;

pub const DEFAULT_S: u8 = 40;
pub const DEFAULT_RATE: u8 = 0;
pub const ON_RATE: u8 = 5;
pub const DEFAULT_OFF_S: u16 = 30;
pub const MAX_RATE: u8 = 10;
pub const HOLDOFF_MS: u32 = 60_000;
pub const REPORT_MIN_MS: u32 = 500;
pub const HEARTBEAT_MS: u32 = 30 * 60 * 1000;
pub const MAX_ACTIVITY_RATE: u8 = 5;
const NV_VERSION: u8 = 3;
const NV_HEAD: usize = 7;
const NV_LEN: usize = NV_HEAD + 6 * LINES;
const NV_HEAD_2: usize = 6;
const NV_LEN_2: usize = NV_HEAD_2 + 6 * LINES;

const OCC_ATTRS: [(u16, u8, bool); 5] = [
    (A_OCCUPANCY, T_BITMAP8, false),
    (A_SENSOR_TYPE, T_ENUM8, false),
    (A_SENSOR_TYPE_BITMAP, T_BITMAP8, false),
    (A_OFF_DELAY, T_U16, true),
    (REVISION, T_U16, false),
];
const SENSE_ATTRS: [(u16, u8, bool); 12] = [
    (A_SENSITIVITY, T_U8, true),
    (A_RATE, T_U8, true),
    (A_LINES, T_OCTETS, false),
    (A_CALIBRATE, T_U8, true),
    (A_SELF_TUNE, T_U8, true),
    (A_LINE_SENS, T_OCTETS, false),
    (A_AUTO_CAL, T_U8, true),
    (A_ACTIVITY_RATE, T_U8, true),
    (A_ZONE, T_U8, false),
    (A_LINE_STATE, T_BITMAP16, false),
    (A_LINE_ACTIVITY, T_OCTETS, false),
    (REVISION, T_U16, false),
];

fn attributes(cluster: u16) -> &'static [(u16, u8, bool)] {
    if cluster == OCCUPANCY {
        &OCC_ATTRS
    } else {
        &SENSE_ATTRS
    }
}

fn ours(ep: u8, cluster: u16) -> bool {
    ep == ENDPOINT && matches!(cluster, OCCUPANCY | SENSE)
}
#[doc = include_str!("../docs/with-sensing.md")]
pub const fn with_sensing<const N: usize>(clusters: &[u16]) -> [u16; N] {
    assert!(N == clusters.len() + CLUSTERS.len(), "room for the clusters and the two of the sensing");
    let mut all = [OCCUPANCY; N];
    let (head, tail) = all.split_at_mut(clusters.len());
    head.copy_from_slice(clusters);
    tail.copy_from_slice(&CLUSTERS);
    all
}

struct Sense {
    core: Core,
    rate: u8,
    started: u32,
    next_probe: u32,
    seq: u8,
    light: Option<(bool, u8, u16)>,
    light_changes: u8,
    reported: u16,
    last_report: u32,
    paused: bool,
    activity_rate: u8,
    next_activity: u32,
    moving: bool,
}

impl Sense {
    #[inline(always)]
    fn new(now: u32) -> Sense {
        let mut core = Core::new(now, DEFAULT_S, DEFAULT_OFF_S);
        core.auto_cal = true;
        Sense {
            core,
            rate: DEFAULT_RATE,
            started: now,
            next_probe: now.wrapping_add(HOLDOFF_MS),
            seq: 0,
            light: None,
            light_changes: 0,
            reported: 0,
            last_report: now,
            paused: false,
            activity_rate: 0,
            next_activity: now,
            moving: false,
        }
    }

    fn defaults(&mut self, now: u32) {
        self.core = Core::new(now, DEFAULT_S, DEFAULT_OFF_S);
        self.core.auto_cal = true;
        self.rate = DEFAULT_RATE;
        self.activity_rate = 0;
        self.moving = false;
    }
}
#[doc = include_str!("../docs/sensing.md")]
pub struct Sensing<A> {
    app: A,
    clusters: &'static [u16],
    manufacturer_code: u16,
    s: Sense,
}

impl<A> Sensing<A> {
    #[doc = include_str!("../docs/sensing-new.md")]
    #[inline(always)]
    pub fn new(now: u32, app: A, manufacturer_code: u16, clusters: &'static [u16]) -> Self {
        Sensing { app, clusters, manufacturer_code, s: Sense::new(now) }
    }

    pub fn app(&self) -> &A {
        &self.app
    }

    pub fn app_mut(&mut self) -> &mut A {
        &mut self.app
    }

    pub fn on(&self) -> bool {
        self.s.rate != 0
    }

    pub fn lines_on(&self) -> u16 {
        self.s.reported
    }

    pub fn core(&self) -> &Core {
        &self.s.core
    }

    pub fn pause(&mut self, paused: bool) {
        self.s.paused = paused;
    }

    fn listen<H: Hal>(&self, cx: &mut Cx<'_, H>) {
        let pan = if self.on() { probe::PAN } else { 0xFFFF };
        cx.extra_pan(pan);
    }

    fn load<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.load_record(cx, self.s.started);
        self.listen(cx);
    }

    fn load_record<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        let mut raw = [0u8; NV_LEN];
        let head = match cx.nv_load(RECORD, &mut raw) {
            Some(NV_LEN) if raw[0] == NV_VERSION => NV_HEAD,
            Some(NV_LEN_2) if raw[0] == 2 => NV_HEAD_2,
            _ => return,
        };
        self.s.core.cfg(raw[1].min(100), u16::from_le_bytes([raw[3], raw[4]]).max(1));
        self.s.core.selftune = raw[5] != 0;
        self.s.core.auto_cal = head == NV_HEAD_2 || raw[6] != 0;
        self.s.rate = raw[2].min(MAX_RATE);
        for l in raw[head..].as_chunks::<6>().0 {
            let src = u16::from_le_bytes([l[0], l[1]]);
            if src != NO_SRC {
                self.s.core.line_restore(now, src, l[2], l[3], u16::from_le_bytes([l[4], l[5]]));
            }
        }
        self.s.core.dirty = false;
    }

    fn store<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let mut b = [0xFFu8; NV_LEN];
        let c = &self.s.core;
        b[0] = NV_VERSION;
        b[1] = c.s;
        b[2] = self.s.rate;
        b[3..5].copy_from_slice(&c.off_s.to_le_bytes());
        b[5] = c.selftune as u8;
        b[6] = c.auto_cal as u8;
        for (i, l) in c.line.iter().enumerate() {
            let o = NV_HEAD + 6 * i;
            b[o..o + 2].copy_from_slice(&l.src.to_le_bytes());
            b[o + 2] = l.s;
            b[o + 3] = l.anchor_s;
            b[o + 4..o + 6].copy_from_slice(&l.anchor_noise.to_le_bytes());
        }
        cx.nv_store(RECORD, &b);
    }

    fn forget<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let now = cx.now();
        self.s.defaults(now);
        self.s.reported = 0;
        self.listen(cx);
    }

    fn reset<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        if self.s.reported != 0 {
            self.report(cx, 0);
        }
        self.forget(cx);
        self.store(cx);
    }

    fn heard<H: Hal>(&mut self, cx: &mut Cx<'_, H>, mpdu: &[u8], rssi: i8) -> bool {
        if !self.on() {
            return false;
        }
        let pan = if cx.joined() { cx.pan() } else { 0xFFFF };
        match probe::classify(mpdu, pan) {
            Heard::Probe { src, light_changes } => {
                if src != cx.short() {
                    let now = cx.now();
                    self.s.core.frame(now, src, rssi, Some(light_changes));
                }
                true
            }
            Heard::Frame { src } => {
                let now = cx.now();
                self.s.core.frame(now, src, rssi, None);
                false
            }
            Heard::Foreign => true,
            Heard::Other => false,
        }
    }

    fn light<H: Hal>(&mut self, cx: &mut Cx<'_, H>, on: bool, level: u8, color_temp: u16) {
        let now_light = (on, level, color_temp);
        match self.s.light {
            Some(l) if l == now_light => {}
            Some(_) => {
                self.s.light = Some(now_light);
                self.s.light_changes = self.s.light_changes.wrapping_add(1);
                let now = cx.now();
                self.s.core.blank(now);
            }
            None => self.s.light = Some(now_light),
        }
    }

    fn timers<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        if !self.on() {
            return;
        }
        let mask = self.s.core.tick(now);
        if self.s.core.dirty {
            self.s.core.dirty = false;
            self.store(cx);
        }
        let since = now.wrapping_sub(self.s.last_report);
        if since >= HEARTBEAT_MS || (mask != self.s.reported && since >= REPORT_MIN_MS) {
            self.s.reported = mask;
            self.s.last_report = now;
            self.report(cx, mask);
        }
        self.activity(cx, now, mask);
        self.probe(cx, now);
    }

    fn activity<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32, mask: u16) {
        if self.s.activity_rate == 0 || !due(now, self.s.next_activity) {
            return;
        }
        self.s.next_activity = now.wrapping_add(1000 / self.s.activity_rate as u32);
        let moving = mask != 0;
        if moving || self.s.moving {
            self.activity_report(cx);
        }
        self.s.moving = moving;
    }

    fn activity_report<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let seq = cx.next_zcl_seq();
        let code = self.manufacturer_code.to_le_bytes();
        let (a, l, m) = (A_LINE_ACTIVITY.to_le_bytes(), A_LINE_STATE.to_le_bytes(), self.s.core.on_mask.to_le_bytes());
        let mut f = [0u8; 64];
        f[..9].copy_from_slice(&[0x1C, code[0], code[1], seq, 0x0A, a[0], a[1], T_OCTETS, 0]);
        let mut n = 9;
        for line in self.s.core.line.iter().filter(|l| l.used()) {
            let src = line.src.to_le_bytes();
            f[n..n + 3].copy_from_slice(&[src[0], src[1], line.level()]);
            n += 3;
        }
        f[8] = (n - 9) as u8;
        let end = n + 5;
        f[n..end].copy_from_slice(&[l[0], l[1], T_BITMAP16, m[0], m[1]]);
        cx.aps_data(0x0000, ENDPOINT, SENSE, PROFILE_HA, ENDPOINT, &f[..end]);
    }

    fn report<H: Hal>(&mut self, cx: &mut Cx<'_, H>, mask: u16) {
        let occupied = (mask != 0) as u8;
        let seq = cx.next_zcl_seq();
        let o = A_OCCUPANCY.to_le_bytes();
        let occ = [0x18, seq, 0x0A, o[0], o[1], T_BITMAP8, occupied];
        cx.aps_data(0x0000, ENDPOINT, OCCUPANCY, PROFILE_HA, ENDPOINT, &occ);
        let seq = cx.next_zcl_seq();
        let code = self.manufacturer_code.to_le_bytes();
        let (z, l, m) = (A_ZONE.to_le_bytes(), A_LINE_STATE.to_le_bytes(), mask.to_le_bytes());
        let mfr = [0x1C, code[0], code[1], seq, 0x0A, z[0], z[1], T_U8, occupied, l[0], l[1], T_BITMAP16, m[0], m[1]];
        cx.aps_data(0x0000, ENDPOINT, SENSE, PROFILE_HA, ENDPOINT, &mfr);
    }

    fn probe<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        if !due(now, self.s.next_probe) {
            return;
        }
        let allowed = self.s.rate != 0
            && elapsed(now, self.s.started) >= HOLDOFF_MS
            && matches!(cx.ota_state(), OtaState::Idle | OtaState::Querying)
            && !self.s.paused;
        if !allowed {
            self.s.next_probe = now.wrapping_add(200);
            return;
        }
        if !cx.rx_drained() {
            self.s.next_probe = now.wrapping_add(2 + (cx.random() & 7));
            return;
        }
        let (on, level, _) = self.s.light.unwrap_or((false, 0, 0));
        let info = probe::Info { light_on: on, level, light_changes: self.s.light_changes, rate: self.s.rate };
        let p = probe::build(self.s.seq, cx.short(), cx.pan(), &info);
        match cx.transmit_raw(&p) {
            TxStatus::Sent | TxStatus::Acked { .. } => {
                self.s.seq = self.s.seq.wrapping_add(1);
                let period = 1000 / self.s.rate as u32;
                let jitter = cx.random() % ((period >> 2) + 1);
                self.s.next_probe = now.wrapping_add(period - (period >> 3) + jitter);
            }
            _ => self.s.next_probe = now.wrapping_add(2 + (cx.random() & 7)),
        }
    }

    fn value(&self, now: u32, cluster: u16, id: u16, out: &mut Long) {
        let reported = self.s.reported;
        let c = &self.s.core;
        match (cluster, id) {
            (OCCUPANCY, A_OCCUPANCY) => out.u8((reported != 0) as u8),
            (OCCUPANCY, A_SENSOR_TYPE) => out.u8(0),
            (OCCUPANCY, A_SENSOR_TYPE_BITMAP) => out.u8(0x01),
            (OCCUPANCY, A_OFF_DELAY) => out.u16(c.off_s),
            (OCCUPANCY, REVISION) => out.u16(2),
            (SENSE, A_SENSITIVITY) => out.u8(c.s),
            (SENSE, A_RATE) => out.u8(self.s.rate),
            (SENSE, A_LINES) => {
                let n = c.line.iter().filter(|l| l.used()).count();
                out.u8((6 * n) as u8);
                for (i, l) in c.line.iter().enumerate().filter(|(_, l)| l.used()) {
                    out.u16(l.src);
                    out.bytes(&[l.rssi as u8, l.noise, l.sum, pack(&[(l.on() as u16, 0), (i as u16, 4)]) as u8]);
                }
            }
            (SENSE, A_CALIBRATE) => out.u8(c.cal_left(now).min(255) as u8),
            (SENSE, A_SELF_TUNE) => out.u8(c.selftune as u8),
            (SENSE, A_AUTO_CAL) => out.u8(c.auto_cal as u8),
            (SENSE, A_LINE_SENS) => {
                let n = c.line.iter().filter(|l| l.used()).count();
                out.u8((4 * n) as u8);
                for l in c.line.iter().filter(|l| l.used()) {
                    out.u16(l.src);
                    out.bytes(&[l.s, l.anchor_s]);
                }
            }
            (SENSE, A_ACTIVITY_RATE) => out.u8(self.s.activity_rate),
            (SENSE, A_LINE_ACTIVITY) => {
                let n = c.line.iter().filter(|l| l.used()).count();
                out.u8((3 * n) as u8);
                for l in c.line.iter().filter(|l| l.used()) {
                    out.u16(l.src);
                    out.u8(l.level());
                }
            }
            (SENSE, A_ZONE) => out.u8((reported != 0) as u8),
            (SENSE, A_LINE_STATE) => out.u16(reported),
            _ => out.u16(1),
        }
    }

    fn valid(&self, cluster: u16, id: u16, value: &[u8]) -> bool {
        let v = le(value);
        match (cluster, id) {
            (OCCUPANCY, A_OFF_DELAY) => v >= 1,
            (SENSE, A_SENSITIVITY) => v <= 100,
            (SENSE, A_RATE) => v <= MAX_RATE as u32,
            (SENSE, A_SELF_TUNE) => v <= 1,
            (SENSE, A_AUTO_CAL) => v <= 1,
            (SENSE, A_ACTIVITY_RATE) => v <= MAX_ACTIVITY_RATE as u32,
            _ => v == 0 || self.s.rate != 0,
        }
    }

    fn write_value<H: Hal>(&mut self, cx: &mut Cx<'_, H>, cluster: u16, id: u16, value: &[u8]) {
        let v = le(value);
        let now = cx.now();
        let c = &mut self.s.core;
        match (cluster, id) {
            (OCCUPANCY, A_OFF_DELAY) => {
                let s = c.s;
                c.cfg(s, v as u16);
            }
            (SENSE, A_SENSITIVITY) => {
                let off = c.off_s;
                c.cfg(v as u8, off);
                c.auto_cal = false;
            }
            (SENSE, A_AUTO_CAL) => c.auto_cal = v != 0,
            (SENSE, A_ACTIVITY_RATE) => {
                self.s.activity_rate = v as u8;
                self.s.next_activity = now;
                self.s.moving = false;
                return;
            }
            (SENSE, A_RATE) => {
                let was = self.s.rate;
                self.s.rate = v as u8;
                self.s.next_probe = now;
                if (was == 0) != (v == 0) {
                    self.switched(cx, now, v != 0);
                }
            }
            (SENSE, A_SELF_TUNE) => c.selftune = v != 0,
            _ => {
                c.cal_start(now, v as u16);
                return;
            }
        }
        self.store(cx);
    }

    fn switched<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32, on: bool) {
        self.s.core.start(now);
        self.s.last_report = now;
        self.s.next_activity = now;
        if !on && self.s.reported != 0 {
            self.s.reported = 0;
            self.report(cx, 0);
        }
        self.listen(cx);
    }
}

impl<A: Application> Application for Sensing<A> {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        self.app.endpoint(index).map(|e| match e.id {
            ENDPOINT => Endpoint { in_clusters: self.clusters, ..e },
            _ => e,
        })
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if !ours(ep, cluster) {
            return self.app.attributes(ep, cluster, mfr, each);
        }
        for &(id, ty, writable) in attributes(cluster) {
            let reportable = mfr.is_none() && cluster == OCCUPANCY && id == A_OCCUPANCY;
            each(id, AttrInfo { ty, writable, reportable });
        }
    }

    fn read<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        if !ours(at.ep, at.cluster) {
            return self.app.read(cx, at, out);
        }
        let now = cx.now();
        self.value(now, at.cluster, at.id, out);
    }

    fn check(&self, at: Attr, value: &[u8]) -> Status {
        if !ours(at.ep, at.cluster) {
            return self.app.check(at, value);
        }
        if self.valid(at.cluster, at.id, value) {
            Status::SUCCESS
        } else {
            Status::INVALID_VALUE
        }
    }

    fn write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, value: &[u8]) {
        if !ours(at.ep, at.cluster) {
            return self.app.write(cx, at, value);
        }
        self.write_value(cx, at.cluster, at.id, value);
    }

    fn commands(&self, ep: u8, cluster: u16, generated: bool) -> &[u8] {
        self.app.commands(ep, cluster, generated)
    }

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, rsp: &mut Long) -> Option<Status> {
        self.app.command(cx, c, rsp)
    }

    fn manufacturer(&self, ep: u8, cluster: u16, code: u16) -> bool {
        (ep, cluster, code) == (ENDPOINT, SENSE, self.manufacturer_code) || self.app.manufacturer(ep, cluster, code)
    }

    fn tick<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        self.app.tick(cx, now);
        self.timers(cx, now);
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, joined: bool) {
        self.load(cx);
        self.app.restore(cx, joined);
    }

    fn factory_reset<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.app.factory_reset(cx);
        self.forget(cx);
    }

    fn reset_to_defaults<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.app.reset_to_defaults(cx);
        self.reset(cx);
    }

    fn identify<H: Hal>(&mut self, cx: &mut Cx<'_, H>, seconds: u16) {
        self.app.identify(cx, seconds);
    }

    fn settled(&self) -> bool {
        self.app.settled()
    }

    fn ready(&self) -> bool {
        self.app.ready()
    }

    fn tables_bytes(&self) -> [u8; 3] {
        self.app.tables_bytes()
    }

    fn tables_bytes_loaded(&mut self, bytes: [Option<u8>; 3]) {
        self.app.tables_bytes_loaded(bytes);
    }

    fn raw_frame<H: Hal>(&mut self, cx: &mut Cx<'_, H>, mpdu: &[u8], rssi: i8) -> bool {
        self.heard(cx, mpdu, rssi) || self.app.raw_frame(cx, mpdu, rssi)
    }

    fn next_deadline(&self, now: u32, joined: bool) -> Option<u32> {
        match joined && self.on() {
            true => Some(now),
            false => self.app.next_deadline(now, joined),
        }
    }

    fn wants_poll(&self, joined: bool) -> bool {
        self.app.wants_poll(joined)
    }

    fn announces(&self, at: Attr) -> bool {
        self.app.announces(at)
    }

    fn spreads_reports(&self) -> bool {
        self.app.spreads_reports()
    }

    fn default_reports(&self) -> &'static [ReportDefault] {
        self.app.default_reports()
    }

    fn commissioning(&self) -> Commissioning {
        self.app.commissioning()
    }

    fn commissioned<H: Hal>(&mut self, cx: &mut Cx<'_, H>, status: CommissioningStatus) {
        self.app.commissioned(cx, status);
    }

    fn event<H: Hal>(&mut self, cx: &mut Cx<'_, H>, event: Event<'_>) {
        self.app.event(cx, event);
    }

    fn basic(&self, node: &NodeInfo) -> Option<BasicInfo> {
        self.app.basic(node)
    }

    fn dump_state(&self, w: &mut dyn core::fmt::Write) -> core::fmt::Result {
        self.app.dump_state(w)?;
        writeln!(w, "sense {:?}", self.s)
    }
}

impl<A: Light> Light for Sensing<A> {
    fn lamp(&self) -> &LightApp {
        self.app.lamp()
    }

    fn lamp_mut(&mut self) -> &mut LightApp {
        self.app.lamp_mut()
    }

    fn shown<H: Hal>(&mut self, cx: &mut Cx<'_, H>, s: &StateReport) {
        self.app.shown(cx, s);
        self.light(cx, s.on, s.level, s.color_temp);
    }
}

impl core::fmt::Debug for Sense {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let Sense { core, rate, started, next_probe, seq, light, light_changes, reported, last_report, paused, activity_rate, next_activity, moving } = self;
        let timing = (started, next_probe, last_report, next_activity);
        f.debug_tuple("Sense").field(core).field(rate).field(&timing).field(seq).field(light).field(light_changes).field(reported).field(paused).field(activity_rate).field(moving).finish()
    }
}

#[cfg(test)]
mod tests;
