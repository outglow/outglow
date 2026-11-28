use crate::*;
use zigbee::stack::ReportDefault;
use zigbee_sensors::humidity::{self as h, HIGHEST, LOWEST, UNKNOWN};

const U16: u8 = 0x21;
static DEFAULT: [ReportDefault; 1] = [Humidity::report_default(EP)];

fn set(rig: &mut Rig, centi: Option<u16>) {
    rig.stack.with_app(|app, cx| app.humidity.set(cx, centi));
}

fn values(rig: &Rig) -> Vec<u16> {
    reported(rig, HUMIDITY).iter().map(|f| {
        assert_eq!(f[..3], [0x00, 0x00, U16]);
        u16::from_le_bytes([f[3], f[4]])
    }).collect()
}

#[test]
fn a_new_reading_is_readable_and_reported_past_the_threshold() {
    let mut rig = bound(&DEFAULT, HUMIDITY);
    rig.run(11_000);
    set(&mut rig, Some(4_500));
    rig.run(500);
    assert_eq!(values(&rig), [4_500]);
    assert_eq!(read(&mut rig, HUMIDITY, h::MEASURED_VALUE), 4_500u16.to_le_bytes());
    set(&mut rig, Some(4_401));
    rig.run(11_000);
    assert_eq!(values(&rig), [4_500], "0.99 % is below the default threshold of 1 %");
    set(&mut rig, Some(4_400));
    rig.run(500);
    assert_eq!(values(&rig), [4_500, 4_400]);
}

#[test]
fn an_unknown_reading_is_0xffff_and_a_reading_out_of_range_is_clamped() {
    let mut rig = joined(&[]);
    rig.stack.app_mut().humidity = Humidity::new(EP, 1_000, 9_000);
    for (reading, held) in [(Some(999), 1_000), (Some(1_000), 1_000), (Some(9_000), 9_000), (Some(9_001), 9_000), (None, UNKNOWN), (Some(0), 1_000), (Some(0xFFFE), 9_000)] {
        set(&mut rig, reading);
        assert_eq!(read(&mut rig, HUMIDITY, h::MEASURED_VALUE), held.to_le_bytes(), "{reading:?}");
        assert_eq!(rig.stack.app().humidity.value(), (held != UNKNOWN).then_some(held));
    }
    let full = Humidity::new(EP, LOWEST, HIGHEST);
    for (reading, held) in [(Some(0), 0), (Some(10_000), 10_000), (Some(10_001), 10_000), (Some(0xFFFF), 10_000), (None, UNKNOWN)] {
        assert_eq!(full.held(reading), held, "{reading:?}");
    }
    let undefined = Humidity::new(EP, UNKNOWN, UNKNOWN);
    assert_eq!([undefined.held(Some(10_001)), undefined.held(Some(0)), undefined.with_value(Some(20_000)).value().unwrap()], [10_000, 0, 10_000]);
    rig.stack.app_mut().humidity = undefined;
    assert_eq!(read(&mut rig, HUMIDITY, h::MIN_MEASURED_VALUE), [0xFF, 0xFF]);
    assert_eq!(read(&mut rig, HUMIDITY, h::MAX_MEASURED_VALUE), [0xFF, 0xFF]);
    rig.stack.app_mut().humidity = Humidity::new(EP, 0, 10_000);
    assert_eq!(read(&mut rig, HUMIDITY, h::MIN_MEASURED_VALUE), [0x00, 0x00]);
    assert_eq!(read(&mut rig, HUMIDITY, h::MAX_MEASURED_VALUE), 10_000u16.to_le_bytes());
    assert_eq!(read(&mut rig, HUMIDITY, h::MEASURED_VALUE), [0xFF, 0xFF], "unknown until the first reading");
    assert_eq!(read(&mut rig, HUMIDITY, h::CLUSTER_REVISION), [2, 0], "ZCL8 4.7.1.1");
}

#[test]
fn discover_lists_the_declared_attributes_and_each_is_read_only() {
    let mut rig = joined(&[]);
    let without = [(0x0000, U16), (0x0001, U16), (0x0002, U16), (0xFFFD, U16)];
    assert_eq!(discover(&mut rig, HUMIDITY), without);
    read_only(&mut rig, HUMIDITY, &without);
    rig.stack.app_mut().humidity = Humidity::new(EP, 0, 10_000).with_tolerance(300);
    assert_eq!(discover(&mut rig, HUMIDITY), [(0x0000, U16), (0x0001, U16), (0x0002, U16), (0x0003, U16), (0xFFFD, U16)]);
    assert_eq!(read(&mut rig, HUMIDITY, h::TOLERANCE), 300u16.to_le_bytes());
    let mut out = zigbee::util::Long::new();
    assert_eq!(Humidity::new(EP, 0, 1).read(h::TOLERANCE, &mut out), zigbee::stack::Status::UNSUPPORTED_ATTRIBUTE);
    assert!(out.as_slice().is_empty());
}

#[test]
fn the_default_report_starts_on_the_binding_alone() {
    let d = Humidity::report_default(EP);
    assert_eq!((d.at, d.min_s, d.max_s, d.change), (Humidity::new(EP, 0, 1).measured_at(), 10, 3600, 100));
    default_report_starts_on_the_binding_alone(&DEFAULT, HUMIDITY, |app, cx, later| app.humidity.set(cx, Some(if later { 5_000 } else { 6_000 })));
}

#[test]
fn the_other_water_content_clusters_share_the_attributes() {
    for cluster in [h::LEAF_WETNESS, h::SOIL_MOISTURE, h::CLUSTER] {
        let mut b = Humidity::new(EP, 0, 10_000).of_cluster(cluster);
        assert_eq!(b.cluster(), cluster);
        let at = b.measured_at();
        assert_eq!((at.ep, at.cluster, at.id, at.mfr), (EP, cluster, h::MEASURED_VALUE, None));
        assert!(b.announces(at) && !b.announces(zigbee::stack::Attr { cluster: cluster ^ 0x0001, ..at }));
        b = b.with_value(Some(42));
        assert_eq!(b.value(), Some(42));
    }
    assert_eq!(Humidity::new(EP, 0, 1).cluster(), 0x0405);
}
