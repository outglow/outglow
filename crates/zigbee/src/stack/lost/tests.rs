use super::{Seek, PARENT_RETRIES};
use crate::hal::TxStatus;
use crate::mac::Role;
use crate::stack::bdb::Rejoining;
use crate::stack::deadline::tests::{quiet, Bulb};
use crate::stack::State;

const LISTENING: Role = Role::EndDevice { rx_on_when_idle: true };

fn end_device(now: u32) -> Bulb {
    let mut s = quiet(now);
    s.core.state = State::Up;
    s.core.node.role = LISTENING;
    s
}

#[test]
fn an_acknowledgement_counts_the_failures_from_zero_and_a_busy_channel_is_none() {
    let mut s = end_device(1_000);
    s.core.parent_failed();
    s.core.parent_failed();
    for status in [TxStatus::ChannelBusy, TxStatus::NoAck, TxStatus::Sent] {
        s.core.parent_acked(status);
    }
    assert_eq!(s.core.parent_link_failures(), 2);
    s.core.parent_acked(TxStatus::Acked { frame_pending: false });
    assert_eq!(s.core.parent_link_failures(), 0);
    s.core.ed_timeout.failures = u8::MAX;
    s.core.parent_failed();
    assert_eq!(s.core.parent_link_failures(), u8::MAX);
}

#[test]
fn a_frame_its_parent_acknowledges_counts_the_failures_from_zero() {
    let mut s = end_device(1_000);
    s.core.nib.parent = 0x1003;
    s.core.parent_failed();
    s.core.parent_failed();
    s.core.nwk_data(0x0000, &[0x40, 0x01, 0x06, 0x00, 0x04, 0x01, 0x01, 0x01, 0x00]);
    assert_eq!(s.hal.sent.len(), 1, "sent to the parent with an acknowledgement asked for");
    assert_eq!(s.core.parent_link_failures(), 0, "and acknowledged");
}

#[test]
fn the_step_that_takes_the_parent_for_lost_does_nothing_else() {
    let mut s = end_device(1_000);
    s.core.ed_timeout.failures = PARENT_RETRIES;
    let kept = s.core.ota_kept();
    s.core.ota_thaw(1_000, &kept);
    let ota = s.core.ota_state();
    s.poll();
    assert_eq!(s.core.state, State::Scan, "lost, a scan for a parent first");
    assert_eq!((s.core.ota_state(), s.core.ota_at()), (ota, if cfg!(feature = "ota-client") { 1_000 } else { 0 }), "the OTA query due waits for the rejoin, not sent into it to be dropped");
}

#[test]
fn only_an_end_device_takes_the_leave_of_its_parent_for_the_loss_of_it() {
    for mut s in [end_device(1_000), quiet(1_000)] {
        let lost = !s.core.routes();
        s.core.nib.parent = 0x1234;
        let h = crate::nwk::Header::new(crate::nwk::FRAME_CMD, 0xFFFF, 0x1234, 1, 9);
        s.core.parent_leaves(&h, 0x1234);
        assert_eq!(s.core.state != State::Up, lost, "{:?}: off the network to look for a parent", s.core.role());
    }
}

#[cfg(feature = "sleepy")]
#[test]
fn a_sleepy_end_device_that_must_take_a_new_address_polls_for_it_100_ms_later() {
    let mut s = end_device(1_000);
    s.core.node.role = Role::EndDevice { rx_on_when_idle: false };
    let me = s.core.nib.short;
    s.core.address_conflict_resolve(me);
    assert_eq!(s.core.rejoin_wait.map(|w| w.0), Some(true), "waiting for the Rejoin Response its parent sends with the new address");
    assert_eq!(s.core.poll_deadline(1_000), Some(1_100), "the first poll for it 100 ms on, not a short interval");
}

#[test]
fn a_poll_is_counted_only_on_the_network() {
    let mut s = end_device(1_000);
    s.core.state = State::AssocPoll;
    s.core.parent_polled(TxStatus::NoAck);
    assert_eq!(s.core.parent_link_failures(), 0);
    s.core.state = State::Up;
    for status in [TxStatus::NoAck, TxStatus::ChannelBusy, TxStatus::NoAck] {
        s.core.parent_polled(status);
    }
    assert_eq!(s.core.parent_link_failures(), 2);
    s.core.parent_polled(TxStatus::Acked { frame_pending: true });
    assert_eq!(s.core.parent_link_failures(), 0);
}

#[cfg(feature = "router")]
#[test]
fn a_router_never_takes_its_parent_for_lost() {
    let mut s = end_device(1_000);
    s.core.node.role = Role::Router;
    s.core.ed_timeout.failures = PARENT_RETRIES;
    assert_eq!(s.core.lost_deadline(1_000), None);
    assert!(!s.core.lost_timers(1_000));
    assert_eq!(s.core.state, State::Up);
}

