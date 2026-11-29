use super::super::address_tests::{Scripted, IDENTITY};
use super::super::join::STEERING_OPEN_DUE;
use super::super::identify::Identifying;
#[cfg(feature = "touchlink-target")]
use super::super::touchlink::Transaction;
use super::super::reporting::DEFAULT_REPORTS;
use super::super::{Attr, Deferred, Identity, Report, NO_TRUST_CENTER};
use super::soonest;
use crate::stack::{Stack, State};
extern crate std;
use std::boxed::Box;
use std::string::String;
use std::vec::Vec;

pub(crate) type Bulb = Stack<Scripted, crate::stack::TestApp>;
pub(crate) type Set = fn(&mut Bulb, u32);

const FAR: u32 = 100_000;
pub(crate) const QUIET: u32 = match (cfg!(feature = "diagnostics"), cfg!(any(feature = "router", feature = "ota-client"))) {
    (true, _) => 60_000,
    (false, true) => FAR,
    (false, false) => super::MAX_SLEEP_MS,
};
const ON_OFF: usize = 0;
const LEVEL: usize = 1;
const COLOR_TEMP: usize = 2;
pub(crate) const STARTS: [u32; 2] = [1_000, u32::MAX - 100];

pub(crate) fn dump(s: &Bulb) -> String {
    let mut out = String::new();
    s.dump_state(&mut out).unwrap();
    out
}

pub(crate) fn quiet_as(now: u32, identity: Identity, black_box: bool) -> Bulb {
    let bx = black_box.then(|| Box::new(crate::BlackBox::EMPTY));
    let mut s = Stack::new(Scripted { random: Vec::new(), now, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx }, identity);
    let far = now.wrapping_add(FAR);
    s.state = State::Up;
    s.timer = now;
    s.report_at = far;
    let kept = s.ota_kept();
    s.ota_thaw(far, &kept);
    super::super::routing::tests::link_status_at(&mut s, far);
    super::super::routing::tests::age_at(&mut s, far);
    s.reports[LEVEL].last = s.app.level as u32;
    s.reports[COLOR_TEMP].last = s.app.mireds as u32;
    s.reports.iter_mut().for_each(|r| r.pending = false);
    s.box_rows_from(far);
    assert_eq!(s.poll(), None);
    assert!(!s.wants_poll());
    s
}

pub(crate) fn quiet(now: u32) -> Bulb {
    quiet_as(now, IDENTITY, false)
}

fn poll_at(s: &mut Bulb, at: u32) -> (Option<u8>, bool) {
    s.hal.now = at;
    let (before, sent) = (dump(s), s.hal.sent.len());
    let command = s.poll();
    (command, dump(s) != before || s.hal.sent.len() != sent)
}

pub(crate) fn announced_in(name: &str, start: fn(u32) -> Bulb, set: Set) {
    for now in STARTS {
        let at = now.wrapping_add(500);
        let mut s = start(now);
        set(&mut s, at);
        assert!(!s.wants_poll(), "{name}: a deadline is not work without one");
        for early in [now, at.wrapping_sub(1)] {
            assert_eq!(s.next_deadline(early), Some(at), "{name} from {now}: the deadline seen at {early}");
            assert_eq!(poll_at(&mut s, early), (None, false), "{name} from {now}: a poll at {early}, before the deadline");
        }
        assert_eq!(s.next_deadline(at), Some(at), "{name} from {now}: the deadline when it comes");
        assert_eq!(s.next_deadline(at.wrapping_add(7)), Some(at.wrapping_add(7)), "{name} from {now}: a deadline gone by is now");
        assert!(poll_at(&mut s, at).1, "{name} from {now}: the poll at the deadline does its work");
    }
}

pub(crate) fn announced(name: &str, set: Set) {
    announced_in(name, quiet, set);
}

pub(crate) fn earlier_of_two(start: fn(u32) -> Bulb, timers: &[(&str, Set)]) {
    for now in STARTS {
        for (i, (name, first)) in timers.iter().enumerate() {
            let (other, second) = timers[(i + 1) % timers.len()];
            let mut s = start(now);
            first(&mut s, now.wrapping_add(300));
            second(&mut s, now.wrapping_add(700));
            assert_eq!(s.next_deadline(now), Some(now.wrapping_add(300)), "{name} before {other} from {now}");
            let mut s = start(now);
            second(&mut s, now.wrapping_add(300));
            first(&mut s, now.wrapping_add(700));
            assert_eq!(s.next_deadline(now), Some(now.wrapping_add(300)), "{other} before {name} from {now}");
        }
    }
}

