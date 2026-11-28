use super::super::address_tests::{Scripted, IDENTITY};
use super::super::deadline::tests::{quiet, quiet_as, Bulb, STARTS, WORK};
use super::{deep_sleep_from_ms, depth, run, run_once, Idle};
use crate::hal::{Depth, Sleep, Wake};
use crate::mac::Role;
use crate::stack::{Identity, State, MAX_SLEEP_MS};
extern crate std;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::vec::Vec;

const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };
const AWAKE: Role = Role::EndDevice { rx_on_when_idle: true };
const STOP: Wake = Wake::Input(0xFF);

std::thread_local! {
    static SLEPT: RefCell<Vec<(u32, Option<u32>, Depth)>> = const { RefCell::new(Vec::new()) };
    static WAKES: RefCell<VecDeque<Wake>> = const { RefCell::new(VecDeque::new()) };
}

impl Sleep for Scripted {
    fn sleep(&mut self, until: Option<u32>, depth: Depth) -> Wake {
        SLEPT.with_borrow_mut(|s| s.push((self.now, until, depth)));
        let why = WAKES.with_borrow_mut(|w| w.pop_front()).unwrap_or(Wake::Timer);
        assert_ne!(why, STOP, "stopped");
        if let (Wake::Timer, Some(at)) = (why, until) {
            self.now = at;
        }
        why
    }
}

fn slept() -> Vec<(u32, Option<u32>, Depth)> {
    SLEPT.take()
}

fn sleepy(now: u32) -> Bulb {
    quiet_as(now, Identity { role: SLEEPY, mains_powered: false, ..IDENTITY }, false)
}

fn off_the_network(s: &mut Bulb) {
    s.state = State::Down;
    s.bdb.rounds = None;
}

#[test]
fn a_stack_with_work_waiting_is_busy() {
    for (name, set) in WORK {
        let mut s = quiet(1_000);
        set(&mut s);
        assert_eq!(s.idle(), Idle::Busy, "{name}");
    }
    let mut s = quiet(1_000);
    s.rx_drained = false;
    assert_eq!(s.idle(), Idle::Busy, "frames left in the queue of the HAL");
    s.rx_drained = true;
    assert_ne!(s.idle(), Idle::Busy);
}

#[test]
fn an_idle_stack_waits_for_its_next_deadline() {
    for now in STARTS {
        let mut s = quiet(now);
        s.announce_at = Some(now.wrapping_add(100_000));
        let at = s.next_deadline(now).unwrap();
        assert_ne!(at, now);
        assert_eq!(s.idle(), Idle::Until(at), "from {now}");
        s.hal.now = at.wrapping_sub(1);
        assert_eq!(s.idle(), Idle::Until(at), "from {now}, just before it");
        s.hal.now = at;
        assert_eq!(s.idle(), Idle::Busy, "from {now}, when it comes: work now, not a sleep of no length");
        s.hal.now = at.wrapping_add(10);
        assert_eq!(s.idle(), Idle::Busy, "from {now}, after it");
    }
}

#[test]
fn a_deadline_beyond_the_bound_is_waited_for_up_to_the_bound() {
    for now in STARTS {
        let mut s = quiet(now);
        (s.state, s.timer) = (State::Scan, now.wrapping_add(MAX_SLEEP_MS + 5));
        assert_eq!(s.idle(), Idle::Until(now.wrapping_add(MAX_SLEEP_MS)), "from {now}");
        s.timer = now.wrapping_add(MAX_SLEEP_MS);
        assert_eq!(s.idle(), Idle::Until(now.wrapping_add(MAX_SLEEP_MS)), "from {now}, at the bound");
        s.timer = now.wrapping_add(MAX_SLEEP_MS - 1);
        assert_eq!(s.idle(), Idle::Until(now.wrapping_add(MAX_SLEEP_MS - 1)), "from {now}, within it");
    }
}

#[test]
fn off_a_network_with_nothing_planned_the_stack_waits_for_ever() {
    let mut s = quiet(1_000);
    off_the_network(&mut s);
    assert_eq!(s.idle(), Idle::Forever);
    s.app.level_until = Some(3_000);
    assert_eq!(s.idle(), Idle::Until(3_000), "the application's deadline");
    s.app.level_until = None;
    s.bdb.rounds = Some(1);
    s.timer = 4_000;
    assert_eq!(s.idle(), Idle::Until(4_000), "the next round of steering");
    s.bdb.rounds = None;
    s.app.cmds[0] = Some(bulb_core::command::Command::On);
    assert_eq!(s.idle(), Idle::Busy, "work comes first");
}

