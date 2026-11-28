use zigbee::stack::Application;
use zigbee::util::{Long, Reader};

use super::GROUPS_CLUSTER;
use crate::tests::{set_now, stack_at, COLOUR, IDENTITY};
use crate::LightStackExt;

#[test]
fn the_application_tells_its_transitions_always_and_its_ticks_only_while_joined() {
    let mut s = stack_at(1_000, IDENTITY);
    let app = s.app_mut();
    (app.light.on, app.on_time, app.tenths_since) = (true, 3, 1_000);
    app.level_until = Some(1_700);
    assert_eq!(app.next_deadline(1_000, true), Some(1_300));
    assert_eq!(app.next_deadline(1_000, false), Some(1_700));
    app.level_until = None;
    assert_eq!(app.next_deadline(1_000, false), None);
    assert_eq!(app.next_deadline(1_000, true), Some(1_300));
    assert_eq!((app.transition_deadline(1_000), app.light_deadline(1_000)), (None, Some(1_300)));
}

#[test]
fn the_light_announces_the_values_it_reports_and_no_other() {
    use zigbee::stack::Attr;
    let mut s = stack_at(1_000, IDENTITY);
    let at = |ep: u8, cluster: u16, id: u16| Attr { ep, cluster, id, mfr: None };
    let app = s.app_mut();
    assert!(app.announces(at(1, 0x0006, 0x0000)) && app.announces(at(1, 0x0008, 0x0000)) && app.announces(at(1, 0x0300, 0x0007)));
    assert!(!app.announces(at(2, 0x0006, 0x0000)) && !app.announces(at(1, 0x0008, 0x0011)) && !app.announces(at(1, 0x0300, 0x0003)));
    assert!(!app.announces(Attr { mfr: Some(0x1141), ..at(1, 0x0006, 0x0000) }));
    assert!(!app.spreads_reports(), "the lamp keeps its reports a whole interval after its start");
    for change in 0..3usize {
        let before = app.reported();
        match change {
            0 => app.light.on = !app.light.on,
            1 => app.light.level -= 1,
            _ => app.light.color_temp += 1,
        }
        app.light.hue = app.light.hue.wrapping_add(1);
        let after = app.reported();
        assert_eq!((0..3).map(|i| before[i] != after[i]).collect::<std::vec::Vec<_>>(), (0..3).map(|i| i == change).collect::<std::vec::Vec<_>>(), "only the value changed, never the hue it does not report");
    }
}

#[test]
fn the_remaining_time_of_a_transition_long_over_stays_zero_when_the_clock_wraps() {
    let t = 100_000;
    let mut s = stack_at(t, COLOUR);
    s.app_mut().level_until = Some(t + 1_000);
    s.app_mut().color_until = Some(t + 2_000);
    s.with_cx(|app, cx| app.tick(cx, t + 999));
    assert_eq!(s.app().level_until, Some(t + 1_000), "the transition is still running");
    assert_eq!(s.light_settings().remaining_tenths, 10, "a second to go");
    set_now(&mut s, t + 999);
    assert_eq!(s.light_settings().remaining_tenths, 0);
    set_now(&mut s, t + 1_001);
    assert_eq!(s.light_settings().remaining_tenths, 0, "over before the timers tick");
    s.with_cx(|app, cx| app.tick(cx, t + 1_000));
    assert_eq!((s.app().level_until, s.app().color_until), (None, Some(t + 2_000)), "the timers end the transition that is over");
    s.with_cx(|app, cx| app.tick(cx, t + 2_000));
    assert_eq!(s.app().color_until, None);
    set_now(&mut s, t + 1_000 + 0x8000_0000 + 5_000);
    assert_eq!(s.light_settings().remaining_tenths, 0, "24.9 days after the transition ended");
}

#[test]
fn an_identify_over_before_the_timers_tick_is_no_longer_identifying() {
    let t = 100_000;
    let mut s = stack_at(t, COLOUR);
    s.with_cx(|_, cx| cx.identify(1, 1));
    let added = |s: &mut crate::LightStack<zigbee_sim::SimHal>| {
        let mut rsp = Long::new();
        s.with_cx(|app, cx| app.zcl_cluster(cx, GROUPS_CLUSTER, 0x05, Reader::new(&[0x34, 0x12]), 7, true, &mut rsp));
        s.with_cx(|_, cx| cx.in_group(0x1234))
    };
    set_now(&mut s, t + 1_005);
    assert!(!added(&mut s), "Add Group If Identifying after the identify ended, before the timers tick");
    s.with_cx(|_, cx| cx.identify(1, 1));
    assert!(added(&mut s) || zigbee::stack::limits::GROUP_TABLE == 0, "and while it runs");
}
