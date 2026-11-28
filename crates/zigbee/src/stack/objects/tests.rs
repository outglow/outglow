use super::super::address_tests::{Scripted, IDENTITY};
use super::super::reporting::DEFAULT_REPORTS;
use super::super::identify::Identifying;
use super::super::Report;
use crate::stack::{Application, Identity, Stack};
extern crate std;
use std::vec::Vec;

const COLOUR: Identity = Identity { color: true, color_temperature: true, ..IDENTITY };

fn stack() -> Stack<Scripted> {
    stack_as(COLOUR)
}

fn stack_as(identity: Identity) -> Stack<Scripted> {
    Stack::new(Scripted { random: Vec::new(), now: 100_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, identity)
}

#[test]
fn a_default_report_of_a_cluster_its_endpoint_does_not_have_is_never_made() {
    for (identity, made) in [(IDENTITY, false), (Identity { color_temperature: true, ..IDENTITY }, true)] {
        let mut s = stack_as(identity);
        assert_eq!((s.reports[2].cluster, s.reports[2].attr), (0x0300, 0x0007), "the colour temperature is a default report of every bulb");
        s.app.light.color_temp = 300;
        let seq = s.zcl_seq;
        s.core.report_one(&mut s.app, 2, 100_000 + 3_600_000);
        assert_eq!(s.zcl_seq != seq, made, "{}", identity.color_temperature);
    }
}

fn reported(s: &mut Stack<Scripted>, r: Report) -> bool {
    s.reports[DEFAULT_REPORTS] = r;
    let seq = s.zcl_seq;
    s.core.report_one(&mut s.app, DEFAULT_REPORTS, 100_000);
    s.zcl_seq != seq
}

#[test]
fn a_number_is_reported_from_the_minimum_interval_on_for_a_change_of_at_least_the_reportable_change() {
    let x = Report { ep: 1, cluster: 0x0300, attr: 0x0003, mfr: false, min_s: 5, max_s: 0, change: 0x0100, last: 0x1000, last_sent: 95_000, ..Report::EMPTY };
    for (now_x, since, want) in [(0x1200u16, 5_000u32, true), (0x1200, 4_999, false), (0x1010, 5_000, false), (0x0F00, 5_000, true), (0x1000, 5_000, false)] {
        let mut s = stack();
        s.app.light.x = now_x;
        assert_eq!(reported(&mut s, Report { last_sent: 100_000 - since, ..x }), want, "{now_x:04X} {since}");
    }
}

#[test]
fn a_configuration_kept_for_an_attribute_that_is_not_reportable_sends_nothing() {
    let on_level = Report { ep: 1, cluster: 0x0008, attr: 0x0011, mfr: false, min_s: 0, max_s: 1, change: 0, last: 0, last_sent: 0, ..Report::EMPTY };
    assert!(!reported(&mut stack(), on_level));
    assert!(reported(&mut stack(), Report { cluster: 0x0300, attr: 0x0003, ..on_level }), "one that is reportable is sent when its time is up");
}

#[cfg(all(feature = "parent", feature = "diagnostics"))]
#[test]
fn the_objects_show_the_frames_lost_the_retries_and_whether_end_devices_may_join() {
    use crate::stack::diag::k;
    let mut s = stack();
    let present = |s: &mut Stack<Scripted>, ep: u8| {
        let o = super::object(ep).unwrap();
        s.app.object_present(&mut crate::stack::Cx::new(&mut s.core), o)
    };
    assert_eq!([2, 3].map(|ep| f32::from_bits(present(&mut s, ep))), [0.0, 0.0]);
    (s.diag.n[k::RELAY_DROP_NO_ROUTE], s.diag.n[k::APS_SENT], s.diag.n[k::APS_MAC_RETRIES]) = (3, 4, 9);
    assert_eq!([2, 3].map(|ep| f32::from_bits(present(&mut s, ep))), [3.0, 2.25]);
    assert_eq!(present(&mut s, 7), 1, "end devices may join");
    s.parent.allow_children = false;
    assert_eq!(present(&mut s, 7), 0);
}

#[cfg(feature = "parent")]
#[test]
fn a_single_value_is_reported_for_a_change_either_way_of_at_least_the_reportable_change() {
    let r = Report { ep: 6, cluster: super::ANALOG_INPUT, attr: 0x0055, mfr: false, min_s: 0, max_s: 0, change: 0, last: 0, last_sent: 0, ..Report::EMPTY };
    for (children, last, step, want) in [(4usize, 5.0f32, 1.2f32, false), (4, 5.0, 1.0, true), (6, 5.0, 1.0, true), (4, 5.0, 3.0, false)] {
        let mut s = stack();
        for c in s.parent.children[..children].iter_mut() {
            c.used = true;
            c.joined = true;
        }
        assert_eq!(reported(&mut s, Report { last: last.to_bits(), change: step.to_bits(), ..r }), want, "{children} {last} {step}");
    }
}

#[test]
fn a_binding_whose_address_is_unknown_is_asked_for_again_however_long_after_the_last_question() {
    let mut s = stack();
    s.state = crate::stack::State::Up;
    s.nib.short = 0x0042;
    s.bindings[0] = crate::stack::Binding { used: true, src_ep: 1, cluster: 0x0006, group: false, dst: 0x00124B00_0000_7777, dst_ep: 1 };
    let t = s.hal.now;
    let sent = s.hal.sent.len();
    s.send_to_bindings(1, 0x0104, 0x0006, &[0x18, 1, 0x0A, 0, 0, 0x10, 1]);
    assert!(s.hal.sent.len() > sent, "the first NWK_addr_req");
    s.hal.now = t + 9_999;
    let sent = s.hal.sent.len();
    s.send_to_bindings(1, 0x0104, 0x0006, &[0x18, 1, 0x0A, 0, 0, 0x10, 1]);
    assert_eq!(s.hal.sent.len(), sent, "not again within ten seconds");
    s.hal.now = t + 10_000;
    s.send_to_bindings(1, 0x0104, 0x0006, &[0x18, 1, 0x0A, 0, 0, 0x10, 1]);
    assert!(s.hal.sent.len() > sent, "again after ten seconds");
    let t = t + 10_000;
    s.hal.now = t + 10_000 + 0x8000_0000;
    let sent = s.hal.sent.len();
    s.send_to_bindings(1, 0x0104, 0x0006, &[0x18, 1, 0x0A, 0, 0, 0x10, 1]);
    assert!(s.hal.sent.len() > sent, "24.9 days later the address is asked for again");
}

#[test]
fn the_remaining_time_of_a_transition_long_over_stays_zero_when_the_clock_wraps() {
    let mut s = stack();
    let t = s.hal.now;
    s.app.level_until = Some(t + 1_000);
    s.app.color_until = Some(t + 2_000);
    s.core.timers(&mut s.app, t + 999);
    assert_eq!(s.app.level_until, Some(t + 1_000), "the transition is still running");
    s.hal.now = t;
    assert_eq!(s.light_settings().remaining_tenths, 10, "a second to go");
    s.hal.now = t + 999;
    assert_eq!(s.light_settings().remaining_tenths, 0);
    s.hal.now = t + 1_001;
    assert_eq!(s.light_settings().remaining_tenths, 0, "over before the timers tick");
    s.core.timers(&mut s.app, t + 1_000);
    assert_eq!((s.app.level_until, s.app.color_until), (None, Some(t + 2_000)), "the timers end the transition that is over");
    s.core.timers(&mut s.app, t + 2_000);
    assert_eq!(s.app.color_until, None);
    s.hal.now = t + 1_000 + 0x8000_0000 + 5_000;
    assert_eq!(s.light_settings().remaining_tenths, 0, "24.9 days after the transition ended");
}

#[test]
fn an_identify_over_before_the_timers_tick_is_no_longer_identifying() {
    let mut s = stack();
    let t = s.hal.now;
    s.identify = [Identifying { ep: 1, until: t - 5 }];
    let ep = s.app.endpoint(0).unwrap();
    s.core.on_zcl(&mut s.app, 0x0000, 1, ep, 0x0004, &[0x01, 7, 0x05, 0x34, 0x12], true);
    assert!(!s.groups.contains(&0x1234), "Add Group If Identifying after the identify ended");
}
