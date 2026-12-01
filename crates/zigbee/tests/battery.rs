#![cfg(feature = "power-config")]

use crate::application::Rig;
use zigbee::hal::Hal;
use zigbee::stack::basic::{self, BasicInfo, PowerSource};
use zigbee::stack::power_config::{self as pc, size, Battery, BatteryProfile, RECORD_LEN};
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, NodeInfo, ReportDefault, Status, ZclCommand};
use zigbee::util::Long;

const EP: u8 = 1;
const POWER: u16 = pc::CLUSTER;
const BASIC: u16 = basic::CLUSTER;
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: 0x0104, device_id: 0x0302, device_version: 0, in_clusters: &[BASIC, POWER], out_clusters: &[] }];
const PROFILE: BatteryProfile = BatteryProfile { size: size::AA, quantity: 2, rated_100mv: 30, empty_mv: 2000, full_mv: 3000 };
const PERCENTAGE: Attr = Attr { ep: EP, cluster: POWER, id: pc::BATTERY_PERCENTAGE_REMAINING, mfr: None };
const ALARM_STATE: Attr = Attr { ep: EP, cluster: POWER, id: pc::BATTERY_ALARM_STATE, mfr: None };
const T_U8: u8 = 0x20;
const T_MAP8: u8 = 0x18;
const T_MAP32: u8 = 0x1B;
const HOUR_MS: u32 = 3_600_000;
const SUCCESS: u8 = 0x00;
const INVALID_VALUE: u8 = 0x87;
const READ_ONLY: u8 = 0x88;
const UNREPORTABLE: u8 = 0x8C;

static DEFAULTS: [ReportDefault; 2] = [ReportDefault::new(PERCENTAGE, 3600, 43200, 2), ReportDefault::new(ALARM_STATE, 0, 0, 0)];

struct Sensor {
    battery: Battery,
    stored: Option<[u8; RECORD_LEN]>,
}

impl Sensor {
    fn new() -> Sensor {
        Sensor { battery: Battery::new(EP, PROFILE), stored: None }
    }
}

impl Application for Sensor {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        match (ep, cluster, mfr) {
            (EP, BASIC, None) => basic::attributes(each),
            (EP, POWER, None) => pc::attributes(each),
            _ => {}
        }
    }

    fn read<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        let status = match at.cluster {
            POWER => self.battery.read(at.id, out),
            _ => basic::read(&self.basic(cx.node()).unwrap(), at.id, out),
        };
        assert_eq!(status, Status::SUCCESS, "{at:?}");
    }

    fn check(&self, at: Attr, value: &[u8]) -> Status {
        match at.cluster {
            POWER => self.battery.check(at.id, value),
            _ => Status::READ_ONLY,
        }
    }

    fn write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, value: &[u8]) {
        if at.cluster == POWER {
            self.battery.write(cx, at.id, value);
            self.stored = Some(self.battery.record());
        }
    }

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }

    fn announces(&self, at: Attr) -> bool {
        self.battery.announces(at)
    }

    fn default_reports(&self) -> &'static [ReportDefault] {
        &DEFAULTS
    }

    fn spreads_reports(&self) -> bool {
        false
    }

    fn basic(&self, node: &NodeInfo) -> Option<BasicInfo> {
        Some(BasicInfo { power_source: PowerSource::Battery, ..BasicInfo::new(node) })
    }
}

type Device = Rig<Sensor>;

fn measure(rig: &mut Device, millivolts: u16) {
    rig.stack.with_app(|app, cx| app.battery.measured(cx, millivolts));
}

fn fit(rig: &mut Device, battery: Battery) {
    rig.stack.app_mut().battery = battery;
}

fn read(rig: &mut Device, id: u16) -> Vec<u8> {
    let answers = rig.asked(EP, POWER, 0x00, 0x00, &id.to_le_bytes());
    assert_eq!(answers.len(), 1, "{id:#06x}");
    let f = &answers[0].1;
    assert_eq!(f[..5], [0x18, 0x01, id as u8, (id >> 8) as u8, SUCCESS], "{id:#06x}");
    f[5..].to_vec()
}

