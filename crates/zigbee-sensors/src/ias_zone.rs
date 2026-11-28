use zigbee::hal::{AppItem, Hal};
use zigbee::stack::{AttrInfo, Cx, Dest, Event, Handle, Holder, Link, Outcome, Peer, Request, SendOptions, Status, ZclCommand};
use zigbee::util::{due, elapsed, Long};

pub use crate::CLUSTER_REVISION;

pub const CLUSTER: u16 = 0x0500;
pub const REVISION: u16 = 2;

pub const ZONE_STATE: u16 = 0x0000;
pub const ZONE_TYPE: u16 = 0x0001;
pub const ZONE_STATUS: u16 = 0x0002;
pub const IAS_CIE_ADDRESS: u16 = 0x0010;
pub const ZONE_ID: u16 = 0x0011;

pub const ZONE_ENROLL_RESPONSE: u8 = 0x00;
pub const ZONE_STATUS_CHANGE_NOTIFICATION: u8 = 0x00;
pub const ZONE_ENROLL_REQUEST: u8 = 0x01;

pub const NOT_ENROLLED: u8 = 0x00;
pub const ENROLLED: u8 = 0x01;
pub const NO_ZONE_ID: u8 = 0xFF;

pub const MOTION: u16 = 0x000D;
pub const CONTACT: u16 = 0x0015;
pub const WATER: u16 = 0x002A;

pub const ALARM1: u16 = 1 << 0;
pub const ALARM2: u16 = 1 << 1;
pub const TAMPER: u16 = 1 << 2;
pub const BATTERY: u16 = 1 << 3;
pub const SUPERVISION_NOTIFY: u16 = 1 << 4;
pub const RESTORE_NOTIFY: u16 = 1 << 5;
pub const TROUBLE: u16 = 1 << 6;
pub const AC: u16 = 1 << 7;
pub const TEST: u16 = 1 << 8;
pub const BATTERY_DEFECT: u16 = 1 << 9;
pub const STATUS_BITS: u16 = 0x03FF;

pub const ENROLL_WAIT_MS: u16 = 10_000;
pub const ENROLL_AGAIN_MS: u32 = 30_000;
pub const UNENROLLED_POLL_MS: u32 = 7_000;
pub const FAST_AFTER_JOIN_MS: u32 = 600_000;
pub const ADDRESS_WAIT_MS: u32 = 2_000;
pub const QUARTER_MS: u32 = 250;
pub const CIE_EP: u8 = 1;
pub const RECORD_LEN: usize = 12;

const RECORD_VERSION: u8 = 1;
const FLAG_ENROLLED: u8 = 0x01;
const FLAG_CIE: u8 = 0x02;
const T_ENUM8: u8 = 0x30;
const T_ENUM16: u8 = 0x31;
const T_MAP16: u8 = 0x19;
const T_EUI64: u8 = 0xF0;
const T_U8: u8 = 0x20;
const T_U16: u8 = 0x21;
const READS: [u8; 6] = [0x00, 0x08, 0x0C, 0x11, 0x13, 0x15];

#[doc = include_str!("../docs/ias-zone-attributes.md")]
pub const ATTRIBUTES: [(u16, AttrInfo); 6] = [
    (ZONE_STATE, AttrInfo { ty: T_ENUM8, writable: false, reportable: false }),
    (ZONE_TYPE, AttrInfo { ty: T_ENUM16, writable: false, reportable: false }),
    (ZONE_STATUS, AttrInfo { ty: T_MAP16, writable: false, reportable: false }),
    (IAS_CIE_ADDRESS, AttrInfo { ty: T_EUI64, writable: true, reportable: false }),
    (ZONE_ID, AttrInfo { ty: T_U8, writable: false, reportable: false }),
    (CLUSTER_REVISION, AttrInfo { ty: T_U16, writable: false, reportable: false }),
];

#[doc = include_str!("../docs/ias-zone-enroll.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enroll {
    TripToPair,
    AutoRequest,
}

#[doc = include_str!("../docs/ias-zone-retry.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retry {
    pub tries: u8,
    pub first_ms: u32,
}

impl Retry {
    pub const DEFAULT: Retry = Retry { tries: 6, first_ms: 500 };
}

