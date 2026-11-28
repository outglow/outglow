use crate::*;
use zigbee::stack::ReportDefault;
use zigbee_sensors::temperature::{self as t, HIGHEST, LOWEST, UNKNOWN};

const S16: u8 = 0x29;
const U16: u8 = 0x21;
static DEFAULT: [ReportDefault; 1] = [Temperature::report_default(EP)];

fn set(rig: &mut Rig, centi: Option<i16>) {
    rig.stack.with_app(|app, cx| app.temperature.set(cx, centi));
}

fn values(rig: &Rig) -> Vec<i16> {
    reported(rig, TEMPERATURE).iter().map(|f| {
        assert_eq!(f[..3], [0x00, 0x00, S16]);
        i16::from_le_bytes([f[3], f[4]])
    }).collect()
}

#[test]
fn a_new_reading_is_readable_and_reported_past_the_threshold() {
    let mut rig = bound(&DEFAULT, TEMPERATURE);
    rig.run(11_000);
    set(&mut rig, Some(2_100));
    rig.run(500);
    assert_eq!(values(&rig), [2_100]);
    assert_eq!(read(&mut rig, TEMPERATURE, t::MEASURED_VALUE), 2_100i16.to_le_bytes());
    set(&mut rig, Some(2_119));
    rig.run(11_000);
    assert_eq!(values(&rig), [2_100], "0.19 °C is below the default threshold of 0.20 °C");
    assert_eq!(read(&mut rig, TEMPERATURE, t::MEASURED_VALUE), 2_119i16.to_le_bytes());
    set(&mut rig, Some(2_120));
    rig.run(500);
    assert_eq!(values(&rig), [2_100, 2_120]);
    set(&mut rig, Some(2_200));
    rig.run(5_000);
    assert_eq!(values(&rig), [2_100, 2_120], "not within the minimum interval of 10 s");
    rig.run(6_000);
    assert_eq!(values(&rig), [2_100, 2_120, 2_200]);
}

#[test]
fn below_zero_reads_and_reports_as_a_signed_value() {
    let mut rig = joined(&[]);
    set(&mut rig, Some(-500));
    assert_eq!(read(&mut rig, TEMPERATURE, t::MEASURED_VALUE), [0x0C, 0xFE]);
    for (change, reports) in [(20i16, true), (30, false)] {
        let mut rig = bound(&[], TEMPERATURE);
        configure(&mut rig, TEMPERATURE, t::MEASURED_VALUE, S16, 0, 3600, &change.to_le_bytes());
        set(&mut rig, Some(-10));
        rig.run(500);
        let before = values(&rig);
        assert_eq!(before.last(), Some(&-10));
        set(&mut rig, Some(10));
        rig.run(500);
        let after = values(&rig);
        assert_eq!(after.len() > before.len(), reports, "from -0.10 to +0.10 °C with the threshold {change}");
        assert_eq!(after.last(), Some(if reports { &10 } else { &-10 }));
    }
}

#[test]
fn an_unknown_reading_is_0x8000_and_a_reading_out_of_range_is_clamped() {
    let mut rig = joined(&[]);
    for (reading, held) in [(Some(-4001), -4000), (Some(-4000), -4000), (Some(8500), 8500), (Some(8501), 8500), (None, UNKNOWN), (Some(i16::MIN), -4000), (Some(i16::MAX), 8500)] {
        set(&mut rig, reading);
        assert_eq!(read(&mut rig, TEMPERATURE, t::MEASURED_VALUE), held.to_le_bytes(), "{reading:?}");
        assert_eq!(rig.stack.app().temperature.value(), (held != UNKNOWN).then_some(held));
    }
    assert_eq!(read(&mut rig, TEMPERATURE, t::MIN_MEASURED_VALUE), (-4000i16).to_le_bytes());
    assert_eq!(read(&mut rig, TEMPERATURE, t::MAX_MEASURED_VALUE), 8500i16.to_le_bytes());
    let unbounded = Temperature::new(EP, UNKNOWN, UNKNOWN);
    for (reading, held) in [(None, UNKNOWN), (Some(i16::MIN), LOWEST), (Some(LOWEST - 1), LOWEST), (Some(LOWEST), LOWEST), (Some(HIGHEST), HIGHEST), (Some(0), 0)] {
        assert_eq!(unbounded.held(reading), held, "{reading:?}");
        assert_eq!(unbounded.with_value(reading).value(), (held != UNKNOWN).then_some(held));
    }
    rig.stack.app_mut().temperature = unbounded;
    assert_eq!(read(&mut rig, TEMPERATURE, t::MIN_MEASURED_VALUE), [0x00, 0x80]);
    assert_eq!(read(&mut rig, TEMPERATURE, t::MAX_MEASURED_VALUE), [0x00, 0x80]);
    assert_eq!(read(&mut rig, TEMPERATURE, t::CLUSTER_REVISION), t::REVISION.to_le_bytes());
    assert_eq!(t::REVISION, 3, "ZCL8 4.4.1.1");
}

