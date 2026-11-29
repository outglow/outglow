use super::super::address_tests::{Scripted, IDENTITY};
use super::super::reporting::DEFAULT_REPORTS;
use super::super::Report;
use crate::stack::{Stack, TestApp};
extern crate std;
use std::vec::Vec;

type Node = Stack<Scripted, TestApp>;

fn stack() -> Node {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 100_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    s.app.colour = true;
    s
}

#[test]
fn a_default_report_of_a_cluster_its_endpoint_does_not_have_is_never_made() {
    for made in [false, true] {
        let mut s = stack();
        s.app.colour = made;
        assert_eq!((s.reports[2].cluster, s.reports[2].attr), (0x0300, 0x0007), "the colour temperature is a default report of the application");
        s.app.mireds = 300;
        let seq = s.zcl_seq;
        s.core.report_one(&mut s.app, 2, 100_000 + 3_600_000);
        assert_eq!(s.zcl_seq != seq, made, "{made}");
    }
}

fn reported(s: &mut Node, r: Report) -> bool {
    s.reports[DEFAULT_REPORTS] = r;
    let seq = s.zcl_seq;
    s.core.report_one(&mut s.app, DEFAULT_REPORTS, 100_000);
    s.zcl_seq != seq
}

#[test]
fn a_number_is_reported_from_the_minimum_interval_on_for_a_change_of_at_least_the_reportable_change() {
    let ct = Report { ep: 1, cluster: 0x0300, attr: 0x0007, mfr: false, min_s: 5, max_s: 0, change: 0x0100, last: 0x1000, last_sent: 95_000, ..Report::EMPTY };
    for (now_ct, since, want) in [(0x1200u16, 5_000u32, true), (0x1200, 4_999, false), (0x1010, 5_000, false), (0x0F00, 5_000, true), (0x1000, 5_000, false)] {
        let mut s = stack();
        s.app.mireds = now_ct;
        assert_eq!(reported(&mut s, Report { last_sent: 100_000 - since, ..ct }), want, "{now_ct:04X} {since}");
    }
}

#[test]
fn a_configuration_kept_for_an_attribute_that_is_not_reportable_sends_nothing() {
    let on_level = Report { ep: 1, cluster: 0x0008, attr: 0x0011, mfr: false, min_s: 0, max_s: 1, change: 0, last: 0, last_sent: 0, ..Report::EMPTY };
    assert!(!reported(&mut stack(), on_level));
    assert!(reported(&mut stack(), Report { cluster: 0x0300, attr: 0x0007, ..on_level }), "one that is reportable is sent when its time is up");
}

#[test]
fn a_single_value_is_reported_for_a_change_either_way_of_at_least_the_reportable_change() {
    let r = Report { ep: 1, cluster: 0x000C, attr: 0x0055, mfr: false, min_s: 0, max_s: 0, change: 0, last: 0, last_sent: 0, ..Report::EMPTY };
    for (now, last, step, want) in [(4.0f32, 5.0f32, 1.2f32, false), (4.0, 5.0, 1.0, true), (6.0, 5.0, 1.0, true), (4.0, 5.0, 3.0, false)] {
        let mut s = stack();
        s.app.analog = now;
        assert_eq!(reported(&mut s, Report { last: last.to_bits(), change: step.to_bits(), ..r }), want, "{now} {last} {step}");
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
fn a_half_precision_float_reads_as_ieee_754_binary16() {
    use super::half;
    assert_eq!((half(0x3C00), half(0xC000), half(0x0001)), (1.0, -2.0, 2f32.powi(-24)), "a normal, a negative and the smallest subnormal");
    assert_eq!((half(0x7C00), half(0xFC00)), (f32::INFINITY, f32::NEG_INFINITY));
    assert!(half(0x7E00).is_nan(), "exponent 31 with a mantissa: not a number");
}

#[test]
fn a_diagnostics_attribute_the_stack_does_not_count_has_no_value_to_report() {
    let mut s = stack();
    let diag = |attr: u16, mfr: bool| Report { ep: 1, cluster: super::super::zcl::DIAGNOSTICS, attr, mfr, min_s: 0, max_s: 60, ..Report::EMPTY };
    assert_eq!(s.core.report_value(&mut s.app, &diag(0x7FFF, false)), None, "no attribute of the Diagnostics cluster (ZCL8 3.15), and nothing asked of the application");
    assert_eq!(s.core.report_value(&mut s.app, &diag(0x4FFF, true)), None, "a manufacturer's attribute the stack does not count is the application's, whose endpoint has no Diagnostics");
    #[cfg(feature = "diagnostics")]
    assert_eq!(s.core.report_value(&mut s.app, &diag(0x0000, false)).map(|v| v.1), Some(0x21), "NumberOfResets, a uint16 the stack counts");
}

#[test]
fn an_owed_report_whose_binding_is_no_longer_its_own_is_dropped_and_not_sent() {
    let mut s = stack();
    s.state = crate::stack::State::Up;
    s.nib.short = 0x0042;
    s.nib.tc_ext = 0x00124B00_0000_0001;
    s.bindings[0] = crate::stack::Binding { used: true, src_ep: 1, cluster: 0x0008, group: false, dst: 0x00124B00_0000_0001, dst_ep: 1 };
    for r in s.reports.iter_mut() {
        (r.pending, r.last_sent) = (false, 100_000);
    }
    s.reports[0].owed = 1;
    let sent = s.hal.sent.len();
    s.core.report_timers(&mut s.app, 100_000);
    assert_eq!(s.reports[0].owed, 0, "the On/Off report owed to entry 0, now a Level Control binding: forgotten");
    assert_eq!(s.hal.sent.len(), sent, "and nothing sent to the node of the other binding");
}
