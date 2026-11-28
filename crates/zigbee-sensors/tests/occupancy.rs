use crate::*;
use zigbee::stack::{Attr, ReportDefault, Status};
use zigbee_sensors::occupancy::{self as o, Kind};

const MAP8: u8 = 0x18;
const ENUM8: u8 = 0x30;
const U16: u8 = 0x21;
static DEFAULT: [ReportDefault; 1] = [Occupancy::report_default(EP)];

fn set(rig: &mut Rig, occupied: bool) {
    rig.stack.with_app(|app, cx| app.occupancy.set(cx, occupied));
}

fn values(rig: &Rig) -> Vec<u8> {
    reported(rig, OCCUPANCY).iter().map(|f| {
        assert_eq!(f[..3], [0x00, 0x00, MAP8]);
        f[3]
    }).collect()
}

fn with_delay(seconds: u16) -> Rig {
    let mut rig = bound(&DEFAULT, OCCUPANCY);
    rig.stack.app_mut().occupancy = Occupancy::new(EP, Kind::Pir).with_delay(seconds);
    rig.run(1_000);
    rig
}

#[test]
fn type_and_bitmap_always_agree() {
    let mut bitmaps = vec![];
    for kind in Kind::ALL {
        let bitmap = kind.bitmap();
        let want = match bitmap & 0b011 {
            0b001 => 0x00,
            0b010 => 0x01,
            0b011 => 0x02,
            _ => panic!("{kind:?}: a kind without PIR or ultrasonic"),
        };
        assert_eq!(kind.sensor_type(), want, "{kind:?}: Table 4-24");
        assert_eq!(bitmap & !0b111, 0, "{kind:?}: the bits of Table 4-23");
        let delay = if bitmap & o::PIR != 0 { o::PIR_OCCUPIED_TO_UNOCCUPIED_DELAY } else { o::ULTRASONIC_OCCUPIED_TO_UNOCCUPIED_DELAY };
        assert_eq!(kind.delay_attribute(), delay, "{kind:?}");
        bitmaps.push(bitmap);
    }
    bitmaps.sort();
    assert_eq!(bitmaps, [0b001, 0b010, 0b011, 0b101, 0b110, 0b111], "every row of Table 4-24 once");
    let mut rig = joined(&[]);
    for kind in Kind::ALL {
        rig.stack.app_mut().occupancy = Occupancy::new(EP, kind);
        assert_eq!(read(&mut rig, OCCUPANCY, o::OCCUPANCY_SENSOR_TYPE), [kind.sensor_type()]);
        assert_eq!(read(&mut rig, OCCUPANCY, o::OCCUPANCY_SENSOR_TYPE_BITMAP), [kind.bitmap()]);
        assert_eq!(rig.stack.app().occupancy.kind(), kind);
    }
    assert_eq!(read(&mut rig, OCCUPANCY, o::CLUSTER_REVISION), [2, 0], "ZCL8 4.8.1.1");
}

#[test]
fn occupied_is_reported_at_once_and_unoccupied_after_the_delay() {
    let mut rig = with_delay(30);
    set(&mut rig, true);
    rig.run(300);
    assert_eq!(values(&rig), [1], "occupied at once");
    assert_eq!(read(&mut rig, OCCUPANCY, o::OCCUPANCY), [o::OCCUPIED]);
    let at = rig.net.now();
    set(&mut rig, false);
    rig.run(10_000);
    set(&mut rig, false);
    rig.run(19_000);
    assert_eq!(values(&rig), [1], "still occupied within the delay, which a second unoccupied reading does not restart");
    assert!(rig.stack.app().occupancy.occupied());
    rig.run(1_500);
    assert_eq!(values(&rig), [1, 0], "unoccupied 30 s after the reading");
    let last = rig.net.coord.zcl_rx.len();
    assert!(rig.net.now() - at >= 30_000);
    assert_eq!(read(&mut rig, OCCUPANCY, o::OCCUPANCY), [0]);
    assert!(rig.net.coord.zcl_rx.len() > last);
    set(&mut rig, true);
    rig.run(300);
    set(&mut rig, false);
    rig.run(10_000);
    set(&mut rig, true);
    rig.run(25_000);
    assert_eq!(values(&rig), [1, 0, 1], "a movement within the delay keeps it occupied");
    let mut rig = with_delay(0);
    set(&mut rig, true);
    rig.run(300);
    set(&mut rig, false);
    rig.run(300);
    assert_eq!(values(&rig), [1, 0], "no delay: unoccupied at once");
}

