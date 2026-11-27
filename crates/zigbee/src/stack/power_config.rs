use super::{Attr, AttrInfo, Cx, Status};
use crate::hal::Hal;
use crate::util::Long;

pub const CLUSTER: u16 = 0x0001;
pub const REVISION: u16 = 2;

pub const BATTERY_VOLTAGE: u16 = 0x0020;
pub const BATTERY_PERCENTAGE_REMAINING: u16 = 0x0021;
pub const BATTERY_SIZE: u16 = 0x0031;
pub const BATTERY_QUANTITY: u16 = 0x0033;
pub const BATTERY_RATED_VOLTAGE: u16 = 0x0034;
pub const BATTERY_ALARM_MASK: u16 = 0x0035;
pub const BATTERY_VOLTAGE_MIN_THRESHOLD: u16 = 0x0036;
pub const BATTERY_VOLTAGE_THRESHOLD_1: u16 = 0x0037;
pub const BATTERY_VOLTAGE_THRESHOLD_2: u16 = 0x0038;
pub const BATTERY_VOLTAGE_THRESHOLD_3: u16 = 0x0039;
pub const BATTERY_ALARM_STATE: u16 = 0x003E;

pub const UNKNOWN: u8 = 0xFF;
pub const FULL_X2: u8 = 200;
pub const JITTER_MV: u16 = 20;
pub const RISE_MV: u16 = 100;
pub const ALARMS: u8 = 0x0F;
pub const RECORD_LEN: usize = 9;

const RECORD_VERSION: u8 = 1;
const NO_THRESHOLD: u8 = 0xFF;
const T_MAP8: u8 = 0x18;
const T_MAP32: u8 = 0x1B;
const T_U8: u8 = 0x20;
const T_U16: u8 = 0x21;
const T_ENUM8: u8 = 0x30;

#[doc = include_str!("../../docs/power-config-attributes.md")]
pub const ATTRIBUTES: [(u16, AttrInfo); 12] = [
    (BATTERY_VOLTAGE, AttrInfo { ty: T_U8, writable: false, reportable: true }),
    (BATTERY_PERCENTAGE_REMAINING, AttrInfo { ty: T_U8, writable: false, reportable: true }),
    (BATTERY_SIZE, AttrInfo { ty: T_ENUM8, writable: false, reportable: false }),
    (BATTERY_QUANTITY, AttrInfo { ty: T_U8, writable: false, reportable: false }),
    (BATTERY_RATED_VOLTAGE, AttrInfo { ty: T_U8, writable: false, reportable: false }),
    (BATTERY_ALARM_MASK, AttrInfo { ty: T_MAP8, writable: true, reportable: false }),
    (BATTERY_VOLTAGE_MIN_THRESHOLD, AttrInfo { ty: T_U8, writable: true, reportable: false }),
    (BATTERY_VOLTAGE_THRESHOLD_1, AttrInfo { ty: T_U8, writable: true, reportable: false }),
    (BATTERY_VOLTAGE_THRESHOLD_2, AttrInfo { ty: T_U8, writable: true, reportable: false }),
    (BATTERY_VOLTAGE_THRESHOLD_3, AttrInfo { ty: T_U8, writable: true, reportable: false }),
    (BATTERY_ALARM_STATE, AttrInfo { ty: T_MAP32, writable: false, reportable: true }),
    (super::zcl::CLUSTER_REVISION, AttrInfo { ty: T_U16, writable: false, reportable: false }),
];
#[doc = include_str!("../../docs/power-config-size.md")]
pub mod size {
    pub const NO_BATTERY: u8 = 0x00;
    pub const BUILT_IN: u8 = 0x01;
    pub const OTHER: u8 = 0x02;
    pub const AA: u8 = 0x03;
    pub const AAA: u8 = 0x04;
    pub const C: u8 = 0x05;
    pub const D: u8 = 0x06;
    pub const CR2: u8 = 0x07;
    pub const CR123A: u8 = 0x08;
    pub const UNKNOWN: u8 = 0xFF;
}
#[doc = include_str!("../../docs/battery-profile.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryProfile {
    pub size: u8,
    pub quantity: u8,
    pub rated_100mv: u8,
    pub empty_mv: u16,
    pub full_mv: u16,
}
#[doc = include_str!("../../docs/battery.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    ep: u8,
    profile: BatteryProfile,
    millivolts: Option<u16>,
    alarm_state: u32,
    alarm_mask: u8,
    min_threshold: u8,
    thresholds: [u8; 3],
}

