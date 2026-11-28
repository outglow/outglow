use zigbee::hal::Hal;
use zigbee::stack::{Attr, AttrInfo, Cx, ReportDefault, Status};
use zigbee::util::Long;

pub use crate::{CLUSTER_REVISION, MAX_MEASURED_VALUE, MEASURED_VALUE, MIN_MEASURED_VALUE, TOLERANCE};
use crate::{REPORT_MAX_S, REPORT_MIN_S, TOLERANCE_MAX};

pub const CLUSTER: u16 = 0x0402;
pub const REVISION: u16 = 3;
pub const UNKNOWN: i16 = i16::MIN;
pub const LOWEST: i16 = -27315;
pub const HIGHEST: i16 = i16::MAX;
pub const REPORT_CHANGE: u32 = 20;

const T_U16: u8 = 0x21;
const T_S16: u8 = 0x29;

pub const ATTRIBUTES: [(u16, AttrInfo); 5] = [
    (MEASURED_VALUE, AttrInfo { ty: T_S16, writable: false, reportable: true }),
    (MIN_MEASURED_VALUE, AttrInfo { ty: T_S16, writable: false, reportable: false }),
    (MAX_MEASURED_VALUE, AttrInfo { ty: T_S16, writable: false, reportable: false }),
    (TOLERANCE, AttrInfo { ty: T_U16, writable: false, reportable: false }),
    (CLUSTER_REVISION, AttrInfo { ty: T_U16, writable: false, reportable: false }),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Temperature {
    ep: u8,
    value: i16,
    min: i16,
    max: i16,
    tolerance: Option<u16>,
}

const fn known(v: i16, or: i16) -> i16 {
    match v {
        UNKNOWN => or,
        v => v,
    }
}

impl Temperature {
    pub const CLUSTER: u16 = CLUSTER;

    pub const fn new(ep: u8, min: i16, max: i16) -> Temperature {
        assert!(min == UNKNOWN || (min >= LOWEST && min < HIGHEST), "ZCL8 4.4.2.2.1: MinMeasuredValue is 0x954D to 0x7FFE, or 0x8000 when unknown");
        assert!(max == UNKNOWN || max > LOWEST, "ZCL8 4.4.2.2.1: MaxMeasuredValue is 0x954E to 0x7FFF, or 0x8000 when unknown");
        assert!(known(min, LOWEST) < known(max, HIGHEST), "the minimum of a sensor is below its maximum");
        Temperature { ep, value: UNKNOWN, min, max, tolerance: None }
    }

    pub const fn with_tolerance(self, tolerance: u16) -> Temperature {
        assert!(tolerance <= TOLERANCE_MAX, "ZCL8 4.4.2.2.1: Tolerance is 0x0000 to 0x0800");
        Temperature { tolerance: Some(tolerance), ..self }
    }

    pub const fn with_value(self, centi_celsius: Option<i16>) -> Temperature {
        Temperature { value: self.held(centi_celsius), ..self }
    }

    pub const fn value(&self) -> Option<i16> {
        match self.value {
            UNKNOWN => None,
            v => Some(v),
        }
    }

    pub const fn measured_at(ep: u8) -> Attr {
        Attr { ep, cluster: CLUSTER, id: MEASURED_VALUE, mfr: None }
    }

    pub const fn report_default(ep: u8) -> ReportDefault {
        ReportDefault::new(Self::measured_at(ep), REPORT_MIN_S, REPORT_MAX_S, REPORT_CHANGE)
    }

    pub const fn held(&self, centi_celsius: Option<i16>) -> i16 {
        let Some(v) = centi_celsius else { return UNKNOWN };
        let (low, high) = (known(self.min, LOWEST), known(self.max, HIGHEST));
        if v < low {
            low
        } else if v > high {
            high
        } else {
            v
        }
    }

    pub fn attributes(&self, each: &mut dyn FnMut(u16, AttrInfo)) {
        for (id, info) in ATTRIBUTES {
            if id != TOLERANCE || self.tolerance.is_some() {
                each(id, info);
            }
        }
    }

    pub fn read(&self, id: u16, out: &mut Long) -> Status {
        let value = match (id, self.tolerance) {
            (MEASURED_VALUE, _) => self.value as u16,
            (MIN_MEASURED_VALUE, _) => self.min as u16,
            (MAX_MEASURED_VALUE, _) => self.max as u16,
            (TOLERANCE, Some(t)) => t,
            (CLUSTER_REVISION, _) => REVISION,
            _ => return Status::UNSUPPORTED_ATTRIBUTE,
        };
        out.u16(value);
        Status::SUCCESS
    }

    pub fn announces(&self, at: Attr) -> bool {
        at == Self::measured_at(self.ep)
    }

    pub fn set<H: Hal>(&mut self, cx: &mut Cx<'_, H>, centi_celsius: Option<i16>) {
        let value = self.held(centi_celsius);
        if value != self.value {
            self.value = value;
            cx.changed(Self::measured_at(self.ep));
        }
    }
}
