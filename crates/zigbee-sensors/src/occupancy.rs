use zigbee::hal::Hal;
use zigbee::stack::{Attr, AttrInfo, Cx, ReportDefault, Status};
use zigbee::util::{due, Long};

pub use crate::CLUSTER_REVISION;
use crate::REPORT_MAX_S;

pub const CLUSTER: u16 = 0x0406;
pub const REVISION: u16 = 2;
pub const OCCUPANCY: u16 = 0x0000;
pub const OCCUPANCY_SENSOR_TYPE: u16 = 0x0001;
pub const OCCUPANCY_SENSOR_TYPE_BITMAP: u16 = 0x0002;
pub const PIR_OCCUPIED_TO_UNOCCUPIED_DELAY: u16 = 0x0010;
pub const ULTRASONIC_OCCUPIED_TO_UNOCCUPIED_DELAY: u16 = 0x0020;
pub const DELAY_MAX_S: u16 = 0xFFFE;
pub const OCCUPIED: u8 = 0x01;
pub const PIR: u8 = 0x01;
pub const ULTRASONIC: u8 = 0x02;
pub const PHYSICAL_CONTACT: u8 = 0x04;

const T_MAP8: u8 = 0x18;
const T_U16: u8 = 0x21;
const T_ENUM8: u8 = 0x30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pir,
    Ultrasonic,
    PirAndUltrasonic,
    PhysicalContactAndPir,
    PhysicalContactAndUltrasonic,
    PhysicalContactAndPirAndUltrasonic,
}

const KINDS: [(u8, u8); 6] = [
    (0x00, PIR),
    (0x01, ULTRASONIC),
    (0x02, PIR | ULTRASONIC),
    (0x00, PHYSICAL_CONTACT | PIR),
    (0x01, PHYSICAL_CONTACT | ULTRASONIC),
    (0x02, PHYSICAL_CONTACT | PIR | ULTRASONIC),
];

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::Pir,
        Kind::Ultrasonic,
        Kind::PirAndUltrasonic,
        Kind::PhysicalContactAndPir,
        Kind::PhysicalContactAndUltrasonic,
        Kind::PhysicalContactAndPirAndUltrasonic,
    ];

    pub const fn sensor_type(self) -> u8 {
        KINDS[self as usize].0
    }

    pub const fn bitmap(self) -> u8 {
        KINDS[self as usize].1
    }

    pub const fn delay_attribute(self) -> u16 {
        match self.bitmap() & PIR {
            0 => ULTRASONIC_OCCUPIED_TO_UNOCCUPIED_DELAY,
            _ => PIR_OCCUPIED_TO_UNOCCUPIED_DELAY,
        }
    }
}

const INFORMATION: [(u16, AttrInfo); 3] = [
    (OCCUPANCY, AttrInfo { ty: T_MAP8, writable: false, reportable: true }),
    (OCCUPANCY_SENSOR_TYPE, AttrInfo { ty: T_ENUM8, writable: false, reportable: false }),
    (OCCUPANCY_SENSOR_TYPE_BITMAP, AttrInfo { ty: T_MAP8, writable: false, reportable: false }),
];
const DELAY: AttrInfo = AttrInfo { ty: T_U16, writable: true, reportable: false };
const REVISION_INFO: AttrInfo = AttrInfo { ty: T_U16, writable: false, reportable: false };

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Occupancy {
    ep: u8,
    kind: Kind,
    occupied: bool,
    delay_s: Option<u16>,
    clear_at: Option<u32>,
}

impl Occupancy {
    pub const CLUSTER: u16 = CLUSTER;

    pub const fn new(ep: u8, kind: Kind) -> Occupancy {
        Occupancy { ep, kind, occupied: false, delay_s: None, clear_at: None }
    }

    pub const fn with_delay(self, seconds: u16) -> Occupancy {
        assert!(seconds <= DELAY_MAX_S, "ZCL8 4.8.2.2.2: an OccupiedToUnoccupiedDelay is 0x0000 to 0xFFFE");
        Occupancy { delay_s: Some(seconds), ..self }
    }

    pub const fn kind(&self) -> Kind {
        self.kind
    }

    pub const fn occupied(&self) -> bool {
        self.occupied
    }

    pub const fn delay(&self) -> Option<u16> {
        self.delay_s
    }

    pub const fn occupancy_at(ep: u8) -> Attr {
        Attr { ep, cluster: CLUSTER, id: OCCUPANCY, mfr: None }
    }

    pub const fn report_default(ep: u8) -> ReportDefault {
        ReportDefault::new(Self::occupancy_at(ep), 0, REPORT_MAX_S, 0)
    }

    pub fn attributes(&self, each: &mut dyn FnMut(u16, AttrInfo)) {
        for (id, info) in INFORMATION {
            each(id, info);
        }
        if self.delay_s.is_some() {
            each(self.kind.delay_attribute(), DELAY);
        }
        each(CLUSTER_REVISION, REVISION_INFO);
    }

    fn delay_at(&self, id: u16) -> Option<u16> {
        self.delay_s.filter(|_| id == self.kind.delay_attribute())
    }

    pub fn read(&self, id: u16, out: &mut Long) -> Status {
        match (id, self.delay_at(id)) {
            (OCCUPANCY, _) => out.u8(self.occupied as u8),
            (OCCUPANCY_SENSOR_TYPE, _) => out.u8(self.kind.sensor_type()),
            (OCCUPANCY_SENSOR_TYPE_BITMAP, _) => out.u8(self.kind.bitmap()),
            (CLUSTER_REVISION, _) => out.u16(REVISION),
            (_, Some(s)) => out.u16(s),
            (_, None) => return Status::UNSUPPORTED_ATTRIBUTE,
        }
        Status::SUCCESS
    }

    pub fn check(&self, id: u16, value: &[u8]) -> Status {
        match (self.delay_at(id), value) {
            (None, _) => Status::READ_ONLY,
            (Some(_), &[lo, hi]) if u16::from_le_bytes([lo, hi]) <= DELAY_MAX_S => Status::SUCCESS,
            (Some(_), _) => Status::INVALID_VALUE,
        }
    }

    pub fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, id: u16, value: &[u8]) {
        if let (Some(_), &[lo, hi]) = (self.delay_at(id), value) {
            self.delay_s = Some(u16::from_le_bytes([lo, hi]));
        }
    }

    pub fn announces(&self, at: Attr) -> bool {
        at == Self::occupancy_at(self.ep)
    }

    fn show<H: Hal>(&mut self, cx: &mut Cx<'_, H>, occupied: bool) {
        if occupied != self.occupied {
            self.occupied = occupied;
            cx.changed(Self::occupancy_at(self.ep));
        }
    }

    pub fn set<H: Hal>(&mut self, cx: &mut Cx<'_, H>, occupied: bool) {
        match (occupied, self.delay_s.unwrap_or(0)) {
            (true, _) => {
                self.clear_at = None;
                self.show(cx, true);
            }
            (false, 0) => {
                self.clear_at = None;
                self.show(cx, false);
            }
            (false, s) if self.occupied && self.clear_at.is_none() => {
                self.clear_at = Some(cx.now().wrapping_add(s as u32 * 1000));
            }
            (false, _) => {}
        }
    }

    pub fn tick<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        if self.clear_at.is_some_and(|at| due(now, at)) {
            self.clear_at = None;
            self.show(cx, false);
        }
    }

    pub const fn next_deadline(&self) -> Option<u32> {
        self.clear_at
    }
}
