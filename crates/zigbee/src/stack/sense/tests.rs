use super::super::address_tests::{Scripted, IDENTITY};
use super::{A_LINES, A_LINE_SENS, A_OCCUPANCY, OCCUPANCY, SENSE};
use crate::stack::{Identity, Stack};
extern crate std;
use std::vec::Vec;

const SENSING: Identity = Identity { sense: true, ..IDENTITY };

#[test]
fn a_probe_waits_two_to_nine_milliseconds_for_the_radio_to_drain() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 100_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, SENSING);
    s.sense.rate = 5;
    s.sense.started = 0;
    s.sense.next_probe = 100_000;
    s.sense.drained = false;
    s.hal.random = std::vec![3];
    s.sense_probe(100_000);
    assert_eq!(s.sense.next_probe, 100_005);
}

#[test]
fn the_same_light_again_is_no_change() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 100_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, SENSING);
    s.sense_light(true, 100, 300);
    s.sense_light(true, 100, 300);
    assert_eq!(s.sense.light_changes, 0);
    s.sense_light(true, 101, 300);
    assert_eq!(s.sense.light_changes, 1);
}

fn sensing(random: Vec<u32>, busy: bool) -> Stack<Scripted> {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 100_000, sent: Vec::new(), deaf: Vec::new(), busy, attempts: 0, bx: None }, SENSING);
    s.sense.rate = 5;
    s.sense.started = 0;
    s.sense.next_probe = 100_000;
    s.sense.drained = true;
    s.hal.random = random;
    s
}

#[test]
fn a_probe_sent_waits_a_period_less_an_eighth_plus_up_to_a_quarter_and_one_not_sent_tries_again_soon() {
    let mut s = sensing(std::vec![50], false);
    s.sense_probe(100_000);
    assert_eq!(s.sense.next_probe, 100_000 + 200 - 25 + 50);
    let mut s = sensing(std::vec![3], true);
    s.sense_probe(100_000);
    assert_eq!(s.sense.next_probe, 100_005);
}

#[test]
fn the_sensing_clusters_and_long_attributes_are_where_they_belong() {
    let s = sensing(Vec::new(), false);
    assert!(s.sense_cluster(1, OCCUPANCY) && s.sense_cluster(1, SENSE));
    assert!(!s.sense_cluster(2, OCCUPANCY) && !s.sense_cluster(1, 0x0006));
    assert!(s.sense_long(SENSE, A_LINES) && s.sense_long(SENSE, A_LINE_SENS));
    assert!(!s.sense_long(OCCUPANCY, A_LINES) && !s.sense_long(SENSE, A_OCCUPANCY));
    let plain = Stack::new(Scripted { random: Vec::new(), now: 0, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    assert!(!plain.sense_cluster(1, OCCUPANCY) && !plain.sense_long(SENSE, A_LINES));
}

#[test]
fn activity_is_reported_again_as_soon_as_probes_are_switched_back_on_however_long_after() {
    let mut s = sensing(Vec::new(), false);
    s.sense.activity_rate = 1;
    s.sense.next_activity = 100_000;
    s.sense_write(SENSE, super::A_RATE, &[0]);
    let later = 100_000 + 0x8000_0000 + 1_000;
    s.hal.now = later;
    s.sense_write(SENSE, super::A_RATE, &[5]);
    assert_eq!(s.sense.next_activity, later);
}

#[test]
fn a_sensing_stack_wants_every_poll_and_one_that_does_not_sense_has_no_deadline_from_it() {
    use super::super::deadline::tests::{quiet, quiet_as};
    let mut s = quiet_as(1_000, SENSING, false);
    assert_eq!(s.sense_deadline(1_000), None);
    assert_eq!(s.next_deadline(1_000), Some(61_000));
    s.sense.rate = 5;
    assert_eq!(s.sense_deadline(1_000), Some(1_000));
    assert_eq!(s.sense_deadline(1_234), Some(1_234));
    assert_eq!(s.next_deadline(1_234), Some(1_234));
    let mut plain = quiet(1_000);
    plain.sense.rate = 5;
    assert_eq!(plain.sense_deadline(1_000), None);
}

#[test]
fn what_the_last_poll_saw_of_the_radio_queue_is_no_state_of_the_sensing() {
    use super::super::deadline::tests::{dump, quiet};
    let mut s = quiet(1_000);
    let before = dump(&s);
    s.sense.drained = !s.sense.drained;
    assert_eq!(dump(&s), before);
    s.sense.paused = !s.sense.paused;
    assert_ne!(dump(&s), before);
    let changes: [fn(&mut Stack<Scripted>); 12] = [
        |s| s.sense.rate += 1,
        |s| s.sense.started += 1,
        |s| s.sense.next_probe += 1,
        |s| s.sense.seq += 1,
        |s| s.sense.light = Some((true, 1, 2)),
        |s| s.sense.light_changes += 1,
        |s| s.sense.reported += 1,
        |s| s.sense.last_report += 1,
        |s| s.sense.activity_rate += 1,
        |s| s.sense.next_activity += 1,
        |s| s.sense.moving = true,
        |s| s.sense.core.hour += 1,
    ];
    for change in changes {
        let mut s = quiet(1_000);
        change(&mut s);
        assert_ne!(dump(&s), before);
    }
}