#[test]
fn the_third_failure_is_due_at_once_and_a_rejoin_already_running_is_not() {
    let mut s = end_device(1_000);
    s.core.ed_timeout.failures = PARENT_RETRIES - 1;
    assert_eq!(s.core.lost_deadline(1_000), None);
    assert!(!s.core.lost_timers(1_000));
    s.core.ed_timeout.failures = PARENT_RETRIES;
    assert_eq!(s.core.lost_deadline(1_000), Some(1_000));
    assert_eq!(s.next_deadline(1_000), Some(1_000), "a deadline of the stack, due: a failure counted after the step's look at the parent brings another step at once");
    s.core.rejoin_wait = Some((true, 3_000, 0, 0));
    assert_eq!(s.core.lost_deadline(1_000), None);
    s.core.rejoin_wait = None;
    s.core.searching = Some(11);
    assert_eq!(s.core.lost_deadline(1_000), None);
    s.core.searching = None;
    assert!(s.core.lost_timers(1_000));
    assert_eq!((s.core.state, s.core.bdb.rejoining.map(|r| r.scanned)), (State::Scan, Some(true)), "a scan first, the session counted as scanned");
}

#[test]
fn a_lost_parent_is_forgotten_and_a_lapsed_one_is_asked_first() {
    let mut s = end_device(1_000);
    s.core.nib.parent_info = 0x03;
    s.core.ed_timeout.keepalive_at = Some(2_000);
    s.core.lose_parent(1_000, Seek::Lapsed);
    assert_eq!((s.core.state, s.core.timer, s.core.nib.parent_info, s.core.ed_timeout.keepalive_at), (State::Rejoin, 1_000, 0, None));
    assert_eq!(s.core.bdb.rejoining.map(|r| r.scanned), Some(false), "its parent first, the scan if it does not answer");
}

#[test]
fn a_frame_brings_the_next_session_forward_only_after_the_shortest_wait() {
    let mut s = end_device(100_000);
    let interval = s.core.bdb.config.rejoin_interval_ms;
    let ended = 100_000;
    s.core.state = State::Rejoin;
    s.core.bdb.rejoining = Some(Rejoining { interval: 4 * interval, scanned: false, found: false, trust_center: false });
    s.core.timer = ended + 2 * interval;
    s.core.hal.now = ended + interval - 1;
    s.core.wants_to_send();
    assert_eq!(s.core.timer, ended + 2 * interval, "too soon after the last session");
    s.core.hal.now = ended + interval;
    s.core.rejoin_wait = Some((true, 0, 0, 0));
    s.core.wants_to_send();
    assert_eq!(s.core.timer, ended + 2 * interval, "not while a session waits for an answer");
    s.core.rejoin_wait = None;
    s.core.wants_to_send();
    assert_eq!(s.core.timer, ended + interval, "the next session at once");
    s.core.state = State::Up;
    s.core.timer = 7;
    s.core.wants_to_send();
    assert_eq!(s.core.timer, 7);
}

#[test]
fn frames_are_held_back_only_while_it_rejoins() {
    let mut s = end_device(1_000);
    assert!(!s.core.rejoining());
    s.core.bdb.rejoining = Some(Rejoining { interval: 1, scanned: false, found: false, trust_center: false });
    for (state, held) in [(State::Rejoin, true), (State::Scan, true), (State::Up, false), (State::Down, false)] {
        s.core.state = state;
        assert_eq!(s.core.rejoining(), held, "{state:?}");
    }
}

#[test]
fn an_end_device_leaves_only_for_its_parent_and_in_the_next_step() {
    let mut s = end_device(1_000);
    s.core.nib.parent = 0x4D2E;
    assert_eq!([0x4D2E, 0x0000, 0x1234].map(|from| s.core.obeys_leave_from(from)), [true, false, false]);
    s.core.hal.now = 2_000;
    s.core.leave_after(500, true);
    assert_eq!((s.core.leave_at, s.core.leave_rejoin), (Some(2_000), true));
    s.core.leave_after(100, false);
    assert_eq!((s.core.leave_at, s.core.leave_rejoin), (Some(2_000), false));
}

#[cfg(feature = "router")]
#[test]
fn a_router_leaves_for_anyone_after_its_delay() {
    let mut s = end_device(1_000);
    s.core.node.role = Role::Router;
    s.core.nib.parent = 0x4D2E;
    assert_eq!([0x4D2E, 0x0000, 0x1234].map(|from| s.core.obeys_leave_from(from)), [true, true, true]);
    s.core.hal.now = 2_000;
    s.core.leave_after(500, true);
    assert_eq!((s.core.leave_at, s.core.leave_rejoin), (Some(2_500), true));
}

#[test]
fn an_address_conflict_waits_for_the_parent_to_give_a_new_address() {
    let mut s = end_device(1_000);
    (s.core.nib.parent, s.core.nib.depth, s.core.nib.parent_info) = (0x4D2E, 2, 0x01);
    s.core.lose_parent(1_000, Seek::Conflict);
    assert_eq!(s.core.state, State::Rejoin);
    assert_eq!(s.core.rejoin_wait, Some((true, 1_000 + crate::stack::join::REJOIN_WAIT_MS, 0x4D2E, 1)), "its parent's answer, secured, for 2 s");
    assert_eq!((s.core.searching, s.core.nib.parent_info), (None, 0), "no scan yet");
}