#[test]
fn the_delay_is_the_only_wakeup_the_sensor_asks_for() {
    let mut rig = with_delay(30);
    let asks = |rig: &Rig| rig.stack.app().next_deadline(rig.net.now(), true);
    assert_eq!(asks(&rig), None);
    set(&mut rig, true);
    assert_eq!(asks(&rig), None, "occupied, nothing to time");
    rig.run(300);
    let at = rig.net.now();
    set(&mut rig, false);
    assert_eq!(asks(&rig), Some(at + 30_000));
    rig.run(10_000);
    assert_eq!(asks(&rig), Some(at + 30_000));
    rig.run(20_100);
    assert_eq!(asks(&rig), None, "after the delay");
    assert!(!rig.stack.app().occupancy.occupied());
    set(&mut rig, false);
    assert_eq!(asks(&rig), None, "unoccupied again, nothing to time");
    set(&mut rig, true);
    set(&mut rig, false);
    set(&mut rig, true);
    assert_eq!(asks(&rig), None, "a movement ends the delay");
    let mut rig = joined(&[]);
    set(&mut rig, true);
    set(&mut rig, false);
    assert_eq!(asks(&rig), None, "without the delay attribute");
    assert!(!rig.stack.app().occupancy.occupied());
}

#[test]
fn the_delay_is_written_within_its_range() {
    let mut rig = with_delay(30);
    let id = o::PIR_OCCUPIED_TO_UNOCCUPIED_DELAY;
    assert_eq!(read(&mut rig, OCCUPANCY, id), 30u16.to_le_bytes());
    assert_eq!(write(&mut rig, OCCUPANCY, id, U16, &5u16.to_le_bytes()), [0x00]);
    assert_eq!(rig.stack.app().occupancy.delay(), Some(5));
    assert_eq!(write(&mut rig, OCCUPANCY, id, U16, &0xFFFEu16.to_le_bytes()), [0x00]);
    assert_eq!(write(&mut rig, OCCUPANCY, id, U16, &0xFFFFu16.to_le_bytes()), [0x87, id as u8, 0x00], "0xFFFF is out of range");
    assert_eq!(rig.stack.app().occupancy.delay(), Some(0xFFFE));
    assert_eq!(write(&mut rig, OCCUPANCY, id, U16, &5u16.to_le_bytes()), [0x00]);
    set(&mut rig, true);
    rig.run(300);
    set(&mut rig, false);
    rig.run(4_800);
    assert_eq!(values(&rig), [1]);
    rig.run(500);
    assert_eq!(values(&rig), [1, 0], "the written delay holds");
    let b = Occupancy::new(EP, Kind::Ultrasonic).with_delay(7);
    assert_eq!([b.check(id, &[1, 0]), b.check(o::ULTRASONIC_OCCUPIED_TO_UNOCCUPIED_DELAY, &[1, 0]), b.check(o::ULTRASONIC_OCCUPIED_TO_UNOCCUPIED_DELAY, &[1])], [Status::READ_ONLY, Status::SUCCESS, Status::INVALID_VALUE]);
    assert_eq!(Occupancy::new(EP, Kind::Pir).check(id, &[1, 0]), Status::READ_ONLY, "no delay attribute");
}

#[test]
fn discover_lists_the_declared_attributes_and_each_other_is_read_only() {
    let mut rig = joined(&[]);
    let info = [(0x0000, MAP8), (0x0001, ENUM8), (0x0002, MAP8)];
    let revision = [(0xFFFD, U16)];
    assert_eq!(discover(&mut rig, OCCUPANCY), [&info[..], &revision].concat());
    read_only(&mut rig, OCCUPANCY, &[&info[..], &revision].concat());
    for (kind, delay) in [(Kind::Pir, 0x0010), (Kind::PhysicalContactAndPirAndUltrasonic, 0x0010), (Kind::Ultrasonic, 0x0020), (Kind::PhysicalContactAndUltrasonic, 0x0020)] {
        rig.stack.app_mut().occupancy = Occupancy::new(EP, kind).with_delay(9);
        assert_eq!(discover(&mut rig, OCCUPANCY), [&info[..], &[(delay, U16)], &revision].concat(), "{kind:?}");
        assert_eq!(read(&mut rig, OCCUPANCY, delay), [9, 0]);
    }
    let mut out = zigbee::util::Long::new();
    let b = Occupancy::new(EP, Kind::Ultrasonic).with_delay(9);
    assert_eq!([b.read(0x0010, &mut out), b.read(0x0003, &mut out)], [Status::UNSUPPORTED_ATTRIBUTE; 2]);
    assert!(out.as_slice().is_empty());
}

#[test]
fn the_default_report_starts_on_the_binding_alone() {
    let d = Occupancy::report_default(EP);
    assert_eq!((d.at, d.min_s, d.max_s, d.change), (Occupancy::occupancy_at(EP), 0, 3600, 0));
    default_report_starts_on_the_binding_alone(&DEFAULT, OCCUPANCY, |app, cx, later| app.occupancy.set(cx, later));
    let b = Occupancy::new(EP, Kind::Pir);
    let at = Occupancy::occupancy_at(EP);
    assert!(b.announces(at) && !b.announces(Attr { id: o::OCCUPANCY_SENSOR_TYPE, ..at }) && !b.announces(Attr { ep: 2, ..at }));
    assert_eq!((b.delay(), b.occupied()), (None, false));
}