const fn armed(threshold: u8) -> bool {
    threshold != 0 && threshold != NO_THRESHOLD
}

const fn ordered(min: u8, thresholds: [u8; 3]) -> bool {
    let all = [min, thresholds[0], thresholds[1], thresholds[2]];
    let mut below = 0u8;
    let mut i = 0;
    while i < all.len() {
        if armed(all[i]) {
            if all[i] <= below {
                return false;
            }
            below = all[i];
        }
        i += 1;
    }
    true
}

#[doc = include_str!("../../docs/power-config-attributes-fn.md")]
#[inline]
pub fn attributes(each: &mut dyn FnMut(u16, AttrInfo)) {
    for (id, info) in ATTRIBUTES {
        each(id, info);
    }
}

impl Battery {
    #[doc = include_str!("../../docs/battery-new.md")]
    pub const fn new(ep: u8, profile: BatteryProfile) -> Battery {
        assert!(profile.empty_mv < profile.full_mv, "a battery is empty below the voltage at which it is full");
        Battery { ep, profile, millivolts: None, alarm_state: 0, alarm_mask: 0, min_threshold: 0, thresholds: [0; 3] }
    }
    #[doc = include_str!("../../docs/battery-with-alarms.md")]
    pub const fn with_alarms(self, mask: u8, min: u8, thresholds: [u8; 3]) -> Battery {
        assert!(mask & !ALARMS == 0, "BatteryAlarmMask has the bits 0 to 3 of Table 3-24");
        assert!(ordered(min, thresholds), "ZCL8 3.3.2.2.4.8: the thresholds rise from BatteryVoltageMinThreshold to BatteryVoltageThreshold3");
        Battery { alarm_mask: mask, min_threshold: min, thresholds, ..self }
    }

    pub const fn profile(&self) -> BatteryProfile {
        self.profile
    }

    pub const fn millivolts(&self) -> Option<u16> {
        self.millivolts
    }
    #[doc = include_str!("../../docs/battery-voltage.md")]
    pub const fn voltage(&self) -> u8 {
        match self.millivolts {
            Some(mv) if mv / 100 < UNKNOWN as u16 => (mv / 100) as u8,
            Some(_) => UNKNOWN - 1,
            None => UNKNOWN,
        }
    }
    #[doc = include_str!("../../docs/battery-percentage.md")]
    pub const fn percentage_x2(&self) -> u8 {
        let BatteryProfile { empty_mv, full_mv, .. } = self.profile;
        match self.millivolts {
            None => UNKNOWN,
            Some(mv) if mv <= empty_mv => 0,
            Some(mv) if mv >= full_mv => FULL_X2,
            Some(mv) => ((mv - empty_mv) as u32 * FULL_X2 as u32 / (full_mv - empty_mv) as u32) as u8,
        }
    }

    pub const fn alarm_state(&self) -> u32 {
        self.alarm_state
    }

    pub const fn alarm_mask(&self) -> u8 {
        self.alarm_mask
    }

    pub const fn thresholds(&self) -> (u8, [u8; 3]) {
        (self.min_threshold, self.thresholds)
    }

    fn attr(&self, id: u16) -> Attr {
        Attr { ep: self.ep, cluster: CLUSTER, id, mfr: None }
    }
    #[doc = include_str!("../../docs/battery-announces.md")]
    pub fn announces(&self, at: Attr) -> bool {
        (at.ep, at.cluster, at.mfr) == (self.ep, CLUSTER, None) && matches!(at.id, BATTERY_VOLTAGE | BATTERY_PERCENTAGE_REMAINING | BATTERY_ALARM_STATE)
    }

    fn alarms(&self) -> u32 {
        if self.millivolts.is_none() {
            return 0;
        }
        let v = self.voltage();
        let levels = [self.min_threshold, self.thresholds[0], self.thresholds[1], self.thresholds[2]];
        let mut state = 0;
        for (bit, t) in levels.into_iter().enumerate() {
            let was = self.alarm_state & 1 << bit != 0;
            let enabled = self.alarm_mask & 1 << bit != 0 && armed(t);
            if enabled && (v < t || (was && v == t)) {
                state |= 1 << bit;
            }
        }
        state
    }

    fn settle<H: Hal>(&mut self, cx: &mut Cx<'_, H>, before: (u8, u8, u32)) {
        self.alarm_state = self.alarms();
        let after = (self.voltage(), self.percentage_x2(), self.alarm_state);
        for (id, changed) in [(BATTERY_VOLTAGE, before.0 != after.0), (BATTERY_PERCENTAGE_REMAINING, before.1 != after.1), (BATTERY_ALARM_STATE, before.2 != after.2)] {
            if changed {
                cx.changed(self.attr(id));
            }
        }
    }