#[doc = include_str!("../docs/ias-zone-told.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    Enrolled { zone_id: u8 },
    Refused { code: u8 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cie {
    ext: u64,
    ep: u8,
}

#[doc = include_str!("../docs/ias-zone.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IasZone {
    ep: u8,
    item: AppItem,
    zone_type: u16,
    method: Enroll,
    fixed: u16,
    retry: Retry,
    enrolled: bool,
    status: u16,
    cie: Option<Cie>,
    zone_id: u8,
    changed_at: u32,
    asking: Option<Handle>,
    notifying: Option<Handle>,
    ask_owed: bool,
    notify_owed: bool,
    tries: u8,
    again_at: Option<u32>,
    told: Option<Told>,
}

impl IasZone {
    pub const CLUSTER: u16 = CLUSTER;

    #[doc = include_str!("../docs/ias-zone-new.md")]
    pub const fn new(ep: u8, item: AppItem, zone_type: u16, method: Enroll, fixed: u16) -> IasZone {
        assert!(fixed & !(SUPERVISION_NOTIFY | RESTORE_NOTIFY) == 0, "ZCL8 8.2.2.1.1.3: only Supervision Notify and Restore Notify are properties of the zone");
        IasZone {
            ep,
            item,
            zone_type,
            method,
            fixed,
            retry: Retry::DEFAULT,
            enrolled: false,
            status: fixed,
            cie: None,
            zone_id: NO_ZONE_ID,
            changed_at: 0,
            asking: None,
            notifying: None,
            ask_owed: false,
            notify_owed: false,
            tries: 0,
            again_at: None,
            told: None,
        }
    }

    pub const fn with_retry(self, retry: Retry) -> IasZone {
        IasZone { retry, ..self }
    }

    pub const fn ep(&self) -> u8 {
        self.ep
    }

    pub const fn enrolled(&self) -> bool {
        self.enrolled
    }

    pub const fn status(&self) -> u16 {
        self.status
    }

    pub const fn zone_id(&self) -> u8 {
        self.zone_id
    }

    pub fn cie(&self) -> Option<u64> {
        self.cie.map(|c| c.ext)
    }

    pub fn take_told(&mut self) -> Option<Told> {
        self.told.take()
    }

    pub fn attributes(&self, each: &mut dyn FnMut(u16, AttrInfo)) {
        for (id, info) in ATTRIBUTES {
            each(id, info);
        }
    }

