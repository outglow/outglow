use crate::*;
use zigbee::stack::ReportDefault;
use zigbee_sensors::illuminance::{self as il, lux_value, sensor_type, HIGHEST, INVALID, NOT_DEFINED, TOO_LOW};

const U16: u8 = 0x21;
const ENUM8: u8 = 0x30;
static DEFAULT: [ReportDefault; 1] = [Illuminance::report_default(EP)];

fn formula(lux: u32) -> f64 {
    10_000.0 * (lux as f64).log10() + 1.0
}

fn values(rig: &Rig) -> Vec<u16> {
    reported(rig, ILLUMINANCE).iter().map(|f| {
        assert_eq!(f[..3], [0x00, 0x00, U16]);
        u16::from_le_bytes([f[3], f[4]])
    }).collect()
}

#[test]
fn lux_becomes_the_logarithmic_value() {
    assert_eq!([lux_value(1), lux_value(10), lux_value(1000), lux_value(0)], [1, 10_001, 30_001, 0]);
    assert_eq!([lux_value(2), lux_value(100), lux_value(100_000), lux_value(3_576_000)], [3_011, 20_001, 50_001, 65_535 - 1]);
    assert_eq!([lux_value(3_600_000), lux_value(u32::MAX)], [HIGHEST, HIGHEST], "above 3.576 Mlx the highest value");
}

#[test]
fn lux_value_never_falls_and_stays_within_a_percent_of_the_formula() {
    let mut previous = 0;
    let mut lux: u64 = 1;
    let mut checked = 0;
    while lux <= 4_000_000 {
        let v = lux_value(lux as u32);
        assert!(v >= previous, "{lux} lx: {v} after {previous}");
        let want = formula(lux as u32).min(HIGHEST as f64);
        assert!((v as f64 - want).abs() <= want / 100.0, "{lux} lx: {v}, the formula {want}");
        assert!((v as f64 - want).abs() <= 1.0, "{lux} lx: {v}, the formula {want}: within one unit");
        previous = v;
        checked += 1;
        lux += 1 + lux / 997;
    }
    assert!(checked > 5_000);
    let mut seed = 0x1234_5678u32;
    for _ in 0..20_000 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let (a, b) = (seed % 3_600_000 + 1, seed % 3_600_000 + 2);
        assert!(lux_value(a) <= lux_value(b));
        assert!((lux_value(a) as f64 - formula(a).min(HIGHEST as f64)).abs() <= 1.0, "{a} lx");
    }
    for n in 0..32 {
        let (low, high) = ((1u32 << n) - 1, 1u32 << n);
        assert!(lux_value(low) <= lux_value(high), "around 2^{n}");
    }
}

#[test]
fn a_new_reading_is_readable_and_reported_past_the_threshold() {
    let mut rig = bound(&DEFAULT, ILLUMINANCE);
    rig.run(11_000);
    rig.stack.with_app(|app, cx| app.illuminance.set_lux(cx, 100));
    rig.run(500);
    assert_eq!(values(&rig), [20_001]);
    assert_eq!(read(&mut rig, ILLUMINANCE, il::MEASURED_VALUE), 20_001u16.to_le_bytes());
    rig.stack.with_app(|app, cx| app.illuminance.set_lux(cx, 125));
    rig.run(11_000);
    assert_eq!(values(&rig), [20_001], "a quarter more light is less than 1000");
    rig.stack.with_app(|app, cx| app.illuminance.set_lux(cx, 126));
    rig.run(500);
    assert_eq!(values(&rig), [20_001, 21_005]);
}