#[cfg(feature = "router")]
const TIMERS: [(&str, Set); 19] = [
    ("leave", |s, at| s.leave_at = Some(at)),
    ("channel change", |s, at| s.channel_at = Some((at, 20))),
    ("PAN change", |s, at| s.pan_at = Some((at, 0x2222))),
    ("device announce", |s, at| s.announce_at = Some(at)),
    ("beacon", |s, at| s.beacon_at = Some(at)),
    ("rejoin response wait", |s, at| s.rejoin_wait = Some((true, at, 0x0000, 0))),
    ("silence", |s, at| s.heard_at = at.wrapping_sub(super::super::SILENCE_MS + 1)),
    ("address conflict report", |s, at| (s.conflict, s.conflict_due) = ((0x1234, at.wrapping_add(5_000)), Some(at))),
    ("frames under an unknown key", |s, at| (s.unknown_key_frames, s.heard_at) = (5, at.wrapping_sub(super::super::KEY_MISSED_MS + 1))),
    ("PAN conflict report quiet time", |s, at| s.pan_report_at = Some(at)),
    ("address conflict memory", |s, at| s.conflict = (0x1234, at)),
    ("broadcast transaction", |s, at| (s.seen[super::super::BTT - 1].used, s.seen[super::super::BTT - 1].expires) = (true, at)),
    ("APS duplicate", |s, at| (s.aps_dups[super::super::APS_DUPS - 1].used, s.aps_dups[super::super::APS_DUPS - 1].expires) = (true, at)),
    ("link key exchange", |s, at| (s.tclk_step, s.tclk_at) = (1, at)),
    ("end device timeout response", |s, at| s.ed_timeout.wait = Some(at)),
    ("periodic report", |s, at| {
        s.reports[LEVEL].last_sent = at.wrapping_sub(3_600_000);
        bind(s, 1, 0x0008);
    }),
    ("report of a change", |s, at| {
        let r = &mut s.reports[ON_OFF];
        (r.last, r.min_s, r.last_sent, r.pending) = (1, 2, at.wrapping_sub(2_000), true);
        bind(s, 1, 0x0006);
    }),
    ("configured report tick", |s, at| {
        (s.reports[DEFAULT_REPORTS], s.report_at) = (Report { ep: 2, cluster: 0x000C, attr: 0x0055, max_s: 3600, last_sent: at, ..Report::EMPTY }, at);
        bind(s, 2, 0x000C);
    }),
    ("timer of the application while joined", |s, at| s.app.joined_at = Some(at)),
];

#[cfg(all(feature = "router", feature = "ota-client"))]
const OTA: [(&str, Set); 1] = [("OTA", |s, at| s.ota.at = at)];
#[cfg(all(feature = "router", not(feature = "ota-client")))]
const OTA: [(&str, Set); 0] = [];

#[cfg(all(feature = "router", feature = "touchlink-target"))]
const TOUCHLINK: [(&str, Set); 1] = [("touchlink transaction", |s, at| s.touchlink = Some(Transaction { id: 1, initiator: 2, until: at, response: 3, pan: 4 }))];
#[cfg(all(feature = "router", not(feature = "touchlink-target")))]
const TOUCHLINK: [(&str, Set); 0] = [];

const IDENTIFYING: [(&str, Set); 1] = [("identify", |s, at| s.identify = [Identifying { ep: 1, until: at }])];

const TRANSITIONS: [(&str, Set); 1] = [("timer of the application", |s, at| s.app.at = Some(at))];

const WAITS: [(&str, Set); 5] = [
    ("retry of a join", |s, at| (s.state, s.timer) = (State::Down, at)),
    ("scan of a channel", |s, at| (s.state, s.timer) = (State::Scan, at)),
    ("association poll", |s, at| (s.state, s.timer) = (State::AssocPoll, at)),
    ("association response", |s, at| (s.state, s.timer) = (State::AssocWait, at)),
    ("network key", |s, at| (s.state, s.timer) = (State::WaitKey, at)),
];

#[cfg(feature = "router")]
fn joined_timers() -> Vec<(&'static str, Set)> {
    let modules = [&super::super::routing::tests::TIMERS[..], &super::super::parent::tests::TIMERS[..], &super::super::gp::tests::TIMERS[..]];
    TIMERS.iter().chain(&OTA).chain(&TOUCHLINK).chain(IDENTIFYING.iter()).chain(TRANSITIONS.iter()).chain(modules.into_iter().flatten()).copied().collect()
}

#[test]
fn the_soonest_of_no_time_is_none_and_of_a_time_gone_by_is_now() {
    assert_eq!(soonest(1_000, []), None);
    assert_eq!(soonest(1_000, [1_500]), Some(1_500));
    assert_eq!(soonest(1_000, [1_000]), Some(1_000));
    assert_eq!(soonest(1_000, [999]), Some(1_000));
    assert_eq!(soonest(1_000, [0]), Some(1_000));
    assert_eq!(soonest(1_000, [1_500, 1_200, 1_700]), Some(1_200));
    assert_eq!(soonest(1_000, [1_500, 900]), Some(1_000));
}

