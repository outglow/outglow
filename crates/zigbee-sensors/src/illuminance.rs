use zigbee::hal::Hal;
use zigbee::stack::{Attr, AttrInfo, Cx, ReportDefault, Status};
use zigbee::util::Long;

pub use crate::{CLUSTER_REVISION, MAX_MEASURED_VALUE, MEASURED_VALUE, MIN_MEASURED_VALUE, TOLERANCE};
use crate::{REPORT_MAX_S, REPORT_MIN_S, TOLERANCE_MAX};

pub const CLUSTER: u16 = 0x0400;
pub const REVISION: u16 = 2;
pub const LIGHT_SENSOR_TYPE: u16 = 0x0004;
pub const TOO_LOW: u16 = 0x0000;
pub const INVALID: u16 = 0xFFFF;
pub const NOT_DEFINED: u16 = 0xFFFF;
pub const LOWEST: u16 = 1;
pub const HIGHEST: u16 = 0xFFFE;
pub const REPORT_CHANGE: u32 = 1000;

pub mod sensor_type {
    pub const PHOTODIODE: u8 = 0x00;
    pub const CMOS: u8 = 0x01;
    pub const UNKNOWN: u8 = 0xFF;
}

const T_U16: u8 = 0x21;
const T_ENUM8: u8 = 0x30;

pub const ATTRIBUTES: [(u16, AttrInfo); 6] = [
    (MEASURED_VALUE, AttrInfo { ty: T_U16, writable: false, reportable: true }),
    (MIN_MEASURED_VALUE, AttrInfo { ty: T_U16, writable: false, reportable: false }),
    (MAX_MEASURED_VALUE, AttrInfo { ty: T_U16, writable: false, reportable: false }),
    (TOLERANCE, AttrInfo { ty: T_U16, writable: false, reportable: false }),
    (LIGHT_SENSOR_TYPE, AttrInfo { ty: T_ENUM8, writable: false, reportable: false }),
    (CLUSTER_REVISION, AttrInfo { ty: T_U16, writable: false, reportable: false }),
];

const LOG10_MILLI: [u32; 65] = [
    0, 67334, 133640, 198948, 263289, 326691, 389181, 450784, 511525, 571429, 630517, 688813, 746336, 803108, 859146, 914471, 969100, 1023050, 1076339, 1128981,
    1180993, 1232390, 1283185, 1333393, 1383027, 1432100, 1480625, 1528614, 1576079, 1623030, 1669479, 1715436, 1760913, 1805918, 1850461, 1894552, 1938200,
    1981414, 2024202, 2066573, 2108534, 2150093, 2191259, 2232038, 2272438, 2312465, 2352127, 2391430, 2430380, 2468985, 2507249, 2545179, 2582780, 2620059,
    2657020, 2693670, 2730013, 2766054, 2801799, 2837251, 2872417, 2907300, 2941906, 2976237, 3010300,
];
const STEPS_LOG2: u32 = 6;