fn write(rig: &mut Device, id: u16, ty: u8, value: u8) -> Vec<u8> {
    let p = [id as u8, (id >> 8) as u8, ty, value];
    let answers = rig.asked(EP, POWER, 0x00, 0x02, &p);
    assert_eq!(answers.len(), 1, "{id:#06x}");
    answers[0].1[2..].to_vec()
}

fn configure(rig: &mut Device, id: u16, ty: u8, min_s: u16, max_s: u16, change: u8) -> Vec<u8> {
    let mut p = vec![0x00, id as u8, (id >> 8) as u8, ty];
    p.extend_from_slice(&min_s.to_le_bytes());
    p.extend_from_slice(&max_s.to_le_bytes());
    p.push(change);
    rig.asked(EP, POWER, 0x00, 0x06, &p).into_iter().flat_map(|(_, f)| f[2..].to_vec()).collect()
}

fn records(f: &[u8]) -> Vec<(u16, u32)> {
    let mut out = vec![];
    let mut i = 0;
    while i + 3 <= f.len() {
        let id = u16::from_le_bytes([f[i], f[i + 1]]);
        let n = if f[i + 2] == T_MAP32 { 4 } else { 1 };
        let mut v = [0u8; 4];
        v[..n].copy_from_slice(&f[i + 3..i + 3 + n]);
        out.push((id, u32::from_le_bytes(v)));
        i += 3 + n;
    }
    out
}

fn reports(rig: &Device) -> Vec<Vec<(u16, u32)>> {
    rig.reports_of(POWER).iter().map(|(_, f)| records(f)).collect()
}

fn reported(rig: &Device, id: u16) -> Vec<u32> {
    reports(rig).into_iter().flatten().filter(|(a, _)| *a == id).map(|(_, v)| v).collect()
}

fn bound() -> Device {
    let mut rig = Rig::joined(Sensor::new());
    assert_eq!(rig.bind_to(EP, POWER), 0x00);
    rig.run(100);
    rig
}

fn leap(rig: &mut Device, ms: u32) {
    let end = rig.net.now().wrapping_add(ms);
    while (end.wrapping_sub(rig.net.now()) as i32) > 0 {
        let now = rig.net.now();
        let next = rig.stack.next_deadline(now).unwrap_or(end);
        let wait = if rig.stack.wants_poll() { 1 } else { next.wrapping_sub(now).clamp(1, end.wrapping_sub(now)) };
        rig.net.run(wait);
        rig.stack.step();
    }
}

#[test]
fn voltage_and_percentage_read_in_the_units_of_the_cluster() {
    let mut rig = Rig::joined(Sensor::new());
    assert_eq!((read(&mut rig, pc::BATTERY_VOLTAGE), read(&mut rig, pc::BATTERY_PERCENTAGE_REMAINING)), (vec![T_U8, 0xFF], vec![T_U8, 0xFF]), "unknown before the first measurement");
    measure(&mut rig, 3000);
    assert_eq!((read(&mut rig, pc::BATTERY_VOLTAGE), read(&mut rig, pc::BATTERY_PERCENTAGE_REMAINING)), (vec![T_U8, 0x1E], vec![T_U8, 0xC8]), "3.0 V, 100 %");
    measure(&mut rig, 2500);
    assert_eq!((read(&mut rig, pc::BATTERY_VOLTAGE), read(&mut rig, pc::BATTERY_PERCENTAGE_REMAINING)), (vec![T_U8, 0x19], vec![T_U8, 0x64]), "2.5 V, 50 %");
    for (id, value) in [
        (pc::BATTERY_SIZE, vec![0x30, size::AA]),
        (pc::BATTERY_QUANTITY, vec![T_U8, 2]),
        (pc::BATTERY_RATED_VOLTAGE, vec![T_U8, 30]),
        (pc::BATTERY_ALARM_MASK, vec![T_MAP8, 0]),
        (pc::BATTERY_VOLTAGE_MIN_THRESHOLD, vec![T_U8, 0]),
        (pc::BATTERY_VOLTAGE_THRESHOLD_1, vec![T_U8, 0]),
        (pc::BATTERY_VOLTAGE_THRESHOLD_2, vec![T_U8, 0]),
        (pc::BATTERY_VOLTAGE_THRESHOLD_3, vec![T_U8, 0]),
        (pc::BATTERY_ALARM_STATE, vec![T_MAP32, 0, 0, 0, 0]),
        (0xFFFD, vec![0x21, 2, 0]),
    ] {
        assert_eq!(read(&mut rig, id), value, "{id:#06x}");
    }
    let answers = rig.asked(EP, POWER, 0x00, 0x00, &0x0000u16.to_le_bytes());
    assert_eq!(answers, [(EP, vec![0x18, 0x01, 0x00, 0x00, 0x86])], "no mains attributes");
}