#[test]
fn the_soonest_time_is_counted_from_now_across_the_wrap_of_the_clock() {
    assert_eq!(soonest(u32::MAX - 10, [5, u32::MAX - 2]), Some(u32::MAX - 2));
    assert_eq!(soonest(u32::MAX - 10, [5, 90]), Some(5));
    assert_eq!(soonest(u32::MAX - 10, [u32::MAX - 11, 90]), Some(u32::MAX - 10));
    assert_eq!(soonest(3, [u32::MAX, 90]), Some(3));
    assert_eq!(soonest(0, [0x7FFF_FFFF]), Some(0x7FFF_FFFF));
    assert_eq!(soonest(0, [0x8000_0000]), Some(0));
}

#[cfg(feature = "diagnostics")]
#[test]
fn a_quiet_joined_stack_waits_for_the_noise_measurement_of_its_diagnostics() {
    for now in STARTS {
        let s = quiet(now);
        assert_eq!(s.next_deadline(now), Some(now.wrapping_add(60_000)));
    }
}

#[cfg(feature = "router")]
#[test]
fn every_timer_of_a_joined_stack_is_its_deadline_and_a_poll_before_it_changes_nothing() {
    for (name, set) in TIMERS.iter().chain(&OTA).chain(&TOUCHLINK).chain(IDENTIFYING.iter()).chain(TRANSITIONS.iter()) {
        announced(name, *set);
    }
}

#[cfg(feature = "router")]
#[test]
fn the_earlier_of_two_timers_is_the_deadline() {
    earlier_of_two(quiet, &joined_timers());
}

#[test]
fn a_stack_not_joined_waits_for_its_one_timer_whatever_the_timers_of_a_joined_one() {
    for (name, set) in WAITS.iter().chain(TRANSITIONS.iter()).chain(IDENTIFYING.iter()) {
        announced_in(
            name,
            |now| {
                let mut s = quiet(now);
                s.state = State::Down;
                s.timer = now.wrapping_add(900);
                (s.leave_at, s.leave_rejoin) = (Some(now), true);
                super::super::routing::tests::link_status_at(&mut s, now);
                s.app.joined_at = Some(now);
                s
            },
            *set,
        );
    }
}

#[cfg(feature = "touchlink-target")]
#[test]
fn a_factory_reset_asked_off_a_network_is_a_deadline_of_its_own() {
    announced_in(
        "factory reset off a network",
        |now| {
            let mut s = quiet(now);
            (s.state, s.timer) = (State::Down, now.wrapping_add(900));
            s
        },
        |s, at| s.leave_at = Some(at),
    );
}

#[cfg(feature = "touchlink-target")]
#[test]
fn a_touchlink_transaction_ends_at_its_time_in_a_stack_not_joined_too() {
    announced_in(
        "touchlink transaction",
        |now| {
            let mut s = quiet(now);
            (s.state, s.timer) = (State::Down, now.wrapping_add(900));
            s
        },
        |s, at| s.touchlink = Some(Transaction { id: 1, initiator: 2, until: at, response: 3, pan: 4 }),
    );
}

#[test]
fn the_timer_of_joining_means_nothing_to_a_joined_stack() {
    let mut s = quiet(1_000);
    s.timer = 1_200;
    assert_eq!(s.next_deadline(1_000), Some(1_000 + QUIET));
    assert_eq!(s.join_deadline(1_000), Some(1_200));
}

#[cfg(feature = "router")]
#[test]
fn the_deadlines_of_a_module_with_nothing_waiting_are_none() {
    let s = quiet(1_000);
    assert_eq!(s.key_missed_deadline(1_000), None);
    assert_eq!(s.net_deadline(1_000), None);
    assert_eq!(s.gp_deadline(1_000), None);
    assert_eq!(s.tclk_deadline(1_000), None);
    assert_eq!(s.touchlink_deadline(1_000), None);
    assert_eq!(s.frag_deadline(1_000), None);
    assert_eq!(s.box_deadline(1_000), None);
    assert_eq!(s.link_deadline(1_000), Some(181_001));
    assert_eq!(s.routing_deadline(1_000), Some(101_000));
    assert_eq!(s.parent_deadline(1_000), None);
    assert_eq!(s.ota_deadline(1_000), cfg!(feature = "ota-client").then_some(101_000));
    assert_eq!(crate::stack::Application::next_deadline(&s.app, 1_000, true), None);
    assert_eq!(s.report_deadline(&s.app, 1_000), None, "no binding, no report");
}

#[test]
fn frames_under_an_unknown_key_wait_for_five_of_them_no_rejoin_under_way_and_a_trust_center() {
    let waiting = |change: fn(&mut Bulb)| {
        let mut s = quiet(1_000);
        (s.unknown_key_frames, s.heard_at) = (5, 1_000);
        change(&mut s);
        s.key_missed_deadline(1_000)
    };
    if !quiet(1_000).routes() {
        assert_eq!(waiting(|_| {}), None, "an end device has a rule of its own for a newer key (SEC-06), not this one of a router");
        return;
    }
    assert_eq!(waiting(|_| {}), Some(31_001));
    assert_eq!(waiting(|s| s.unknown_key_frames = 4), None);
    assert_eq!(waiting(|s| s.unknown_key_frames = 6), Some(31_001));
    assert_eq!(waiting(|s| s.rejoin_wait = Some((false, 9_000, 0, 0))), None);
    assert_eq!(waiting(|s| s.nib.tc_ext = NO_TRUST_CENTER), None);
}