    fn visible(&self) -> (u8, u8, u32) {
        (self.voltage(), self.percentage_x2(), self.alarm_state)
    }
    #[doc = include_str!("../../docs/battery-measured.md")]
    pub fn measured<H: Hal>(&mut self, cx: &mut Cx<'_, H>, millivolts: u16) {
        let before = self.visible();
        match self.millivolts {
            Some(held) if millivolts.saturating_add(JITTER_MV) >= held && millivolts < held.saturating_add(RISE_MV) => {}
            _ => self.millivolts = Some(millivolts),
        }
        self.settle(cx, before);
    }
    #[doc = include_str!("../../docs/battery-read.md")]
    pub fn read(&self, id: u16, out: &mut Long) -> Status {
        match id {
            BATTERY_VOLTAGE => out.u8(self.voltage()),
            BATTERY_PERCENTAGE_REMAINING => out.u8(self.percentage_x2()),
            BATTERY_SIZE => out.u8(self.profile.size),
            BATTERY_QUANTITY => out.u8(self.profile.quantity),
            BATTERY_RATED_VOLTAGE => out.u8(self.profile.rated_100mv),
            BATTERY_ALARM_MASK => out.u8(self.alarm_mask),
            BATTERY_VOLTAGE_MIN_THRESHOLD => out.u8(self.min_threshold),
            BATTERY_VOLTAGE_THRESHOLD_1..=BATTERY_VOLTAGE_THRESHOLD_3 => out.u8(self.thresholds[(id - BATTERY_VOLTAGE_THRESHOLD_1) as usize]),
            BATTERY_ALARM_STATE => out.u32(self.alarm_state),
            super::zcl::CLUSTER_REVISION => out.u16(REVISION),
            _ => return Status::UNSUPPORTED_ATTRIBUTE,
        }
        Status::SUCCESS
    }

    fn with(&self, id: u16, value: u8) -> Option<Battery> {
        let mut b = *self;
        match id {
            BATTERY_ALARM_MASK => b.alarm_mask = value,
            BATTERY_VOLTAGE_MIN_THRESHOLD => b.min_threshold = value,
            BATTERY_VOLTAGE_THRESHOLD_1..=BATTERY_VOLTAGE_THRESHOLD_3 => b.thresholds[(id - BATTERY_VOLTAGE_THRESHOLD_1) as usize] = value,
            _ => return None,
        }
        Some(b)
    }
    #[doc = include_str!("../../docs/battery-check.md")]
    pub fn check(&self, id: u16, value: &[u8]) -> Status {
        let Some(b) = value.first().and_then(|v| self.with(id, *v)) else {
            return Status::READ_ONLY;
        };
        if b.alarm_mask & !ALARMS != 0 || !ordered(b.min_threshold, b.thresholds) {
            return Status::INVALID_VALUE;
        }
        Status::SUCCESS
    }
    #[doc = include_str!("../../docs/battery-write.md")]
    pub fn write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, id: u16, value: &[u8]) {
        if let Some(b) = value.first().and_then(|v| self.with(id, *v)) {
            let before = self.visible();
            *self = b;
            self.settle(cx, before);
        }
    }
    #[doc = include_str!("../../docs/battery-record.md")]
    pub fn record(&self) -> [u8; RECORD_LEN] {
        let [lo, hi] = self.millivolts.unwrap_or(0).to_le_bytes();
        let [t1, t2, t3] = self.thresholds;
        [RECORD_VERSION, lo, hi, self.alarm_state as u8, self.alarm_mask, self.min_threshold, t1, t2, t3]
    }
    #[doc = include_str!("../../docs/battery-restore.md")]
    pub fn restore(&mut self, record: &[u8]) -> bool {
        let &[RECORD_VERSION, lo, hi, state, mask, min, t1, t2, t3] = record else {
            return false;
        };
        if mask & !ALARMS != 0 || state & !ALARMS != 0 || !ordered(min, [t1, t2, t3]) {
            return false;
        }
        let mv = u16::from_le_bytes([lo, hi]);
        *self = Battery { millivolts: (mv != 0).then_some(mv), alarm_state: state as u32, alarm_mask: mask, min_threshold: min, thresholds: [t1, t2, t3], ..*self };
        true
    }
}
