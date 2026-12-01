use super::super::address_tests::{Scripted, IDENTITY};
use crate::stack::{Seen, Stack, APS_DUPS};
extern crate std;
use std::vec::Vec;

#[test]
fn a_full_duplicate_table_gives_up_the_first_of_the_entries_that_end_soonest() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    for (i, e) in s.aps_dups.iter_mut().enumerate() {
        *e = Seen { used: true, src: 0x2000 + i as u16, seq: 1, expires: 5_000 };
    }
    assert!(!s.aps_duplicate(0x3000, 9));
    assert!(s.aps_duplicate(0x2000 + APS_DUPS as u16 - 1, 1), "the last of them kept");
    assert!(!s.aps_duplicate(0x2000, 1), "the first given up");
}

fn stack() -> Stack<Scripted, crate::stack::TestApp> {
    Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY)
}

#[test]
fn a_frame_is_forgotten_when_it_expires_even_before_the_timers_run() {
    for (after, duplicate) in [(6_399, true), (6_400, false)] {
        let mut s = stack();
        assert!(!s.aps_duplicate(0x0000, 7));
        s.hal.now = 1_000 + after;
        assert_eq!(s.aps_duplicate(0x0000, 7), duplicate, "{after} ms later");
    }
}

#[test]
fn a_duplicate_renews_the_window_from_the_last_copy() {
    let mut s = stack();
    assert!(!s.aps_duplicate(0x0000, 7));
    for copy in 1..4 {
        s.hal.now = 1_000 + copy * 6_399;
        assert!(s.aps_duplicate(0x0000, 7), "copy {copy}, 6399 ms after the one before");
    }
    s.hal.now = 1_000 + 3 * 6_399 + 6_400;
    assert!(!s.aps_duplicate(0x0000, 7), "6400 ms after the last copy it is new");
}

#[test]
fn a_router_remembers_a_frame_for_6400_ms_and_a_sleeping_end_device_for_the_retries_and_the_persistence() {
    use crate::mac::Role;
    assert_eq!(super::SLEEPY_DUPLICATE_MS, 3 * 1_600 + 7_680);
    let mut s = stack();
    assert_eq!(s.duplicate_ms(), 6_400, "a router");
    s.node.role = Role::EndDevice { rx_on_when_idle: false };
    s.state = crate::stack::State::Up;
    let sleepy = if cfg!(feature = "sleepy") { super::SLEEPY_DUPLICATE_MS } else { 6_400 };
    assert_eq!(s.duplicate_ms(), sleepy, "a sleeping end device on the network");
    s.state = crate::stack::State::Down;
    assert_eq!(s.duplicate_ms(), 6_400, "off the network");
    s.node.role = Role::EndDevice { rx_on_when_idle: true };
    s.state = crate::stack::State::Up;
    assert_eq!(s.duplicate_ms(), 6_400, "an end device that listens");
}

#[test]
fn a_frame_remembered_long_ago_does_not_make_a_new_one_with_the_same_counter_a_duplicate() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    assert!(!s.aps_duplicate(0x0000, 7));
    s.net_timers(1_000 + 6_399);
    assert!(s.aps_dups.iter().any(|e| e.used), "the timers keep a frame still remembered");
    s.net_timers(1_000 + 6_400);
    assert!(s.aps_dups.iter().all(|e| !e.used), "the timers forget an expired frame");
    s.hal.now = 1_000 + 6_400 + 0x8000_0000;
    assert!(!s.aps_duplicate(0x0000, 7), "24.9 days later it is a new frame");
}

#[cfg(feature = "sleepy")]
#[test]
fn a_copy_arriving_just_inside_the_window_is_a_duplicate_and_just_outside_is_new() {
    for (after, duplicate) in [(super::SLEEPY_DUPLICATE_MS - 1, true), (super::SLEEPY_DUPLICATE_MS, false)] {
        let mut s = stack();
        s.node.role = crate::mac::Role::EndDevice { rx_on_when_idle: false };
        s.state = crate::stack::State::Up;
        assert!(!s.aps_duplicate(0x0000, 7));
        s.hal.now = 1_000 + after;
        assert_eq!(s.aps_duplicate(0x0000, 7), duplicate, "a sleeping end device, {after} ms later");
    }
}