#[test]
fn a_settled_address_conflict_has_no_deadline() {
    let mut s = quiet(1_000);
    s.conflict = (crate::nwk::BROADCAST_ALL, 1_200);
    assert_eq!(s.net_deadline(1_000), None);
    s.conflict.0 = 0x1234;
    assert_eq!(s.net_deadline(1_000), Some(1_200));
}

#[test]
fn a_table_entry_not_in_use_has_no_deadline() {
    let mut s = quiet(1_000);
    (s.seen[0].expires, s.aps_dups[0].expires) = (1_100, 1_100);
    (s.tclk_step, s.tclk_at) = (0, 1_100);
    assert_eq!(s.net_deadline(1_000), None);
    assert_eq!(s.tclk_deadline(1_000), None);
    assert_eq!(s.next_deadline(1_000), Some(1_000 + QUIET));
}

fn report(min_s: u16, max_s: u16, pending: bool) -> Report {
    Report { ep: 1, min_s, max_s, pending, last_sent: 10_000, ..Report::EMPTY }
}

#[test]
fn a_report_is_due_at_its_longest_interval_or_after_a_change_at_its_shortest() {
    assert_eq!(report(5, 60, false).deadline(10_000), Some(70_000));
    assert_eq!(report(5, 60, true).deadline(10_000), Some(15_000));
    assert_eq!(report(5, 60, true).deadline(16_000), Some(16_000));
    assert_eq!(report(5, 0, false).deadline(10_000), None);
    assert_eq!(report(5, 0, true).deadline(10_000), Some(15_000));
    assert_eq!(report(0, 60, true).deadline(10_000), Some(10_000));
    assert_eq!(report(90, 60, true).deadline(10_000), Some(70_000));
    assert_eq!(Report { ep: 0, ..report(5, 60, true) }.deadline(10_000), None, "a free entry");
}

#[test]
fn a_report_long_past_its_interval_is_due_now_whenever_its_last_one_was() {
    for since in [60_000u32, 0x7FFF_FFFF, 0x8000_0000, 0xFFFF_0000] {
        let now = 10_000u32.wrapping_add(since);
        assert_eq!(report(5, 60, false).deadline(now), Some(now), "{since}");
        assert_eq!(report(5, 0, true).deadline(now), Some(now), "{since}");
    }
    assert_eq!(report(5, 60, false).deadline(69_999), Some(70_000));
}

#[test]
fn a_change_is_measured_by_the_class_of_its_type() {
    use super::super::reporting::moved;
    let cases: [(u8, u32, u32, u32, bool); 26] = [
        (0x20, 100, 103, 3, true),
        (0x20, 100, 102, 3, false),
        (0x21, 100, 97, 3, true),
        (0x21, 100, 100, 0, false),
        (0x21, 100, 101, 0, true),
        (0x29, 0xFFFF, 0x0001, 5, false),
        (0x29, 0xFFFD, 0x0003, 5, true),
        (0x29, 0xFFFD, 0x0003, 0xFFFA, true),
        (0x29, 0x0001, 0xFFFF, 2, true),
        (0x28, 0xFF, 0x01, 2, true),
        (0x28, 0xFF, 0x01, 3, false),
        (0x2B, 0xFFFF_FFFF, 1, 2, true),
        (0x2A, 0xFF_FFFF, 1, 3, false),
        (0x39, 5.0f32.to_bits(), 6.0f32.to_bits(), 1.0f32.to_bits(), true),
        (0x39, 5.0f32.to_bits(), 4.5f32.to_bits(), 1.0f32.to_bits(), false),
        (0x39, 5.0f32.to_bits(), 4.0f32.to_bits(), (-1.0f32).to_bits(), true),
        (0x39, 5.0f32.to_bits(), 4.5f32.to_bits(), (-1.0f32).to_bits(), false),
        (0x38, 0x4500, 0x4600, 0x3C00, true),
        (0x38, 0x4500, 0x4580, 0x3C00, false),
        (0x38, 0x4500, 0x4580, 0xBC00, false),
        (0x38, 0x0400, 0x03FF, 0x0001, true),
        (0x38, 0x0400, 0x03FF, 0x0002, false),
        (0x38, 0xC500, 0x4500, 0x4000, true),
        (0x10, 0, 1, 0, true),
        (0x30, 7, 7, 0, false),
        (0x18, 0x01, 0x03, 9, true),
    ];
    for (ty, from, to, change, want) in cases {
        assert_eq!(moved(ty, from, to, change), want, "{ty:02X} {from:X} -> {to:X} by {change:X}");
    }
}