#[test]
fn the_percentage_saturates_at_both_ends() {
    let mut rig = Rig::joined(Sensor::new());
    for (mv, volts, x2) in [(0, 0x00, 0x00), (1500, 0x0F, 0x00), (1999, 0x13, 0x00), (2000, 0x14, 0x00), (2004, 0x14, 0x00), (2005, 0x14, 0x01), (2995, 0x1D, 0xC7), (2999, 0x1D, 0xC7), (3000, 0x1E, 0xC8), (3001, 0x1E, 0xC8), (4200, 0x2A, 0xC8), (25_499, 0xFE, 0xC8), (0xFFFF, 0xFE, 0xC8)] {
        fit(&mut rig, Battery::new(EP, PROFILE));
        measure(&mut rig, mv);
        let b = rig.stack.app().battery;
        assert_eq!((b.voltage(), b.percentage_x2()), (volts, x2), "{mv} mV");
    }
    assert_eq!((read(&mut rig, pc::BATTERY_VOLTAGE), read(&mut rig, pc::BATTERY_PERCENTAGE_REMAINING)), (vec![T_U8, 0xFE], vec![T_U8, 0xC8]), "0xFF stays the unknown reading");
}

#[test]
fn a_reading_that_only_jitters_changes_nothing_and_reports_nothing() {
    let mut rig = bound();
    assert_eq!(configure(&mut rig, pc::BATTERY_PERCENTAGE_REMAINING, T_U8, 0, 0, 1), [SUCCESS]);
    assert_eq!(configure(&mut rig, pc::BATTERY_VOLTAGE, T_U8, 0, 0, 1), [SUCCESS], "BatteryVoltage reportable as a manufacturer option");
    rig.run(100);
    measure(&mut rig, 2505);
    rig.run(100);
    assert_eq!((reported(&rig, pc::BATTERY_PERCENTAGE_REMAINING).last(), reported(&rig, pc::BATTERY_VOLTAGE)), (Some(&101), vec![25]), "the first measurement goes out");
    let percentages = reported(&rig, pc::BATTERY_PERCENTAGE_REMAINING).len();
    let before = reports(&rig).len();
    for mv in [2495, 2515, 2504, 2506, 2500, 2510, 2496, 2514, 2505, 2499, 2501] {
        measure(&mut rig, mv);
        rig.run(100);
        assert_eq!(rig.stack.app().battery.millivolts(), Some(2505), "{mv} mV");
    }
    assert_eq!(reports(&rig).len(), before, "no Report Attributes");
    assert_eq!((read(&mut rig, pc::BATTERY_VOLTAGE), read(&mut rig, pc::BATTERY_PERCENTAGE_REMAINING)), (vec![T_U8, 25], vec![T_U8, 101]));
    measure(&mut rig, 2505 - pc::JITTER_MV - 1);
    rig.run(100);
    assert_eq!(reported(&rig, pc::BATTERY_PERCENTAGE_REMAINING)[percentages..], [96], "a real fall is taken");
}