#[test]
fn only_a_sleepy_end_device_sleeps_deep() {
    assert!(Role::ROUTER.into_iter().all(|router| deep_sleep_from_ms(router).is_none()));
    assert_eq!(deep_sleep_from_ms(AWAKE), None);
    assert_eq!(deep_sleep_from_ms(SLEEPY), Some(100));
    for now in [5_000, u32::MAX - 10] {
        for role in Role::ROUTER.into_iter().chain([AWAKE]) {
            for idle in [Idle::Busy, Idle::Until(now), Idle::Until(now.wrapping_add(1 << 29)), Idle::Forever] {
                assert_eq!(depth(role, idle, now), Depth::Light, "{role:?} {idle:?}");
            }
        }
        assert_eq!(depth(SLEEPY, Idle::Until(now), now), Depth::Light);
        assert_eq!(depth(SLEEPY, Idle::Until(now.wrapping_add(99)), now), Depth::Light, "just short of the threshold");
        assert_eq!(depth(SLEEPY, Idle::Until(now.wrapping_add(100)), now), Depth::Deep, "at the threshold");
        assert_eq!(depth(SLEEPY, Idle::Until(now.wrapping_add(MAX_SLEEP_MS)), now), Depth::Deep);
        assert_eq!(depth(SLEEPY, Idle::Forever, now), Depth::Deep);
        assert_eq!(depth(SLEEPY, Idle::Busy, now), Depth::Light);
    }
}

#[test]
fn a_turn_of_the_loop_sleeps_until_the_deadline_and_wakes_there() {
    for now in STARTS {
        let mut s = sleepy(now);
        s.announce_at = Some(now.wrapping_add(5_000));
        let at = s.next_deadline(now).unwrap();
        slept();
        assert_eq!(run_once(&mut s), Wake::Timer);
        assert_eq!(slept(), [(now, Some(at), Depth::Deep)], "from {now}");
        assert_eq!(s.hal.now, at);
    }
}

#[test]
fn the_loop_works_before_it_sleeps() {
    for (name, set) in WORK.into_iter().filter(|(name, _)| *name != "queued command") {
        let mut s = sleepy(1_000);
        set(&mut s);
        assert_eq!(s.idle(), Idle::Busy, "{name}");
        slept();
        run_once(&mut s);
        assert!(!s.wants_poll(), "{name}: done before the sleep");
        assert_eq!(slept().len(), 1, "{name}");
    }
}

#[test]
fn the_depth_of_a_sleep_follows_the_role_and_the_join() {
    let mut s = quiet(1_000);
    slept();
    run_once(&mut s);
    assert_eq!(slept()[0].2, Depth::Light, "a router");
    let mut s = sleepy(1_000);
    off_the_network(&mut s);
    run_once(&mut s);
    assert_eq!(slept(), [(1_000, None, Depth::Deep)], "a sleepy end device with nothing to do");
    for state in [State::Scan, State::AssocPoll, State::AssocWait, State::WaitKey] {
        let mut s = sleepy(1_000);
        (s.state, s.timer) = (state, 5_000);
        run_once(&mut s);
        let polls_for_the_key = cfg!(feature = "sleepy") && state == State::WaitKey;
        let until = if polls_for_the_key { 1_000 + crate::stack::PollRate::DEFAULT.short_ms } else { 5_000 };
        assert_eq!(slept(), [(1_000, Some(until), Depth::Light)], "{state:?}: listening while it joins, and polling fast for the network key");
    }
}

#[test]
fn a_sleepy_end_device_listens_while_it_waits_for_a_rejoin_response_unless_it_polls_for_it() {
    for waiting in [true, false] {
        let mut s = sleepy(1_000);
        (s.state, s.timer) = (State::Rejoin, 5_000);
        s.rejoin_wait = waiting.then_some((true, 5_000, 0x0000, 0));
        slept();
        run_once(&mut s);
        let listens = waiting && !cfg!(feature = "sleepy");
        assert_eq!(slept()[0].2 == Depth::Light, listens, "waiting for the answer: {waiting}; without the feature sleepy the receiver stays on for it, with it the device polls");
    }
}

#[test]
fn a_wake_before_the_deadline_is_returned_as_it_came() {
    let mut s = sleepy(1_000);
    WAKES.with_borrow_mut(|w| w.extend([Wake::Input(3), Wake::Radio, Wake::Other]));
    assert_eq!(run_once(&mut s), Wake::Input(3));
    assert_eq!(run_once(&mut s), Wake::Radio);
    assert_eq!(run_once(&mut s), Wake::Other);
    assert_eq!(s.hal.now, 1_000);
    assert_eq!(slept().len(), 3);
}

#[test]
fn the_main_loop_turns_until_the_platform_stops_it() {
    let mut s = sleepy(1_000);
    slept();
    WAKES.with_borrow_mut(|w| w.extend([Wake::Timer, Wake::Input(1), Wake::Timer, STOP]));
    let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&mut s)));
    assert!(stopped.is_err());
    assert_eq!(slept().len(), 4);
}