#[test]
fn a_report_that_is_switched_off_has_no_deadline() {
    assert_eq!(report(5, 0xFFFF, false).deadline(10_000), None);
    assert_eq!(report(5, 0xFFFF, true).deadline(10_000), None);
    assert_eq!(report(5, 0xFFFE, true).deadline(10_000), Some(15_000));
}

fn bind(s: &mut Bulb, src_ep: u8, cluster: u16) {
    let slot = s.bindings.iter().position(|b| !b.used).unwrap();
    s.bindings[slot] = crate::stack::Binding { used: true, src_ep, cluster, group: false, dst: s.nib.tc_ext, dst_ep: 1 };
}

#[test]
fn the_tick_of_the_reports_runs_only_while_one_the_application_does_not_announce_is_bound() {
    let mut s = quiet(1_000);
    s.report_at = 1_700;
    assert_eq!(s.report_deadline(&s.app, 1_000), None, "the default reports, unbound, ask for nothing");
    bind(&mut s, 1, 0x0006);
    s.reports[ON_OFF].pending = false;
    assert_eq!(s.report_deadline(&s.app, 1_000), Some(3_601_000), "bound, the announced on/off needs no tick");
    s.reports[DEFAULT_REPORTS + 4] = Report { ep: 2, cluster: 0x000C, attr: 0x0055, min_s: 0, max_s: 60, last_sent: 1_000, ..Report::EMPTY };
    assert_eq!(s.report_deadline(&s.app, 1_000), Some(3_601_000), "the analog input, not announced but unbound");
    bind(&mut s, 2, 0x000C);
    assert_eq!(s.report_deadline(&s.app, 1_000), Some(1_700));
    s.reports[DEFAULT_REPORTS + 4].ep = 0;
    assert_eq!(s.report_deadline(&s.app, 1_000), Some(3_601_000), "nor do free entries");
}

#[test]
fn an_announced_report_without_a_binding_is_not_made_when_due_and_starts_again_at_its_first_binding() {
    for now in STARTS {
        let mut s = quiet(now);
        let late = now.wrapping_add(3_700_000);
        s.hal.now = late;
        s.app.level -= 1;
        s.core.report_changed(Attr { ep: 1, cluster: 0x0008, id: 0x0000, mfr: None });
        s.reports[COLOR_TEMP].pending = true;
        let (seq, before) = (s.zcl_seq, s.reports);
        assert_eq!(s.report_deadline(&s.app, late), None, "unbound, due long ago, and no deadline");
        s.core.report_timers(&mut s.app, late);
        assert_eq!((s.zcl_seq, s.hal.sent.len()), (seq, 0), "from {now}: no Report Attributes is made for no destination (ZCL8 2.5.11.2)");
        assert!(s.reports.iter().zip(before).all(|(r, b)| (r.last, r.last_sent, r.pending) == (b.last, b.last_sent, b.pending)), "from {now}: nor taken, so no state moves without a deadline");
        bind(&mut s, 1, 0x0008);
        let slot = s.bindings.iter().rposition(|b| b.used).unwrap();
        s.core.reports_rebound(&mut s.app, slot);
        let level = s.reports[LEVEL];
        assert_eq!((level.pending, level.last, level.last_sent), (false, s.app.level as u32, late), "from {now}: its first binding drops the change it had no destination for, takes the value and starts the maximum again");
        assert_eq!(s.report_deadline(&s.app, late), Some(late.wrapping_add(3_600_000)));
        assert!(s.reports[COLOR_TEMP].pending && s.reports[ON_OFF].last_sent == before[ON_OFF].last_sent, "from {now}: the reports of other clusters stay as they were");
        s.core.report_changed(Attr { ep: 1, cluster: 0x0008, id: 0x0000, mfr: None });
        bind(&mut s, 1, 0x0008);
        let slot = s.bindings.iter().rposition(|b| b.used).unwrap();
        s.core.reports_rebound(&mut s.app, slot);
        assert!(s.reports[LEVEL].pending, "from {now}: a second binding of a bound cluster keeps the change it is owed");
    }
}