#[test]
fn a_reading_that_does_not_change_the_value_announces_nothing() {
    let mut rig = bound(&[], TEMPERATURE);
    configure(&mut rig, TEMPERATURE, t::MEASURED_VALUE, S16, 0, 3600, &1i16.to_le_bytes());
    set(&mut rig, Some(1_000));
    rig.run(500);
    set(&mut rig, Some(9_000));
    set(&mut rig, Some(9_100));
    rig.run(500);
    assert_eq!(values(&rig), [1_000, 8_500], "clamped to the maximum once, then no change");
}

#[test]
fn discover_lists_the_declared_attributes_and_each_is_read_only() {
    let mut rig = joined(&[]);
    let without = [(0x0000, S16), (0x0001, S16), (0x0002, S16), (0xFFFD, U16)];
    assert_eq!(discover(&mut rig, TEMPERATURE), without);
    read_only(&mut rig, TEMPERATURE, &without);
    rig.stack.app_mut().temperature = Temperature::new(EP, -4000, 8500).with_tolerance(50);
    assert_eq!(discover(&mut rig, TEMPERATURE), [(0x0000, S16), (0x0001, S16), (0x0002, S16), (0x0003, U16), (0xFFFD, U16)]);
    assert_eq!(read(&mut rig, TEMPERATURE, t::TOLERANCE), 50u16.to_le_bytes());
    read_only(&mut rig, TEMPERATURE, &[(0x0003, U16)]);
    let mut out = zigbee::util::Long::new();
    assert_eq!(Temperature::new(EP, 0, 1).read(t::TOLERANCE, &mut out), zigbee::stack::Status::UNSUPPORTED_ATTRIBUTE);
    assert_eq!(Temperature::new(EP, 0, 1).read(0x0004, &mut out), zigbee::stack::Status::UNSUPPORTED_ATTRIBUTE);
    assert!(out.as_slice().is_empty());
}

#[test]
fn the_default_report_starts_on_the_binding_alone() {
    let d = Temperature::report_default(EP);
    assert_eq!((d.at, d.min_s, d.max_s, d.change), (Temperature::measured_at(EP), 10, 3600, 20));
    default_report_starts_on_the_binding_alone(&DEFAULT, TEMPERATURE, |app, cx, later| app.temperature.set(cx, Some(if later { 1_850 } else { 2_400 })));
}

#[test]
fn the_block_announces_its_measured_value_only() {
    let t = Temperature::new(EP, UNKNOWN, UNKNOWN);
    let at = Temperature::measured_at(EP);
    assert!(t.announces(at));
    assert!(!t.announces(zigbee::stack::Attr { id: t::MIN_MEASURED_VALUE, ..at }) && !t.announces(zigbee::stack::Attr { ep: 2, ..at }));
    assert!(!t.announces(zigbee::stack::Attr { mfr: Some(0x1141), ..at }) && !t.announces(zigbee::stack::Attr { cluster: HUMIDITY, ..at }));
}
