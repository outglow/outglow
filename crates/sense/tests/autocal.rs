#![forbid(unsafe_code)]
use memcap as _;
mod harness;
mod model;

use harness::{Room, Sender};
use model::*;

const START_S: u8 = 40;
const DAY_MS: u32 = 24 * 3_600_000;

fn burst_dbm(l: &Link) -> f64 {
    NOISE.iter().filter(|n| n.0 == l.a || n.0 == l.b).map(|n| n.3 as f64).fold(-120.0, f64::max)
}

fn day_with_people(l: &Link, sigma: f64, seed: u64) -> Sender {
    let mut ch = Channel::of(l, sigma);
    ch.drift_per_h = DRIFT_DB / 3.2;
    ch.burst_p = 0.01;
    ch.burst_dbm = burst_dbm(l);
    let mut g = Rng(seed ^ 0x5eed);
    let mut t = 7 * 3_600_000u32;
    while t < 23 * 3_600_000 {
        let depth = 6.0 + 8.0 * g.unit();
        ch.crossings.push(Crossing { t0: 1000 + t, t1: 1000 + t + 1500, depth });
        t += 4 * 60_000 + g.below(8 * 60_000) as u32;
    }
    let mut sd = Sender::new(1, ch);
    sd.frames_per_s = FRAMES_PER_S;
    sd
}

fn after_a_day(l: &Link, sigma: f64, seed: u64) -> Room {
    let mut room = Room::new(seed, START_S, 5, vec![day_with_people(l, sigma, seed)]);
    room.core.auto_cal = true;
    room.run(DAY_MS + 60_000);
    room.senders[0].ch.crossings.clear();
    room.clear_log();
    room
}

#[test]
fn a_day_calibrates_every_measured_link_by_its_quietest_hour() {
    for l in links() {
        let room = after_a_day(&l, l.sigma_lo, 300);
        let line = room.core.line[0];
        eprintln!("{}-{} sigma_lo {:.2}: s {START_S} -> {} (anchor noise {})", l.a, l.b, l.sigma_lo, line.s, line.anchor_noise);
        assert!(line.anchor_noise != 0, "{}-{}: calibrated", l.a, l.b);
        assert_eq!(line.anchor_s, line.s);
        assert!(room.core.dirty || line.s != START_S, "{}-{}: to be stored", l.a, l.b);
    }
}

#[test]
fn after_the_day_the_empty_corridor_stays_quiet() {
    for l in links() {
        let mut room = after_a_day(&l, l.sigma_lo, 400);
        let s = room.core.line[0].s;
        room.run(5 * 3_600_000);
        let ons = room.ons().len();
        eprintln!("{}-{} sigma_lo {:.2}: s {s}, {ons} false ON in 5 h", l.a, l.b, l.sigma_lo);
        assert_eq!(ons, 0, "{}-{}: {ons} false ON in 5 h", l.a, l.b);
    }
}

#[test]
fn after_the_day_a_crossing_is_seen() {
    for l in links() {
        let depth = if l.sigma_lo < 1.5 { 8.0 } else { 14.0 };
        let mut room = after_a_day(&l, l.sigma_lo, 500);
        let (mut hit, tries) = (0, 10);
        for _ in 0..tries {
            room.run(20_000);
            let t = room.t;
            room.senders[0].ch.crossings.push(Crossing { t0: t, t1: t + 1500, depth });
            room.clear_log();
            room.run(2500);
            hit += !room.ons().is_empty() as u32;
            room.run(10_000);
        }
        eprintln!("{}-{} sigma_lo {:.2}: s {}, {depth} dB caught {hit} of {tries}", l.a, l.b, l.sigma_lo, room.core.line[0].s);
        assert!(hit * 10 >= tries * 7, "{}-{}: {depth} dB caught {hit} of {tries}", l.a, l.b);
    }
}

#[test]
fn a_line_calibrated_by_hand_keeps_its_sensitivity() {
    let l = links()[0];
    let mut room = Room::new(600, START_S, 5, vec![day_with_people(&l, l.sigma_lo, 600)]);
    room.core.auto_cal = true;
    room.run(5000);
    room.calibrate(60);
    let s = room.core.line[0].s;
    room.run(DAY_MS + 60_000);
    assert_eq!(room.core.line[0].s, s, "the day does not overrule the recording");
}

#[test]
fn the_first_day_starts_when_the_sensing_is_switched_on() {
    let l = links()[0];
    let mut room = Room::new(800, START_S, 5, vec![day_with_people(&l, l.sigma_lo, 800)]);
    room.core.auto_cal = true;
    room.t += 20 * 3_600_000;
    room.core.start(room.t);
    room.run(DAY_MS - 60_000);
    assert_eq!(room.core.line[0].anchor_noise, 0, "not before a full day of sensing");
    room.run(2 * 60_000);
    assert!(room.core.line[0].anchor_noise != 0, "calibrated a day after the switch-on");
    assert!(room.core.dirty, "to be stored");
}

#[test]
fn switching_on_again_keeps_what_the_lines_learnt() {
    let l = links()[0];
    let mut room = Room::new(900, START_S, 5, vec![day_with_people(&l, l.sigma_lo, 900)]);
    room.run(5000);
    room.calibrate(60);
    let line = room.core.line[0];
    assert!(line.anchor_noise != 0);
    room.t += 3_600_000;
    room.core.start(room.t);
    let after = room.core.line[0];
    assert_eq!((after.src, after.s, after.anchor_s, after.anchor_noise), (line.src, line.s, line.anchor_s, line.anchor_noise));
    assert!(!after.on() && room.core.on_mask == 0 && !room.core.cal);
    assert_eq!((room.core.hour, room.core.t_hour), (0, room.t));
}

#[test]
fn without_it_the_first_day_only_sets_the_anchor_noise() {
    let l = links()[0];
    let mut room = Room::new(700, START_S, 5, vec![day_with_people(&l, l.sigma_lo, 700)]);
    room.run(DAY_MS + 60_000);
    assert_eq!(room.core.line[0].s, START_S);
    assert!(room.core.line[0].anchor_noise != 0);
}

fn evicted_into_a_used_line(with_earlier_source: bool) -> u8 {
    const HOUR: u32 = 3_600_000;
    let mut c = sense::Core::new(0, START_S, 5);
    c.auto_cal = true;
    c.start(0);
    let mut k: u32 = 0;
    let mut t: u32 = 0;
    while t <= 24 * HOUR + 1000 {
        for f in 3..12u16 {
            c.frame(t, f, -60, Some(0));
        }
        if with_earlier_source && t < HOUR + 30_000 {
            c.frame(t, 1, -60, Some(0));
        }
        if t >= HOUR + 120_000 {
            let rssi = if k.is_multiple_of(16) { -54 } else { -60 };
            c.frame(t, 2, rssi, Some(0));
            k += 1;
        }
        c.tick(t);
        t += 100;
    }
    c.line.iter().find(|l| l.src == 2).expect("the new source has a line").s
}

#[test]
fn a_line_given_to_a_new_source_mid_day_calibrates_from_that_source_only() {
    let alone = evicted_into_a_used_line(false);
    assert_eq!(evicted_into_a_used_line(true), alone);
}
