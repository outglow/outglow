use zigbee::hal::Hal;
use zigbee::stack::{Attr, AttrInfo, Cx, ReportDefault, Status};
use zigbee::util::Long;

pub use crate::{CLUSTER_REVISION, MAX_MEASURED_VALUE, MEASURED_VALUE, MIN_MEASURED_VALUE, TOLERANCE};
use crate::{REPORT_MAX_S, REPORT_MIN_S, TOLERANCE_MAX};

pub const CLUSTER: u16 = 0x0405;
pub const LEAF_WETNESS: u16 = 0x0407;
pub const SOIL_MOISTURE: u16 = 0x0408;
pub const REVISION: u16 = 2;
pub const UNKNOWN: u16 = 0xFFFF;
pub const LOWEST: u16 = 0;
pub const HIGHEST: u16 = 10_000;
pub const REPORT_CHANGE: u32 = 100;

const T_U16: u8 = 0x21;

pub const ATTRIBUTES: [(u16, AttrInfo); 5] = [
    (MEASURED_VALUE, AttrInfo { ty: T_U16, writable: false, reportable: true }),
    (MIN_MEASURED_VALUE, AttrInfo { ty: T_U16, writable: false, reportable: false }),
    (MAX_MEASURED_VALUE, AttrInfo { ty: T_U16, writable: false, reportable: false }),
    (TOLERANCE, AttrInfo { ty: T_U16, writable: false, reportable: false }),
    (CLUSTER_REVISION, AttrInfo { ty: T_U16, writable: false, reportable: false }),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Humidity {
    ep: u8,
    cluster: u16,
    value: u16,
    min: u16,
    max: u16,
    tolerance: Option<u16>,
}

const fn known(v: u16, or: u16) -> u16 {
    match v {
        UNKNOWN => or,
        v => v,
    }
}

impl Humidity {
    pub const CLUSTER: u16 = CLUSTER;

    pub const fn new(ep: u8, min: u16, max: u16) -> Humidity {
        assert!(min == UNKNOWN || min < HIGHEST, "ZCL8 4.7.2.1: MinMeasuredValue is 0x0000 to 0x270F, or 0xFFFF when not defined");
        assert!(max == UNKNOWN || (max > LOWEST && max <= HIGHEST), "ZCL8 4.7.2.1: MaxMeasuredValue is 0x0001 to 0x2710, or 0xFFFF when not defined");
        assert!(known(min, LOWEST) < known(max, HIGHEST), "the minimum of a sensor is below its maximum");
        Humidity { ep, cluster: CLUSTER, value: UNKNOWN, min, max, tolerance: None }
    }

    pub const fn of_cluster(self, cluster: u16) -> Humidity {
        assert!(matches!(cluster, CLUSTER | LEAF_WETNESS | SOIL_MOISTURE), "ZCL8 4.7.1.3: the water content clusters are 0x0405, 0x0407 and 0x0408");
        Humidity { cluster, ..self }
    }

    pub const fn with_tolerance(self, tolerance: u16) -> Humidity {
        assert!(tolerance <= TOLERANCE_MAX, "ZCL8 4.7.2.1: Tolerance is 0x0000 to 0x0800");
        Humidity { tolerance: Some(tolerance), ..self }
    }

    pub const fn with_value(self, centi_percent: Option<u16>) -> Humidity {
        Humidity { value: self.held(centi_percent), ..self }
    }

    pub const fn cluster(&self) -> u16 {
        self.cluster
    }

    pub const fn value(&self) -> Option<u16> {
        match self.value {
            UNKNOWN => None,
            v => Some(v),
        }
    }

    pub const fn measured_at(&self) -> Attr {
        Attr { ep: self.ep, cluster: self.cluster, id: MEASURED_VALUE, mfr: None }
    }

    pub const fn report_default(ep: u8) -> ReportDefault {
        ReportDefault::new(Attr { ep, cluster: CLUSTER, id: MEASURED_VALUE, mfr: None }, REPORT_MIN_S, REPORT_MAX_S, REPORT_CHANGE)
    }

    pub const fn held(&self, centi_percent: Option<u16>) -> u16 {
        let Some(v) = centi_percent else { return UNKNOWN };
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
            (MEASURED_VALUE, _) => self.value,
            (MIN_MEASURED_VALUE, _) => self.min,
            (MAX_MEASURED_VALUE, _) => self.max,
            (TOLERANCE, Some(t)) => t,
            (CLUSTER_REVISION, _) => REVISION,
            _ => return Status::UNSUPPORTED_ATTRIBUTE,
        };
        out.u16(value);
        Status::SUCCESS
    }

    pub fn announces(&self, at: Attr) -> bool {
        at == self.measured_at()
    }

    pub fn set<H: Hal>(&mut self, cx: &mut Cx<'_, H>, centi_percent: Option<u16>) {
        let value = self.held(centi_percent);
        if value != self.value {
            self.value = value;
            cx.changed(self.measured_at());
        }
    }
}