#[test]
fn a_new_battery_raises_the_percentage_again() {
    let mut rig = Rig::joined(Sensor::new());
    measure(&mut rig, 2300);
    assert_eq!(read(&mut rig, pc::BATTERY_PERCENTAGE_REMAINING), [T_U8, 60]);
    measure(&mut rig, 2300 + pc::RISE_MV - 1);
    assert_eq!(read(&mut rig, pc::BATTERY_PERCENTAGE_REMAINING), [T_U8, 60], "a battery recovering at rest");
    measure(&mut rig, 2300 - pc::JITTER_MV);
    assert_eq!(read(&mut rig, pc::BATTERY_PERCENTAGE_REMAINING), [T_U8, 60]);
    measure(&mut rig, 2279);
    assert_eq!(read(&mut rig, pc::BATTERY_PERCENTAGE_REMAINING), [T_U8, 55]);
    measure(&mut rig, 2279 + pc::RISE_MV);
    assert_eq!(read(&mut rig, pc::BATTERY_PERCENTAGE_REMAINING), [T_U8, 75], "a rise by the margin");
    measure(&mut rig, 3000);
    assert_eq!((read(&mut rig, pc::BATTERY_VOLTAGE), read(&mut rig, pc::BATTERY_PERCENTAGE_REMAINING)), (vec![T_U8, 0x1E], vec![T_U8, 0xC8]), "a new battery");
}

#[test]
fn crossing_a_threshold_sets_its_bit_and_reports_the_alarm_state_once() {
    let mut rig = bound();
    for (id, value) in [(pc::BATTERY_VOLTAGE_THRESHOLD_3, 28), (pc::BATTERY_VOLTAGE_THRESHOLD_2, 26), (pc::BATTERY_VOLTAGE_THRESHOLD_1, 24), (pc::BATTERY_VOLTAGE_MIN_THRESHOLD, 22)] {
        assert_eq!(write(&mut rig, id, T_U8, value), [SUCCESS], "{id:#06x}");
    }
    assert_eq!(write(&mut rig, pc::BATTERY_ALARM_MASK, T_MAP8, 0x0F), [SUCCESS]);
    measure(&mut rig, 3000);
    rig.run(100);
    assert_eq!(reported(&rig, pc::BATTERY_ALARM_STATE), [], "no alarm, no change");
    let mut seen = vec![];
    for (mv, state) in [(2790, 0x08), (2590, 0x0C), (2390, 0x0E), (2190, 0x0F)] {
        measure(&mut rig, mv);
        rig.run(100);
        seen.push(state);
        assert_eq!(reported(&rig, pc::BATTERY_ALARM_STATE), seen, "{mv} mV");
        measure(&mut rig, mv - 10);
        rig.run(100);
        assert_eq!(reported(&rig, pc::BATTERY_ALARM_STATE), seen, "once");
    }
    assert_eq!(read(&mut rig, pc::BATTERY_ALARM_STATE), [T_MAP32, 0x0F, 0, 0, 0]);
    for (bit, mv) in [(0, 2190), (1, 2390), (2, 2590), (3, 2790)] {
        let mask = 0x0F & !(1 << bit);
        fit(&mut rig, Battery::new(EP, PROFILE).with_alarms(mask, 22, [24, 26, 28]));
        measure(&mut rig, 3000);
        measure(&mut rig, mv);
        rig.run(100);
        let higher: u32 = 0x0F & !((2 << bit) - 1);
        assert_eq!(rig.stack.app().battery.alarm_state(), higher, "bit {bit} masked off, the higher thresholds crossed too");
        if higher != 0 {
            seen.push(higher);
        }
        assert_eq!(reported(&rig, pc::BATTERY_ALARM_STATE), seen, "bit {bit}");
    }
    fit(&mut rig, Battery::new(EP, PROFILE).with_alarms(0x08, 22, [24, 26, 28]));
    measure(&mut rig, 3000);
    measure(&mut rig, 2100);
    assert_eq!(rig.stack.app().battery.alarm_state(), 0x08, "below every threshold, only bit 3 enabled");
}

