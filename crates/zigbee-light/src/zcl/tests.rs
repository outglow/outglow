use zigbee::stack::Application;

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
    let identifying = |s: &mut crate::LightStack<zigbee_sim::SimHal>| s.with_cx(|_, cx| cx.identifying(1));
    set_now(&mut s, t + 1_005);
    assert!(!identifying(&mut s), "what Add Group If Identifying asks, after the identify ended, before the timers tick");
    s.with_cx(|_, cx| cx.identify(1, 1));
    assert!(identifying(&mut s), "and while it runs");
}

#[test]
fn settling_the_counts_between_tenths_keeps_the_time_of_the_timed_off() {
    let mut s = stack_at(1_000, IDENTITY);
    let app = s.app_mut();
    (app.light.on, app.on_time, app.off_wait, app.tenths_since) = (true, 30, 50, 1_000);
    assert_eq!(app.next_deadline(1_000, true), Some(4_000));
    for (now, left) in [(1_150, 29), (1_290, 28), (1_420, 26), (3_999, 1)] {
        app.settle_counts(now);
        assert_eq!((app.on_time, app.off_wait), (left, 50), "at {now}: OnTime counts whole tenths since the On With Timed Off (ZCL8 3.8.2.2.2)");
        assert_eq!(app.next_deadline(now, true), Some(4_000), "at {now}: a settle between two tenths keeps their phase, the off stays three seconds after the command");
    }
}

#[test]
fn the_served_list_keeps_the_order_and_drops_only_what_the_stack_does_not_serve() {
    use super::{served, DIAGNOSTICS, GROUPS_CLUSTER, ON_OFF, TOUCHLINK};
    use zigbee::stack::{limits::GROUP_TABLE, DIAGNOSTICS_SERVED, TOUCHLINK_SERVED};
    assert_eq!(served([ON_OFF, 0x0000]), ([ON_OFF, 0x0000], 2));
    let (list, n) = served([DIAGNOSTICS, ON_OFF, TOUCHLINK, GROUPS_CLUSTER]);
    let want: std::vec::Vec<u16> = [(DIAGNOSTICS, DIAGNOSTICS_SERVED), (ON_OFF, true), (TOUCHLINK, TOUCHLINK_SERVED), (GROUPS_CLUSTER, GROUP_TABLE != 0)].iter().filter(|c| c.1).map(|c| c.0).collect();
    assert_eq!(list[..n], want[..]);
    assert!(list[n..].iter().all(|c| *c == 0));
}

#[test]
fn a_report_of_the_light_is_of_endpoint_1_and_at_least_hourly() {
    use super::{light_report, LEVEL};
    use zigbee::stack::Attr;
    let r = light_report(LEVEL, 0x0000, 1, 2);
    assert_eq!((r.at, r.min_s, r.max_s, r.change), (Attr { ep: 1, cluster: LEVEL, id: 0x0000, mfr: None }, 1, 3600, 2));
}

#[test]
fn the_lamp_of_a_bare_light_is_itself_and_its_other_endpoints_take_no_command() {
    use crate::Light;
    let s = stack_at(1_000, COLOUR);
    assert!(core::ptr::eq(s.app().lamp(), s.app()));
    assert!(!s.app().commands(1, 0x0006, false).is_empty());
    assert!(s.app().commands(2, 0x0006, false).is_empty(), "the product's objects on endpoints 2 to 10 are not the lamp's");
}

#[test]
fn an_on_time_of_ffff_does_not_count_down() {
    let mut s = stack_at(1_000, IDENTITY);
    let app = s.app_mut();
    (app.light.on, app.on_time, app.off_wait, app.tenths_since) = (true, 0xFFFF, 30, 1_000);
    assert_eq!(app.counts_at(6_000), (0xFFFF, 30), "OnTime 0xFFFF stays (ZCL8 3.8.2.3.6.1), OffWaitTime counts only while off");
    app.on_time = 80;
    assert_eq!(app.counts_at(6_000), (30, 30), "5 s of 8 s gone");
}

#[test]
fn the_lamp_wants_a_poll_while_a_command_waits_and_while_joined_scenes_wait_to_be_stored() {
    let mut s = stack_at(1_000, IDENTITY);
    assert!(!s.app().wants_poll(true));
    s.with_app(|app, cx| app.push_command(cx, bulb_core::command::Command::On));
    assert!(s.app().wants_poll(false), "a command for the light, not yet taken");
    assert_eq!(s.poll(), Some(bulb_core::command::Command::On));
    assert!(!s.app().wants_poll(true));
    s.app_mut().scenes_dirty = true;
    assert!(s.app().wants_poll(true), "the scenes to store at the next tick");
    assert!(!s.app().wants_poll(false), "not before the node is on its network");
}

#[test]
fn a_factory_reset_forgets_the_scenes() {
    let mut s = stack_at(1_000, IDENTITY);
    let app = s.app_mut();
    app.scenes[0] = crate::Scene { used: true, group: 0x1234, id: 3, ..crate::Scene::EMPTY };
    app.scene_valid = true;
    s.with_app(|app, cx| app.factory_reset(cx));
    assert!(s.app().scenes.iter().all(|scene| !scene.used));
    assert!(!s.app().scene_valid);
}