#[test]
fn too_low_and_invalid_are_kept_and_the_rest_clamped() {
    let b = Illuminance::new(EP, 10_001, 40_001);
    for (reading, held) in [(None, INVALID), (Some(TOO_LOW), TOO_LOW), (Some(1), 10_001), (Some(10_000), 10_001), (Some(10_001), 10_001), (Some(40_001), 40_001), (Some(40_002), 40_001), (Some(0xFFFF), 40_001)] {
        assert_eq!(b.held(reading), held, "{reading:?}");
    }
    let undefined = Illuminance::new(EP, NOT_DEFINED, NOT_DEFINED);
    assert_eq!([undefined.held(Some(1)), undefined.held(Some(0xFFFE)), undefined.held(Some(0xFFFF))], [1, 0xFFFE, 0xFFFE]);
    let mut rig = joined(&[]);
    assert_eq!(read(&mut rig, ILLUMINANCE, il::MEASURED_VALUE), [0x00, 0x00], "the default of MeasuredValue is 0x0000");
    rig.stack.app_mut().illuminance = b;
    for (reading, held) in [(None, INVALID), (Some(5), 10_001), (Some(TOO_LOW), TOO_LOW), (Some(50_000), 40_001)] {
        rig.stack.with_app(|app, cx| app.illuminance.set(cx, reading));
        assert_eq!(read(&mut rig, ILLUMINANCE, il::MEASURED_VALUE), held.to_le_bytes(), "{reading:?}");
        assert_eq!(rig.stack.app().illuminance.value(), held);
    }
    rig.stack.with_app(|app, cx| app.illuminance.set_lux(cx, 0));
    assert_eq!(rig.stack.app().illuminance.value(), TOO_LOW, "0 lx is too low to be measured");
    assert_eq!(read(&mut rig, ILLUMINANCE, il::MIN_MEASURED_VALUE), 10_001u16.to_le_bytes());
    assert_eq!(read(&mut rig, ILLUMINANCE, il::MAX_MEASURED_VALUE), 40_001u16.to_le_bytes());
    rig.stack.app_mut().illuminance = undefined;
    assert_eq!(read(&mut rig, ILLUMINANCE, il::MIN_MEASURED_VALUE), [0xFF, 0xFF]);
    assert_eq!(read(&mut rig, ILLUMINANCE, il::CLUSTER_REVISION), [2, 0], "ZCL8 4.2.1.1");
}

#[test]
fn discover_lists_the_declared_attributes_and_each_is_read_only() {
    let mut rig = joined(&[]);
    let without = [(0x0000, U16), (0x0001, U16), (0x0002, U16), (0xFFFD, U16)];
    assert_eq!(discover(&mut rig, ILLUMINANCE), without);
    read_only(&mut rig, ILLUMINANCE, &without);
    let base = Illuminance::new(EP, 1, 50_001);
    for (b, listed) in [
        (base.with_tolerance(10), vec![(0x0003, U16)]),
        (base.with_sensor_type(sensor_type::CMOS), vec![(0x0004, ENUM8)]),
        (base.with_tolerance(10).with_sensor_type(sensor_type::PHOTODIODE), vec![(0x0003, U16), (0x0004, ENUM8)]),
    ] {
        rig.stack.app_mut().illuminance = b;
        let want = [&without[..3], &listed, &without[3..]].concat();
        assert_eq!(discover(&mut rig, ILLUMINANCE), want);
        read_only(&mut rig, ILLUMINANCE, &listed);
    }
    assert_eq!(read(&mut rig, ILLUMINANCE, il::TOLERANCE), 10u16.to_le_bytes());
    assert_eq!(read(&mut rig, ILLUMINANCE, il::LIGHT_SENSOR_TYPE), [0x00]);
    let mut out = zigbee::util::Long::new();
    assert_eq!(base.read(il::TOLERANCE, &mut out), zigbee::stack::Status::UNSUPPORTED_ATTRIBUTE);
    assert_eq!(base.read(il::LIGHT_SENSOR_TYPE, &mut out), zigbee::stack::Status::UNSUPPORTED_ATTRIBUTE);
    assert!(out.as_slice().is_empty());
    assert_eq!(base.with_sensor_type(sensor_type::UNKNOWN).with_sensor_type(0x40), base.with_sensor_type(0x40));
}

#[test]
fn the_default_report_starts_on_the_binding_alone() {
    let d = Illuminance::report_default(EP);
    assert_eq!((d.at, d.min_s, d.max_s, d.change), (Illuminance::measured_at(EP), 10, 3600, 1000));
    default_report_starts_on_the_binding_alone(&DEFAULT, ILLUMINANCE, |app, cx, later| app.illuminance.set_lux(cx, if later { 300 } else { 30 }));
    let b = Illuminance::new(EP, 1, 2);
    let at = Illuminance::measured_at(EP);
    assert!(b.announces(at) && !b.announces(zigbee::stack::Attr { id: il::MIN_MEASURED_VALUE, ..at }) && !b.announces(zigbee::stack::Attr { ep: 3, ..at }));
}