#[test]
fn recovering_above_the_threshold_clears_the_bit() {
    let mut rig = bound();
    fit(&mut rig, Battery::new(EP, PROFILE).with_alarms(0x01, 22, [0; 3]));
    measure(&mut rig, 2150);
    rig.run(100);
    assert_eq!(reported(&rig, pc::BATTERY_ALARM_STATE), [0x01], "21 below 22");
    measure(&mut rig, 2250);
    rig.run(100);
    assert_eq!((rig.stack.app().battery.voltage(), reported(&rig, pc::BATTERY_ALARM_STATE)), (22, vec![0x01]), "at the threshold it stays");
    measure(&mut rig, 2350);
    rig.run(100);
    assert_eq!(reported(&rig, pc::BATTERY_ALARM_STATE), [0x01, 0x00], "above it, cleared");
    measure(&mut rig, 2150);
    rig.run(100);
    assert_eq!(reported(&rig, pc::BATTERY_ALARM_STATE), [0x01, 0x00, 0x01]);
    assert_eq!(write(&mut rig, pc::BATTERY_ALARM_MASK, T_MAP8, 0x00), [SUCCESS]);
    rig.run(100);
    assert_eq!(reported(&rig, pc::BATTERY_ALARM_STATE), [0x01, 0x00, 0x01, 0x00], "the mask switched off");
    assert_eq!(write(&mut rig, pc::BATTERY_ALARM_MASK, T_MAP8, 0x01), [SUCCESS]);
    assert_eq!(write(&mut rig, pc::BATTERY_VOLTAGE_MIN_THRESHOLD, T_U8, 0xFF), [SUCCESS]);
    rig.run(100);
    assert_eq!(reported(&rig, pc::BATTERY_ALARM_STATE), [0x01, 0x00, 0x01, 0x00, 0x01, 0x00], "set by the mask, cleared by the non-value");
}

#[test]
fn thresholds_out_of_order_are_refused() {
    let mut rig = Rig::joined(Sensor::new());
    let (min, t1, t2, t3) = (pc::BATTERY_VOLTAGE_MIN_THRESHOLD, pc::BATTERY_VOLTAGE_THRESHOLD_1, pc::BATTERY_VOLTAGE_THRESHOLD_2, pc::BATTERY_VOLTAGE_THRESHOLD_3);
    for (id, value, accepted) in [
        (min, 24, false),
        (min, 30, false),
        (min, 23, true),
        (min, 0, true),
        (min, 0xFF, true),
        (t1, 22, false),
        (t1, 26, false),
        (t1, 21, false),
        (t1, 25, true),
        (t2, 24, false),
        (t2, 28, false),
        (t2, 27, true),
        (t3, 26, false),
        (t3, 25, false),
        (t3, 29, true),
        (t3, 0, true),
        (t3, 0xFF, true),
    ] {
        fit(&mut rig, Battery::new(EP, PROFILE).with_alarms(0x0F, 22, [24, 26, 28]));
        let before = read(&mut rig, id);
        let status = write(&mut rig, id, T_U8, value);
        if accepted {
            assert_eq!((status, read(&mut rig, id)), (vec![SUCCESS], vec![T_U8, value]), "{id:#06x} = {value}");
        } else {
            assert_eq!((status, read(&mut rig, id)), (vec![INVALID_VALUE, id as u8, (id >> 8) as u8], before), "{id:#06x} = {value}");
        }
    }
    fit(&mut rig, Battery::new(EP, PROFILE));
    for (id, value) in [(t1, 24), (min, 22), (t3, 28), (t2, 26)] {
        assert_eq!(write(&mut rig, id, T_U8, value), [SUCCESS], "from the defaults in any order: {id:#06x}");
    }
    assert_eq!(rig.stack.app().battery.thresholds(), (22, [24, 26, 28]));
    assert_eq!(write(&mut rig, pc::BATTERY_ALARM_MASK, T_MAP8, 0x10), [INVALID_VALUE, 0x35, 0x00], "no bit 4 in Table 3-24");
    assert_eq!(write(&mut rig, pc::BATTERY_SIZE, 0x30, size::CR123A), [READ_ONLY, 0x31, 0x00], "the profile is read-only");
    assert_eq!(write(&mut rig, pc::BATTERY_PERCENTAGE_REMAINING, T_U8, 0), [READ_ONLY, 0x21, 0x00]);
    assert_eq!(rig.stack.app().stored, Some(rig.stack.app().battery.record()), "the application kept what was written");
}

