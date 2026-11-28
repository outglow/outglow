use crate::sim::airtime::{self, Activity};
use crate::sleep_loop::Rig;
use zigbee::mac;
use zigbee::stack::{PollRate, State};

const DRIVER: &str = include_str!("../../bulb-tc32/src/radio.rs");
const POLL_MS: u32 = 7_500;
const DAY_MS: u32 = 24 * 3_600_000;
const STEPS_A_DAY: u32 = 50_000;
const DATA_REQUEST_PSDU: usize = 12;
const RECEIVE_WINDOW_MS: u64 = 50;
const BASIC: u16 = 0x0000;

fn activity(rig: &Rig) -> Activity {
    let air = rig.net.air.borrow();
    air.ports[rig.port].activity(air.now)
}

fn sent_since(rig: &Rig, from: usize) -> Vec<(u32, Vec<u8>)> {
    rig.net.air.borrow().log[from..].iter().filter(|e| e.1 == rig.port).map(|e| (e.0, e.2.clone())).collect()
}

fn is_poll(f: &[u8]) -> bool {
    mac::Header::parse(f).is_some_and(|(h, off)| h.frame_type == mac::FRAME_CMD && f.get(off) == Some(&mac::CMD_DATA_REQ))
}

fn log_len(rig: &Rig) -> usize {
    rig.net.air.borrow().log.len()
}

fn polling(rig: &mut Rig) {
    rig.stack.set_poll(PollRate { long_ms: POLL_MS, short_ms: 500 });
    for _ in 0..3 {
        rig.turn();
    }
}

#[test]
fn the_constants_of_the_air_time_are_those_of_the_radio_driver() {
    for (name, value) in airtime::DRIVER {
        let line = DRIVER.lines().find(|l| l.trim_start().starts_with(&format!("const {name}: "))).unwrap_or_else(|| panic!("{name} not in the driver"));
        let theirs: u64 = line.rsplit('=').next().unwrap().trim().trim_end_matches(';').parse().unwrap();
        assert_eq!(theirs, *value, "{name}");
    }
    assert_eq!(airtime::frame_us(DATA_REQUEST_PSDU - airtime::FCS), 18 * 32, "12 octets of PSDU and 6 of PHY header, 32 us each");
}

#[cfg(feature = "sleepy")]
#[test]
fn a_poll_without_data_costs_the_air_time_of_its_data_request_and_one_wake() {
    let mut rig = Rig::joined();
    polling(&mut rig);
    for _ in 0..10 {
        let (before, from) = (activity(&rig), log_len(&rig));
        rig.turn();
        let d = activity(&rig).since(&before);
        let sent = sent_since(&rig, from);
        if sent.len() != 1 || !is_poll(&sent[0].1) {
            continue;
        }
        let attempts = rig.net.air.borrow().ports[rig.port].last_attempts as u64;
        assert_eq!(d.tx_us, 18 * 32 * attempts, "(12 + 6) x 32 us per attempt");
        assert_eq!((d.frames, d.wakes.total(), d.wakes.timer), (1, 1, 1), "one frame, one wake by the timer");
        assert!(d.rx_us <= RECEIVE_WINDOW_MS * 1000, "the receiver on at most for the window: {} us", d.rx_us);
        assert_eq!(d.cpu_polls, 0, "the loop's steps are counted by the node, not here");
        return;
    }
    panic!("no wake with a poll alone");
}

#[cfg(feature = "sleepy")]
#[test]
fn a_poll_that_brings_a_frame_keeps_the_receiver_on_until_it_is_received() {
    let mut rig = Rig::joined();
    polling(&mut rig);
    let short = rig.stack.short_address();
    rig.net.coord.zcl_ep(short, 1, BASIC, 0x00, 0x00, &[0x00, 0x00]);
    let (before, from) = (activity(&rig), log_len(&rig));
    let mut answered = false;
    for _ in 0..5 {
        rig.turn();
        if rig.net.coord.last_zcl_ep(short, 1, BASIC, 0x01).is_some() {
            answered = true;
            break;
        }
    }
    assert!(answered, "the read answered");
    let d = activity(&rig).since(&before);
    let air = rig.net.air.borrow();
    let poll = air.log[from..].iter().position(|e| e.1 == rig.port && is_poll(&e.2)).map(|i| from + i).expect("a poll");
    assert!(air.acks.iter().any(|a| a.after == poll && a.frame_pending), "acknowledged with the frame pending bit");
    let came = air.log[poll..].iter().find(|e| e.1 != rig.port).map(|e| e.0).unwrap();
    assert!(d.rx_us >= (came - air.log[poll].0) as u64 * 1000, "the receiver on from the poll to the frame");
    assert!(d.rx_us > 0 || came == air.log[poll].0, "{d:?}");
    assert!(air.ports[rig.port].listening(air.now).switched_on > 0);
}

#[cfg(feature = "sleepy")]
#[test]
fn a_broadcast_sent_while_the_node_sleeps_is_missed_not_received() {
    let mut rig = Rig::joined();
    polling(&mut rig);
    let before = activity(&rig);
    assert!(!rig.net.air.borrow().ports[rig.port].rx_on, "asleep between polls");
    rig.net.coord.zcl_ep(0xFFFF, 1, BASIC, 0x00, 0x00, &[0x00, 0x00]);
    let air = rig.net.air.borrow();
    assert_eq!(activity_of(&air, rig.port).since(&before).missed, 1, "the frame is missed");
    assert!(air.ports[rig.port].queue.is_empty(), "and never reaches receive");
}

fn activity_of(air: &crate::sim::Air, port: usize) -> Activity {
    air.ports[port].activity(air.now)
}

#[cfg(feature = "sleepy")]
#[test]
fn a_day_of_a_sensor_is_fewer_than_fifty_thousand_steps_and_no_wake_without_a_reason() {
    let mut rig = Rig::joined();
    polling(&mut rig);
    let (since, ticks, before) = (rig.now(), rig.stack.app().ticks, activity(&rig));
    let mut empty = 0u64;
    while rig.now().wrapping_sub(since) < DAY_MS {
        let mut was = String::new();
        rig.stack.dump_state(&mut was).unwrap();
        let (frames, writes) = (log_len(&rig), activity(&rig).nv_writes);
        rig.turn();
        let mut is = String::new();
        rig.stack.dump_state(&mut is).unwrap();
        empty += (was == is && frames == log_len(&rig) && writes == activity(&rig).nv_writes) as u64;
    }
    rig.net.air.borrow_mut().ports[rig.port].activity.empty_polls += empty;
    let d = activity(&rig).since(&before);
    let steps = rig.stack.app().ticks - ticks;
    assert!(steps < STEPS_A_DAY, "{steps} steps in a day, a poll every 7.5 s and a report every 5 minutes");
    assert!(d.wakes.total() >= DAY_MS / POLL_MS, "a wake for every poll at least: {:?}", d.wakes);
    assert_eq!(d.wakes.total(), d.wakes.timer, "every wake by the timer");
    assert_eq!(d.empty_polls, 0, "every wake has something to do");
    assert_eq!(rig.stack.state(), State::Up);
    eprintln!("a sensor's day: {steps} steps, {:?}", d);
}
