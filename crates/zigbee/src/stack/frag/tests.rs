use super::super::address_tests::{Scripted, IDENTITY};
use crate::stack::Stack;
extern crate std;
use std::vec::Vec;

#[test]
fn a_fragment_acknowledgement_counts_only_from_the_peer_of_the_transfer() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    s.frag.tx.active = true;
    s.frag.tx.a.peer = 0x0000;
    s.frag.tx.a.counter = 5;
    s.frag.tx.len = 200;
    s.on_fragment_ack(0x1234, 5, 0, 1);
    assert_eq!(s.frag.tx.block, 0, "another device");
    s.on_fragment_ack(0x0000, 5, 0, 1);
    assert_eq!(s.frag.tx.block, 1);
}

fn addressing(counter: u8) -> super::Addressing {
    super::Addressing { peer: 0x0000, dst_ep: 1, src_ep: 1, cluster: 0x0000, profile: 0x0104, counter }
}

#[cfg(not(feature = "router"))]
#[test]
fn an_end_device_sends_one_long_answer_at_a_time_and_counts_a_second_as_failed() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    assert_eq!(super::QUEUED, 0, "one buffer to send from, none to wait in");
    s.send_fragmented(addressing(1), &[1; 100], false);
    #[cfg(feature = "diagnostics")]
    let failed = s.diag.n[crate::stack::diag::k::APS_TX_UCAST_FAIL];
    s.send_fragmented(addressing(2), &[2; 100], false);
    #[cfg(feature = "diagnostics")]
    assert_eq!(s.diag.n[crate::stack::diag::k::APS_TX_UCAST_FAIL], failed + 1, "no room for a second");
    s.on_fragment_ack(0x0000, 1, 0, 1);
    s.on_fragment_ack(0x0000, 1, 1, 1);
    assert!(!s.frag.tx.active, "nothing follows the first");
}

#[cfg(feature = "router")]
#[test]
fn a_long_answer_waits_for_the_one_being_sent_and_a_third_is_counted_as_failed() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    #[cfg(feature = "diagnostics")]
    let fail = crate::stack::diag::k::APS_TX_UCAST_FAIL;
    s.send_fragmented(addressing(1), &[1; 100], false);
    s.send_fragmented(addressing(2), &[2; 100], false);
    #[cfg(feature = "diagnostics")]
    assert_eq!(s.diag.n[fail], 0);
    s.send_fragmented(addressing(3), &[3; 100], false);
    #[cfg(feature = "diagnostics")]
    assert_eq!(s.diag.n[fail], 1, "no room for a third");
    assert_eq!((s.frag.tx.a.counter, s.frag.next[0].a.counter), (1, 2));
    s.on_fragment_ack(0x0000, 1, 0, 1);
    s.on_fragment_ack(0x0000, 1, 1, 1);
    assert!(s.frag.tx.active && !s.frag.next[0].active);
    assert_eq!((s.frag.tx.a.counter, s.frag.tx.block), (2, 0), "the second starts when the first is done");
    s.send_fragmented(addressing(4), &[4; 100], false);
    for at in [2_600, 4_200, 5_800, 7_400] {
        s.frag_timers(at);
    }
    #[cfg(feature = "diagnostics")]
    assert_eq!((s.frag.tx.a.counter, s.diag.n[fail]), (4, 2), "the next starts when the second fails");
}

#[test]
fn a_transfer_received_long_ago_does_not_hold_back_a_new_one_from_the_same_peer() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    assert_eq!(s.core.on_fragment(&mut s.app, addressing(9), super::FIRST, 2, &[1; 64]), Some(()));
    s.frag_timers(1_000 + 6_399);
    assert!(s.frag.rx.active, "the transfer is still waited for");
    s.frag_timers(1_000 + 6_400);
    assert!(!s.frag.rx.active && !s.frag.rx.done, "the timers give up an expired transfer");
    s.frag.rx.done = true;
    s.frag_timers(1_000 + 6_400);
    assert!(!s.frag.rx.done, "and forget a finished one");
    s.hal.now = 1_000 + 6_400 + 0x8000_0000;
    assert_eq!(s.core.on_fragment(&mut s.app, addressing(9), super::FIRST, 2, &[2; 64]), Some(()));
    assert!(s.frag.rx.active && s.frag.rx.got == 1, "24.9 days later it is a new transfer");
}

#[test]
fn answers_queued_for_a_network_that_was_left_are_not_sent_in_the_next_one() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    s.state = crate::stack::State::Up;
    s.send_fragmented(addressing(1), &[1; 100], false);
    s.send_fragmented(addressing(2), &[2; 100], false);
    s.core.leave_network(&mut s.app, 1_100);
    s.network_up(5_000);
    let sent = s.hal.sent.len();
    for at in [6_000, 7_600, 9_200, 10_800, 12_400] {
        s.frag_timers(at);
    }
    assert_eq!(s.hal.sent.len(), sent, "an answer for the old network goes out to address 0x0000 of the new one");
}

#[test]
fn a_transfer_coming_in_or_going_out_has_a_deadline_and_none_has_none() {
    use super::super::deadline::tests::{announced, earlier_of_two, quiet, Set};
    const TIMERS: [(&str, Set); 3] = [
        ("fragments still to come", |s, at| (s.frag.rx.active, s.frag.rx.expires) = (true, at)),
        ("fragments all received", |s, at| (s.frag.rx.done, s.frag.rx.expires) = (true, at)),
        ("fragment to send again", |s, at| (s.frag.tx.active, s.frag.tx.len, s.frag.tx.at) = (true, 100, at)),
    ];
    for (name, set) in TIMERS {
        announced(name, set);
    }
    earlier_of_two(quiet, &TIMERS[1..]);
    let mut s = quiet(1_000);
    (s.frag.rx.expires, s.frag.tx.at) = (1_100, 1_200);
    assert_eq!(s.frag_deadline(1_000), None);
    s.frag.tx.active = true;
    assert_eq!(s.frag_deadline(1_000), Some(1_200));
    s.frag.rx.active = true;
    assert_eq!(s.frag_deadline(1_000), Some(1_100));
}