#[test]
#[should_panic(expected = "3.3.2.2.4.8")]
fn thresholds_out_of_order_are_refused_in_the_build_too() {
    let _ = Battery::new(EP, PROFILE).with_alarms(0x0F, 24, [24, 26, 28]);
}

#[test]
#[should_panic(expected = "empty below")]
fn a_profile_full_at_its_empty_voltage_is_refused() {
    let _ = Battery::new(EP, BatteryProfile { full_mv: 2000, ..PROFILE });
}

#[test]
fn the_default_report_of_the_percentage_starts_with_a_binding() {
    let mut rig = Rig::joined(Sensor::new());
    measure(&mut rig, 2800);
    leap(&mut rig, 13 * HOUR_MS);
    assert_eq!(reports(&rig), Vec::<Vec<(u16, u32)>>::new(), "no binding, no report");
    let p = [0x00, PERCENTAGE.id as u8, (PERCENTAGE.id >> 8) as u8];
    let seq = rig.send(EP, POWER, &[0x00], 0x08, &p);
    rig.run(10_000);
    let config: Vec<(u8, Vec<u8>)> = rig.answers(POWER, 1, seq).into_iter().map(|(ep, f)| (ep, [&f[..1], &f[2..]].concat())).collect();
    assert_eq!(config, [(EP, vec![0x18, 0x09, 0x00, 0x00, 0x21, 0x00, T_U8, 0x10, 0x0E, 0xC0, 0xA8, 0x02])], "3600, 43200, 2, answered at the next poll of the parent");
    assert_eq!(rig.bind_to(EP, POWER), 0x00);
    leap(&mut rig, 12 * HOUR_MS + 60_000);
    assert_eq!(reported(&rig, pc::BATTERY_PERCENTAGE_REMAINING), [160], "its periodic report, without Configure Reporting");
    measure(&mut rig, 2790);
    leap(&mut rig, 2 * HOUR_MS);
    assert_eq!(reported(&rig, pc::BATTERY_PERCENTAGE_REMAINING), [160], "a change of half a percent is not reported");
    measure(&mut rig, 2700);
    leap(&mut rig, HOUR_MS);
    assert_eq!(reported(&rig, pc::BATTERY_PERCENTAGE_REMAINING), [160, 140], "one of 10 % is");
    assert_eq!(reported(&rig, pc::BATTERY_ALARM_STATE), [], "the alarm state only on a change");
}

#[test]
fn measuring_asks_for_no_wakeup_of_its_own() {
    let mut rig = bound();
    fit(&mut rig, Battery::new(EP, PROFILE).with_alarms(0x01, 27, [0; 3]));
    measure(&mut rig, 2800);
    leap(&mut rig, 2 * HOUR_MS);
    for mv in [2800, 2790, 2810, 2781, 2899] {
        let now = rig.net.now();
        let before = rig.stack.next_deadline(now);
        measure(&mut rig, mv);
        assert_eq!(rig.stack.next_deadline(now), before, "{mv} mV");
    }
    let now = rig.net.now();
    assert_ne!(rig.stack.next_deadline(now), Some(now));
    measure(&mut rig, 2690);
    assert_eq!(rig.stack.next_deadline(now), Some(now), "the alarm state changed and is due");
}

