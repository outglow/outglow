use super::*;
use crate::sim;
use crate::zb::Tc32Hal;
use zigbee::stack::Stack;

#[test]
fn the_report_is_the_measured_value_from_the_server_with_no_default_response() {
    let s = Sensor { value: -2, ..Sensor::new(0) };
    assert_eq!(s.frame(7), [0x18, 7, 0x0a, 0x00, 0x00, 0x29, 0xfe, 0xff]);
    assert_eq!(Sensor::new(5).frame(1)[6..], 2_100i16.to_le_bytes());
}

#[test]
fn the_next_deadline_is_the_sample_or_the_end_of_its_conversion_and_none_off_a_network() {
    let mut s = Sensor::new(1_000);
    assert_eq!(s.next_deadline(0, false), None);
    assert_eq!(s.next_deadline(0, true), Some(1_000 + SAMPLE_MS));
    s.ready_at = Some(77);
    assert_eq!(s.next_deadline(0, true), Some(77));
}

#[test]
fn a_press_raises_the_value_and_asks_for_a_report_and_nothing_is_sent_off_a_network() {
    let _s = sim::session();
    crate::tests::reset_statics();
    let mut stack = Stack::with(Tc32Hal::new(), NODE, Sensor::new);
    stack.with_app(|app, cx| {
        app.woke(cx, Wake::Timer);
        assert_eq!((app.value, app.report), (FIRST, false));
        app.woke(cx, Wake::Input(1));
        assert_eq!((app.value, app.report), (FIRST + PRESS_STEP, true));
        let at = app.sample_at;
        app.tick(cx, at);
        assert_eq!((app.report, app.ready_at, app.sample_at), (true, None, at), "off a network nothing is sampled or sent");
    });
}

#[test]
fn the_sensor_is_a_sleepy_end_device_on_battery_with_one_reportable_temperature() {
    assert_eq!((NODE.role, NODE.mains_powered, NODE.model), (Role::EndDevice { rx_on_when_idle: false }, false, "outglow-sensor"));
    let s = Sensor::new(0);
    let ep = s.endpoint(0).unwrap();
    assert_eq!((ep.id, ep.profile, ep.device_id, ep.in_clusters), (EP, 0x0104, 0x0302, &[0x0000, TEMPERATURE][..]));
    assert!(s.endpoint(1).is_none());
    let mut seen = vec![];
    s.attributes(EP, TEMPERATURE, None, &mut |id, info| seen.push((id, info.ty, info.reportable, info.writable)));
    s.attributes(EP, TEMPERATURE, Some(0x1141), &mut |id, _| seen.push((id, 0, false, false)));
    s.attributes(2, TEMPERATURE, None, &mut |id, _| seen.push((id, 0, false, false)));
    assert_eq!(seen, [(MEASURED, 0x29, true, false)]);
}