#[test]
fn the_deadline_follows_the_announced_changes_of_a_bound_lamp_that_has_the_cluster() {
    for (has, colour) in [(false, None), (true, Some(3_000))] {
        let mut s = quiet(1_000);
        s.app.colour = has;
        s.reports.iter_mut().for_each(|r| (r.min_s, r.last_sent, r.pending) = (0, 1_000, false));
        for cluster in [0x0006, 0x0008, 0x0300] {
            bind(&mut s, 1, cluster);
        }
        s.report_at = 7_200_000;
        assert_eq!(s.report_deadline(&s.app, 1_000), Some(3_601_000));
        let at = |cluster: u16, id: u16| Attr { ep: 1, cluster, id, mfr: None };
        s.reports[COLOR_TEMP].min_s = 2;
        s.core.report_changed(at(0x0300, 0x0007));
        assert_eq!(s.report_deadline(&s.app, 1_000), colour.or(Some(3_601_000)));
        s.reports[COLOR_TEMP].pending = false;
        s.reports[LEVEL].min_s = 4;
        s.core.report_changed(at(0x0008, 0x0000));
        assert_eq!(s.report_deadline(&s.app, 1_000), Some(5_000));
        s.reports[LEVEL].pending = false;
        s.reports[ON_OFF].min_s = 6;
        s.core.report_changed(at(0x0006, 0x0000));
        assert_eq!(s.report_deadline(&s.app, 1_000), Some(7_000));
        s.core.report_changed(at(0x0006, 0x0001));
        s.core.report_changed(Attr { mfr: Some(0x1141), ..at(0x0008, 0x0000) });
        assert!(!s.reports[LEVEL].pending, "another attribute, or the same under a manufacturer code, is not this one");
        assert_eq!(s.reports[ON_OFF].change, 0, "on/off is a boolean: any change is one");
    }
}

#[test]
fn a_change_the_application_announces_makes_its_report_pending_and_no_other() {
    use crate::stack::Cx;
    let at = |cluster: u16, id: u16| Attr { ep: 1, cluster, id, mfr: None };
    for (changed, slot) in [(at(0x0006, 0x0000), ON_OFF), (at(0x0008, 0x0000), LEVEL), (at(0x0300, 0x0007), COLOR_TEMP)] {
        let mut s = quiet(1_000);
        s.app.colour = true;
        s.reports.iter_mut().for_each(|r| r.pending = false);
        Cx::new(&mut s.core).changed(changed);
        assert_eq!(s.reports.iter().map(|r| r.pending).collect::<Vec<_>>()[..3], [slot == ON_OFF, slot == LEVEL, slot == COLOR_TEMP]);
    }
    let mut s = quiet(1_000);
    s.reports.iter_mut().for_each(|r| r.pending = false);
    Cx::new(&mut s.core).changed(at(0x0006, 0x0001));
    Cx::new(&mut s.core).changed(Attr { mfr: Some(0x1141), ..at(0x0008, 0x0000) });
    assert!(s.reports.iter().all(|r| !r.pending), "nothing reported changed, nothing pending");
}

pub(crate) const WORK: [(&str, fn(&mut Bulb)); 7] = [
    ("deferred reply", |s| s.deferred = Some(Deferred { dst: 0, dst_ep: 1, ep: 1, cluster: 6, profile: 0x0104, secured: false, len: 3, data: [0; 8] })),
    ("queued command", |s| s.app.queued = Some(1)),
    ("unsaved tables", |s| s.tables_dirty = true),
    ("unsaved state of the application", |s| s.app.dirty = true),
    ("unsaved reporting", |s| s.reports_dirty = true),
    ("network to open after joining", |s| s.steering = STEERING_OPEN_DUE),
    ("child list not yet given to the radio", |s| s.children_to_publish()),
];

#[test]
fn a_poll_is_wanted_exactly_when_one_without_time_passing_does_something() {
    let mut s = quiet(1_000);
    assert_eq!(poll_at(&mut s, 1_000), (None, false));
    for (name, set) in WORK {
        let mut s = quiet(1_000);
        set(&mut s);
        assert!(s.wants_poll(), "{name}");
        let (command, changed) = poll_at(&mut s, 1_000);
        assert!(changed, "{name}: the poll does it");
        assert_eq!(command.is_some(), name == "queued command", "{name}");
        assert!(!s.wants_poll(), "{name}: done by one poll");
        assert_eq!(poll_at(&mut s, 1_000), (None, false), "{name}: and nothing is left for another");
    }
}

#[test]
fn what_only_a_joined_stack_does_is_no_work_for_one_that_is_not() {
    for (name, set) in WORK {
        let mut s = quiet(1_000);
        (s.state, s.timer) = (State::Down, 9_000);
        set(&mut s);
        let always = matches!(name, "deferred reply" | "queued command");
        assert_eq!(s.wants_poll(), always, "{name}");
        assert_eq!(poll_at(&mut s, 1_000).1, always, "{name}");
    }
}

#[test]
fn a_network_is_opened_after_joining_only_once_the_device_was_announced() {
    let mut s = quiet(1_000);
    (s.steering, s.announce_at) = (STEERING_OPEN_DUE, Some(1_400));
    assert!(!s.wants_poll());
    assert_eq!(poll_at(&mut s, 1_399), (None, false));
    s.steering = STEERING_OPEN_DUE - 1;
    s.announce_at = None;
    assert!(!s.wants_poll());
}