    pub fn commands(&self, generated: bool) -> &'static [u8] {
        match generated {
            false => &[ZONE_ENROLL_RESPONSE],
            true => &[ZONE_STATUS_CHANGE_NOTIFICATION, ZONE_ENROLL_REQUEST],
        }
    }

    pub fn read(&self, id: u16, out: &mut Long) -> Status {
        match id {
            ZONE_STATE => out.u8(if self.enrolled { ENROLLED } else { NOT_ENROLLED }),
            ZONE_TYPE => out.u16(self.zone_type),
            ZONE_STATUS => out.u16(self.status),
            IAS_CIE_ADDRESS => out.bytes(&self.cie().unwrap_or(0).to_le_bytes()),
            ZONE_ID => out.u8(self.zone_id),
            CLUSTER_REVISION => out.u16(REVISION),
            _ => return Status::UNSUPPORTED_ATTRIBUTE,
        }
        Status::SUCCESS
    }

    #[doc = include_str!("../docs/ias-zone-check.md")]
    pub fn check(&self, id: u16) -> Status {
        match (id, self.enrolled) {
            (IAS_CIE_ADDRESS, true) => Status::NOT_AUTHORIZED,
            _ => Status::SUCCESS,
        }
    }

    #[doc = include_str!("../docs/ias-zone-write.md")]
    pub fn write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, id: u16, value: &[u8]) {
        let (IAS_CIE_ADDRESS, Ok(ext)) = (id, <[u8; 8]>::try_from(value).map(u64::from_le_bytes)) else {
            return;
        };
        let ep = cx.sender().map_or(CIE_EP, |p| p.ep);
        self.cie = Some(Cie { ext, ep });
        self.store(cx);
        if self.method == Enroll::AutoRequest {
            self.ask(cx);
        }
    }

    #[doc = include_str!("../docs/ias-zone-accepts.md")]
    pub fn accepts(&self, ep: u8, cluster: u16, request: Request, from: Peer) -> bool {
        let ours = (ep, cluster) == (self.ep, CLUSTER);
        let from_cie = self.cie.is_some_and(|c| from.ext == Some(c.ext));
        match request {
            _ if !ours => true,
            Request::Global(id) if READS.contains(&id) => true,
            Request::Global(_) | Request::Bind | Request::Unbind => self.cie.is_none() || from_cie,
            Request::Command(_) => from_cie,
        }
    }

    #[doc = include_str!("../docs/ias-zone-command.md")]
    pub fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>) -> Option<Status> {
        match c.id {
            ZONE_ENROLL_RESPONSE => {
                let [code, zone_id, ..] = *c.payload else {
                    return None;
                };
                self.enroll_response(cx, code, zone_id);
                Some(Status::SUCCESS)
            }
            _ => Some(Status::UNSUP_COMMAND),
        }
    }

    #[doc = include_str!("../docs/ias-zone-event.md")]
    pub fn event<H: Hal>(&mut self, cx: &mut Cx<'_, H>, event: &Event<'_>) {
        match *event {
            Event::Link(Link::Up) => self.joined(cx),
            Event::Response { handle, frame } if Some(handle) == self.asking => {
                self.asking = None;
                if let (ZONE_ENROLL_RESPONSE, &[code, zone_id, ..]) = (frame.id, frame.payload) {
                    self.enroll_response(cx, code, zone_id);
                }
            }
            Event::DefaultResponse { handle, .. } | Event::Unanswered { handle } if Some(handle) == self.asking => {
                self.asking = None;
                self.ask_later(cx, ENROLL_AGAIN_MS);
            }
            Event::Sent { handle, outcome } if Some(handle) == self.notifying => {
                self.notifying = None;
                match outcome {
                    Outcome::Delivered => self.tries = 0,
                    _ => self.notify_later(cx),
                }
            }
            _ => {}
        }
    }

    #[doc = include_str!("../docs/ias-zone-trip.md")]
    pub fn trip<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.ask(cx);
    }

    #[doc = include_str!("../docs/ias-zone-set-status.md")]
    pub fn set_status<H: Hal>(&mut self, cx: &mut Cx<'_, H>, bits: u16) {
        let status = bits & STATUS_BITS & !(SUPERVISION_NOTIFY | RESTORE_NOTIFY) | self.fixed;
        if status == self.status {
            return;
        }
        self.status = status;
        self.changed_at = cx.now();
        self.tries = 0;
        if self.enrolled {
            self.notify(cx);
        }
    }

    pub fn next_deadline(&self) -> Option<u32> {
        self.again_at
    }

    pub fn tick<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        if !self.again_at.is_some_and(|at| due(now, at)) {
            return;
        }
        self.again_at = None;
        if self.notify_owed {
            self.notify(cx);
        }
        if self.ask_owed {
            self.ask(cx);
        }
    }

    #[doc = include_str!("../docs/ias-zone-restore.md")]
    pub fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, joined: bool) {
        let mut record = [0u8; RECORD_LEN];
        if let Some(RECORD_LEN) = cx.nv_load(self.item, &mut record) {
            self.thaw(&record);
        }
        if joined {
            self.unenrolled_polling(cx);
        }
    }

    #[doc = include_str!("../docs/ias-zone-reset.md")]
    pub fn reset<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        *self = IasZone { status: self.status, changed_at: self.changed_at, ..IasZone::new(self.ep, self.item, self.zone_type, self.method, self.fixed).with_retry(self.retry) };
        cx.poll_at_most(None);
    }

    pub fn record(&self) -> [u8; RECORD_LEN] {
        let cie = self.cie.unwrap_or(Cie { ext: 0, ep: 0 });
        let flags = (self.enrolled as u8 * FLAG_ENROLLED) | (self.cie.is_some() as u8 * FLAG_CIE);
        let mut r = [0u8; RECORD_LEN];
        r[..4].copy_from_slice(&[RECORD_VERSION, flags, self.zone_id, cie.ep]);
        r[4..].copy_from_slice(&cie.ext.to_le_bytes());
        r
    }

    fn thaw(&mut self, r: &[u8; RECORD_LEN]) {
        let [RECORD_VERSION, flags, zone_id, ep, ..] = *r else {
            return;
        };
        let ext = u64::from_le_bytes(r[4..].try_into().unwrap_or([0; 8]));
        self.enrolled = flags & FLAG_ENROLLED != 0;
        self.zone_id = zone_id;
        self.cie = (flags & FLAG_CIE != 0).then_some(Cie { ext, ep });
    }

    fn store<H: Hal>(&self, cx: &mut Cx<'_, H>) {
        cx.nv_store(self.item, &self.record());
    }

    fn joined<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.unenrolled_polling(cx);
        if self.notify_owed {
            self.notify(cx);
        }
        if self.method == Enroll::AutoRequest {
            self.ask(cx);
        }
    }

    fn unenrolled_polling<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        if self.enrolled {
            return;
        }
        cx.poll_at_most(Some(UNENROLLED_POLL_MS));
        cx.stay_awake(Holder::Commissioning, FAST_AFTER_JOIN_MS);
    }

    fn cie_node<H: Hal>(&mut self, cx: &mut Cx<'_, H>) -> Option<Dest> {
        let cie = self.cie?;
        match cx.short_of(cie.ext) {
            Some(short) => Some(Dest::Node { short, ep: cie.ep }),
            None => {
                cx.ask_address(cie.ext);
                self.again_at = Some(cx.now().wrapping_add(ADDRESS_WAIT_MS));
                None
            }
        }
    }

    fn ask<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        if self.enrolled || self.asking.is_some() || !cx.joined() {
            return;
        }
        self.ask_owed = true;
        let Some(to) = self.cie_node(cx) else {
            return;
        };
        let mut payload = [0u8; 4];
        payload[..2].copy_from_slice(&self.zone_type.to_le_bytes());
        payload[2..].copy_from_slice(&cx.node().manufacturer_code.to_le_bytes());
        let options = SendOptions { server: true, await_ms: ENROLL_WAIT_MS, ..SendOptions::default() };
        match cx.send(self.ep, to, CLUSTER, ZONE_ENROLL_REQUEST, &payload, options) {
            Ok(handle) => {
                self.asking = Some(handle);
                self.ask_owed = false;
            }
            Err(_) => self.ask_later(cx, ADDRESS_WAIT_MS),
        }
    }

    fn ask_later<H: Hal>(&mut self, cx: &mut Cx<'_, H>, ms: u32) {
        if self.enrolled || self.method == Enroll::TripToPair {
            return;
        }
        self.ask_owed = true;
        self.again_at = Some(cx.now().wrapping_add(ms));
    }

    fn enroll_response<H: Hal>(&mut self, cx: &mut Cx<'_, H>, code: u8, zone_id: u8) {
        self.ask_owed = false;
        if code != 0 {
            self.told = Some(Told::Refused { code });
            return;
        }
        self.enrolled = true;
        self.zone_id = zone_id;
        self.told = Some(Told::Enrolled { zone_id });
        self.store(cx);
        cx.poll_at_most(None);
    }

    fn notify<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.notify_owed = true;
        let Some(to) = self.cie_node(cx) else {
            return;
        };
        let delay = (elapsed(cx.now(), self.changed_at) / QUARTER_MS).min(0xFFFF) as u16;
        let mut payload = [0u8; 6];
        payload[..2].copy_from_slice(&self.status.to_le_bytes());
        payload[3] = self.zone_id;
        payload[4..].copy_from_slice(&delay.to_le_bytes());
        let options = SendOptions { server: true, ..SendOptions::default() };
        match cx.send(self.ep, to, CLUSTER, ZONE_STATUS_CHANGE_NOTIFICATION, &payload, options) {
            Ok(handle) => {
                self.notifying = Some(handle);
                self.notify_owed = false;
            }
            Err(_) => self.notify_later(cx),
        }
    }

    fn notify_later<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        if self.tries >= self.retry.tries {
            return;
        }
        let wait = self.retry.first_ms << self.tries.min(16);
        self.tries += 1;
        self.notify_owed = true;
        self.again_at = Some(cx.now().wrapping_add(wait));
    }
}