pub const fn lux_value(lux: u32) -> u16 {
    if lux == 0 {
        return TOO_LOW;
    }
    let n = 31 - lux.leading_zeros();
    let scaled = ((lux - (1 << n)) as u64) << STEPS_LOG2;
    let (i, rest) = ((scaled >> n) as usize, scaled & ((1u64 << n) - 1));
    let (a, b) = (LOG10_MILLI[i] as u64, LOG10_MILLI[i + 1] as u64);
    let total = n as u64 * LOG10_MILLI[64] as u64 + a + (((b - a) * rest) >> n);
    let value = (total + 500) / 1000 + 1;
    if value > HIGHEST as u64 {
        HIGHEST
    } else {
        value as u16
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Illuminance {
    ep: u8,
    value: u16,
    min: u16,
    max: u16,
    tolerance: Option<u16>,
    sensor_type: Option<u8>,
}

const fn defined(v: u16, or: u16) -> u16 {
    match v {
        NOT_DEFINED => or,
        v => v,
    }
}

impl Illuminance {
    pub const CLUSTER: u16 = CLUSTER;

    pub const fn new(ep: u8, min: u16, max: u16) -> Illuminance {
        assert!(min == NOT_DEFINED || (min >= LOWEST && min < HIGHEST), "ZCL8 4.2.2.2: MinMeasuredValue is 0x0001 to 0xFFFD, or 0xFFFF when not defined");
        assert!(max == NOT_DEFINED || max > LOWEST, "ZCL8 4.2.2.2: MaxMeasuredValue is 0x0002 to 0xFFFE, or 0xFFFF when not defined");
        assert!(defined(min, LOWEST) < defined(max, HIGHEST), "the minimum of a sensor is below its maximum");
        Illuminance { ep, value: TOO_LOW, min, max, tolerance: None, sensor_type: None }
    }

    pub const fn with_tolerance(self, tolerance: u16) -> Illuminance {
        assert!(tolerance <= TOLERANCE_MAX, "ZCL8 4.2.2.2: Tolerance is 0x0000 to 0x0800");
        Illuminance { tolerance: Some(tolerance), ..self }
    }

    pub const fn with_sensor_type(self, sensor_type: u8) -> Illuminance {
        assert!(matches!(sensor_type, 0x00 | 0x01 | 0x40..=0xFF), "ZCL8 Table 4-6: LightSensorType is 0x00, 0x01, 0x40 to 0xFE or 0xFF");
        Illuminance { sensor_type: Some(sensor_type), ..self }
    }

    pub const fn value(&self) -> u16 {
        self.value
    }

    pub const fn measured_at(ep: u8) -> Attr {
        Attr { ep, cluster: CLUSTER, id: MEASURED_VALUE, mfr: None }
    }

    pub const fn report_default(ep: u8) -> ReportDefault {
        ReportDefault::new(Self::measured_at(ep), REPORT_MIN_S, REPORT_MAX_S, REPORT_CHANGE)
    }

    pub const fn held(&self, value: Option<u16>) -> u16 {
        let (low, high) = (defined(self.min, LOWEST), defined(self.max, HIGHEST));
        match value {
            None => INVALID,
            Some(TOO_LOW) => TOO_LOW,
            Some(v) if v < low => low,
            Some(v) if v > high => high,
            Some(v) => v,
        }
    }

    pub fn attributes(&self, each: &mut dyn FnMut(u16, AttrInfo)) {
        for (id, info) in ATTRIBUTES {
            let served = match id {
                TOLERANCE => self.tolerance.is_some(),
                LIGHT_SENSOR_TYPE => self.sensor_type.is_some(),
                _ => true,
            };
            if served {
                each(id, info);
            }
        }
    }

    pub fn read(&self, id: u16, out: &mut Long) -> Status {
        match (id, self.tolerance, self.sensor_type) {
            (MEASURED_VALUE, _, _) => out.u16(self.value),
            (MIN_MEASURED_VALUE, _, _) => out.u16(self.min),
            (MAX_MEASURED_VALUE, _, _) => out.u16(self.max),
            (TOLERANCE, Some(t), _) => out.u16(t),
            (LIGHT_SENSOR_TYPE, _, Some(t)) => out.u8(t),
            (CLUSTER_REVISION, _, _) => out.u16(REVISION),
            _ => return Status::UNSUPPORTED_ATTRIBUTE,
        }
        Status::SUCCESS
    }

    pub fn announces(&self, at: Attr) -> bool {
        at == Self::measured_at(self.ep)
    }

    pub fn set<H: Hal>(&mut self, cx: &mut Cx<'_, H>, value: Option<u16>) {
        let value = self.held(value);
        if value != self.value {
            self.value = value;
            cx.changed(Self::measured_at(self.ep));
        }
    }

    pub fn set_lux<H: Hal>(&mut self, cx: &mut Cx<'_, H>, lux: u32) {
        self.set(cx, Some(lux_value(lux)));
    }
}