#[test]
fn a_queued_command_is_work_while_a_reply_waits_behind_it() {
    let mut s = quiet(1_000);
    s.app.queued = Some(2);
    s.deferred = Some(Deferred { dst: 0, dst_ep: 1, ep: 1, cluster: 6, profile: 0x0104, secured: false, len: 3, data: [0; 8] });
    assert_eq!(poll_at(&mut s, 1_000).0, Some(2));
    assert!(s.wants_poll());
    assert!(s.deferred.is_some());
    assert_eq!(poll_at(&mut s, 1_000), (None, true));
    assert!(!s.wants_poll());
}

#[test]
fn the_dump_of_the_state_names_every_field_and_shows_the_black_box() {
    let s = quiet_as(1_000, IDENTITY, true);
    let text = dump(&s);
    let fields = ["black_box Some(BlackBox", "state Up", "timer 1000", "routing Routing", "seen [", "parent Parent", "gp Gp", "frag Frag", "diag Diag", "report_at 101000", "queued None", "dirty false"];
    for field in fields {
        assert!(text.lines().any(|l| l.starts_with(field)), "{field}");
    }
    assert!(dump(&quiet(1_000)).starts_with("black_box None\n"));
}

#[test]
fn the_deadline_is_never_further_than_the_longest_sleep_whatever_waits() {
    use super::MAX_SLEEP_MS;
    for now in STARTS {
        let mut s = quiet(now);
        (s.state, s.timer) = (State::Down, now.wrapping_add(0x7000_0000));
        assert_eq!(s.next_deadline(now), Some(now.wrapping_add(MAX_SLEEP_MS)), "from {now}");
        s.timer = now.wrapping_add(MAX_SLEEP_MS - 1);
        assert_eq!(s.next_deadline(now), Some(now.wrapping_add(MAX_SLEEP_MS - 1)));
    }
}

#[test]
fn after_a_jump_of_the_clock_every_deadline_gone_by_is_met_once_and_a_periodic_report_goes_out_once() {
    for now in STARTS {
        for jump in [3_600_000u32, 86_400_000, 0x7FFF_FFFF] {
            let mut s = quiet(now);
            bind(&mut s, 1, 0x0006);
            bind(&mut s, 1, 0x0008);
            s.reports[LEVEL].last_sent = now;
            let at = now.wrapping_add(jump);
            s.heard_at = at;
            assert!(poll_at(&mut s, at).1, "{jump} ms after {now}: the timers gone by do their work");
            assert_eq!(s.reports[LEVEL].last_sent, at, "{jump} ms after {now}: the report of the level goes out");
            assert_eq!(s.reports[ON_OFF].last_sent, at, "and that of on/off, whose maximum went by as well");
            let next = s.next_deadline(at).unwrap();
            assert!(next.wrapping_sub(at) > 0 && next.wrapping_sub(at) <= super::MAX_SLEEP_MS, "{jump} ms after {now}: nothing is left to catch up, next in {} ms", next.wrapping_sub(at));
            assert_eq!(poll_at(&mut s, at), (None, false), "{jump} ms after {now}: a second poll at the same time makes up for nothing");
            assert_eq!(s.reports[LEVEL].last_sent, at);
        }
    }
}

#[cfg(feature = "router")]
#[test]
fn thirty_days_joined_leaping_from_deadline_to_deadline_wake_the_stack_only_at_them() {
    for start in STARTS {
        let mut s = quiet(start);
        let mut now = start;
        let mut wakes = 0u32;
        while crate::util::elapsed(now, start) < 30 * 86_400_000 {
            let at = s.next_deadline(now).unwrap();
            let gap = at.wrapping_sub(now);
            assert!(gap <= super::MAX_SLEEP_MS, "a deadline {gap} ms ahead at {now}");
            if gap > 1 && wakes.is_multiple_of(97) {
                assert_eq!(poll_at(&mut s, at.wrapping_sub(1)), (None, false), "a poll a millisecond before {at}");
            }
            now = at;
            s.heard_at = now;
            s.hal.sent.clear();
            s.hal.now = now;
            s.poll();
            wakes += 1;
            assert_eq!(s.state, State::Up);
        }
        let expected = if cfg!(feature = "diagnostics") { 2_600_000..3_000_000 } else { 300_000..400_000 };
        assert!(expected.contains(&wakes), "{wakes} wake-ups in thirty days from {start}, nearly all of them the retries of a noise floor this HAL never measures");
    }
}

#[test]
fn thirty_days_off_the_network_leave_no_timer_of_a_joined_stack_on_the_wrong_side_of_the_wrap() {
    for start in STARTS {
        let mut s = quiet(start);
        s.report_at = start.wrapping_add(1_000);
        let mut now = start;
        for _ in 0..30 {
            (s.state, s.timer) = (State::Down, now);
            assert!(poll_at(&mut s, now).1, "a retry of the join");
            now = now.wrapping_add(86_400_000);
        }
        let back = now;
        s.hal.now = back;
        s.core.resume(back);
        #[cfg(feature = "diagnostics")]
        assert_eq!(s.diag.noise_at, back, "the noise is measured at once, not in nineteen days");
        assert_eq!((s.diag_deadline(back), s.report_at, s.ota_at()), (cfg!(feature = "diagnostics").then_some(back), back, if cfg!(feature = "ota-client") { back } else { 0 }), "from {start}");
        assert!(s.next_deadline(back).is_some_and(|at| at.wrapping_sub(back) < 1_000));
    }
}