#[test]
fn discover_attributes_lists_the_attributes_of_the_first_version() {
    let mut rig = Rig::joined(Sensor::new());
    let answers = rig.asked(EP, POWER, 0x00, 0x0C, &[0x00, 0x00, 40]);
    let mut listed = vec![0x18, 0x0D, 0x01];
    for (id, info) in pc::ATTRIBUTES {
        listed.extend_from_slice(&id.to_le_bytes());
        listed.push(info.ty);
    }
    assert_eq!(answers, [(EP, listed)]);
    let ids: Vec<u16> = pc::ATTRIBUTES.iter().map(|a| a.0).collect();
    assert_eq!(ids, [0x0020, 0x0021, 0x0031, 0x0033, 0x0034, 0x0035, 0x0036, 0x0037, 0x0038, 0x0039, 0x003E, 0xFFFD]);
    let reportable: Vec<u16> = pc::ATTRIBUTES.iter().filter(|a| a.1.reportable).map(|a| a.0).collect();
    assert_eq!(reportable, [0x0020, 0x0021, 0x003E]);
    assert_eq!(configure(&mut rig, pc::BATTERY_SIZE, 0x30, 0, 0, 0), [UNREPORTABLE, 0x00, 0x31, 0x00]);
    assert_eq!(configure(&mut rig, pc::BATTERY_ALARM_STATE, T_MAP32, 0, 60, 0)[..1], [SUCCESS]);
    let mut out = Long::new();
    assert_eq!(Battery::new(EP, PROFILE).read(0x0030, &mut out), Status::UNSUPPORTED_ATTRIBUTE);
    assert!(out.is_empty(), "nothing for BatteryManufacturer");
    assert_eq!(core::mem::size_of::<Battery>(), 24, "docs/battery.md");
}

#[test]
fn the_record_brings_the_battery_back() {
    let mut rig = Rig::joined(Sensor::new());
    fit(&mut rig, Battery::new(EP, PROFILE).with_alarms(0x0F, 22, [24, 26, 28]));
    measure(&mut rig, 2350);
    let kept = rig.stack.app().battery;
    let record = kept.record();
    let mut back = Battery::new(EP, PROFILE);
    assert!(back.restore(&record));
    assert_eq!(back, kept);
    assert_eq!((back.millivolts(), back.alarm_state(), back.alarm_mask(), back.thresholds()), (Some(2350), 0x0E, 0x0F, (22, [24, 26, 28])));
    let mut fresh = Battery::new(EP, PROFILE);
    assert!(fresh.restore(&Battery::new(EP, PROFILE).record()));
    assert_eq!(fresh.voltage(), 0xFF, "not measured stays unknown");
    for bad in [&record[..RECORD_LEN - 1], &[&[2][..], &record[1..]].concat(), &[1, 0, 0, 0, 0x10, 0, 0, 0, 0], &[1, 0, 0, 0, 0x0F, 24, 24, 0, 0]] {
        let mut b = Battery::new(EP, PROFILE);
        assert!(!b.restore(bad), "{bad:?}");
        assert_eq!(b, Battery::new(EP, PROFILE));
    }
}

#[test]
fn the_battery_announces_its_own_three_attributes_and_no_other() {
    let b = Battery::new(EP, PROFILE);
    let at = |ep: u8, cluster: u16, id: u16, mfr: Option<u16>| Attr { ep, cluster, id, mfr };
    for id in [pc::BATTERY_VOLTAGE, pc::BATTERY_PERCENTAGE_REMAINING, pc::BATTERY_ALARM_STATE] {
        assert!(b.announces(at(EP, POWER, id, None)), "{id:04X}");
        assert!(!b.announces(at(EP + 1, POWER, id, None)), "{id:04X} of another endpoint");
        assert!(!b.announces(at(EP, BASIC, id, None)), "{id:04X} of another cluster");
        assert!(!b.announces(at(EP, POWER, id, Some(0x1234))), "{id:04X} of a manufacturer");
    }
    assert!(!b.announces(at(EP, POWER, pc::BATTERY_SIZE, None)), "the battery size is not measured");
}

#[test]
fn only_the_alarm_mask_and_the_thresholds_are_written_and_each_with_a_value() {
    let b = Battery::new(EP, PROFILE);
    assert_eq!(b.check(pc::BATTERY_VOLTAGE, &[30]), Status::READ_ONLY, "BatteryVoltage is measured, read only (ZCL8 3.3.2.2.3)");
    assert_eq!(b.check(pc::BATTERY_ALARM_MASK, &[]), Status::READ_ONLY, "no value to write");
    assert_eq!(b.check(pc::BATTERY_ALARM_MASK, &[0x01]), Status::SUCCESS);
}