#[cfg(feature = "blackbox")]
#[test]
fn thirty_days_off_the_network_leave_the_row_of_the_black_box_due_at_once_not_on_the_wrong_side_of_the_wrap() {
    for start in STARTS {
        let mut s = quiet_as(start, IDENTITY, true);
        let mut now = start;
        for _ in 0..30 {
            (s.state, s.timer) = (State::Down, now);
            poll_at(&mut s, now);
            now = now.wrapping_add(86_400_000);
        }
        s.hal.now = now;
        s.core.resume(now);
        assert_eq!(s.box_deadline(now), Some(now), "from {start}");
    }
}

#[test]
fn what_the_last_step_saw_of_the_receive_queue_is_no_state() {
    let mut s = quiet(1_000);
    let before = dump(&s);
    s.rx_drained = !s.rx_drained;
    assert_eq!(dump(&s), before);
}

#[cfg(feature = "ota-client")]
#[test]
fn an_application_without_an_ota_client_has_no_ota_deadline() {
    for now in STARTS {
        let mut s = quiet(now);
        let at = now.wrapping_add(500);
        s.ota.at = at;
        assert_eq!(s.next_deadline(now), Some(at), "from {now}: the lamp is a client");
        s.ota_client = None;
        assert_ne!(s.next_deadline(now), Some(at), "from {now}: nobody to query for");
        s.hal.now = at.wrapping_add(1_000);
        assert_eq!(poll_at(&mut s, at.wrapping_add(1_000)), (None, false), "from {now}: and no work when it comes");
    }
}

#[cfg(feature = "finding-binding")]
#[test]
fn the_waits_of_finding_and_binding_are_deadlines() {
    use crate::stack::finding_binding::{FindBind, QUERY_WINDOW_MS, ZDO_WAIT_MS};
    use crate::stack::CommissioningStatus;
    for now in STARTS {
        let mut s = quiet(now);
        let end = now.wrapping_add(QUERY_WINDOW_MS);
        (s.fb, s.bdb.status) = (FindBind::querying(1, end), CommissioningStatus::InProgress);
        for early in [now, end.wrapping_sub(1)] {
            assert_eq!(s.next_deadline(early), Some(end), "from {now}: the end of the window of the Identify Query seen at {early} (BDB 3.0.1 8.5 step 4)");
        }
        s.hal.now = end.wrapping_sub(1);
        s.poll();
        assert_eq!(s.commissioning_status(), CommissioningStatus::InProgress, "from {now}: still listening for responses just before the end");
        s.hal.now = end;
        s.poll();
        assert_eq!(s.commissioning_status(), CommissioningStatus::NoIdentifyQueryResponse, "from {now}: nobody answered by the end");
        let mut s = quiet(now);
        let end = now.wrapping_add(ZDO_WAIT_MS);
        s.fb = FindBind::describing(1, end);
        assert_eq!(s.next_deadline(now), Some(end), "from {now}: the wait for the Simple_Desc_rsp (step 6)");
        let sent = s.hal.sent.len();
        s.hal.now = end;
        s.poll();
        assert_eq!(s.hal.sent.len(), sent + 1, "from {now}: at its end the Simple_Desc_req to the next respondent");
    }
}

#[cfg(feature = "finding-binding")]
#[test]
fn the_steps_of_finding_and_binding_that_wait_for_nothing_are_due_at_once() {
    use crate::stack::finding_binding::{FindBind, ZDO_WAIT_MS};
    for now in STARTS {
        let mut s = quiet(now);
        s.fb = FindBind::starting(1);
        assert_eq!(s.next_deadline(now), Some(now), "from {now}: the Identify Query goes out at once (BDB 3.0.1 8.5 step 3)");
        s.fb = FindBind::described(1);
        assert_eq!(s.next_deadline(now), Some(now), "from {now}: the bindings follow the Simple_Desc_rsp at once (step 8)");
        let end = now.wrapping_add(ZDO_WAIT_MS);
        s.fb = FindBind::addressing(1, end);
        s.nib.tc_ext = super::super::NO_TRUST_CENTER;
        assert_eq!(s.next_deadline(now), Some(end), "from {now}: the wait for the IEEE_addr_rsp of a respondent of unknown address");
        s.nib.tc_ext = 0x00124B00_0000_0001;
        assert_eq!(s.next_deadline(now), Some(now), "from {now}: its address known, the binding is due before the wait ends");
        s.poll();
        assert_eq!((s.fb.active(), s.commissioning_status()), (false, crate::stack::CommissioningStatus::Success), "from {now}: taken at that poll, nothing to bind with the last respondent, the procedure ends (step 11)");
    }
}
