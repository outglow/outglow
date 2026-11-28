use super::super::address_tests::{Scripted, IDENTITY};
use super::super::timeout::EndDeviceTimeout;
use super::super::{Identity, Stack, State};
use super::{Heard, ParentLink, Record, Upstream, HEARD, RECORD_LEN};
use crate::mac::Role;
extern crate std;
use std::vec::Vec;

const PARENT: u16 = 0x1003;
const PARENT_EXT: u64 = 0x00124B00_0000_1003;
const AWAKE: Role = Role::EndDevice { rx_on_when_idle: true };
const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };

fn end_device(role: Role) -> Stack<Scripted, crate::stack::TestApp> {
    let scripted = Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None };
    let mut s = Stack::new(scripted, Identity { role, ..IDENTITY });
    (s.state, s.nib.short, s.nib.parent) = (State::Up, 0x0042, PARENT);
    s.adopt_parent(PARENT, PARENT_EXT, 200);
    s
}

fn router(i: u16) -> (u16, u64) {
    (0x2B00 + i, 0x00124B00_0000_2B00 + i as u64)
}

fn heard_shorts(s: &Stack<Scripted, crate::stack::TestApp>) -> Vec<u16> {
    s.upstream.heard.iter().flatten().map(|h| h.short).collect()
}

#[test]
fn the_record_holds_the_parent_its_address_its_information_and_both_timeouts_behind_a_version() {
    let r = Record { parent: 0x1234, ext: 0x0102_0304_0506_0708, parent_info: 0x03, wanted: EndDeviceTimeout::Minutes32, agreed: Some(EndDeviceTimeout::Seconds10) };
    let b = r.encode();
    assert_eq!(b.slice(), [1, 0x34, 0x12, 8, 7, 6, 5, 4, 3, 2, 1, 0x03, 5, 0]);
    assert_eq!(b.slice().len(), RECORD_LEN);
    assert_eq!(Record::decode(b.slice()), Some(r));
    let none = Record { agreed: None, ..r };
    assert_eq!(none.encode().slice()[13], 0xFF, "no timeout agreed");
    assert_eq!(Record::decode(none.encode().slice()), Some(none));
    let mut longer = b.slice().to_vec();
    longer.push(0xEE);
    assert_eq!(Record::decode(&longer), Some(r), "what follows the fields is not read");
}

#[test]
fn a_record_of_another_version_too_short_or_with_a_timeout_out_of_the_enumeration_is_none() {
    let good = Record { parent: 1, ext: 2, parent_info: 1, wanted: EndDeviceTimeout::DEFAULT, agreed: Some(EndDeviceTimeout::Minutes16384) }.encode();
    assert!(Record::decode(good.slice()).is_some());
    for version in [0, 2, 0xFF] {
        let mut b = good.slice().to_vec();
        b[0] = version;
        assert_eq!(Record::decode(&b), None, "version {version}");
    }
    assert_eq!(Record::decode(&good.slice()[..RECORD_LEN - 1]), None, "a field missing");
    assert_eq!(Record::decode(&[]), None);
    for (at, value, kept) in [(12, 14, true), (12, 15, false), (13, 14, true), (13, 15, false), (13, 0xFE, false)] {
        let mut b = good.slice().to_vec();
        b[at] = value;
        assert_eq!(Record::decode(&b).is_some(), kept, "octet {at} = {value}");
    }
}

#[test]
fn a_router_heard_takes_the_front_and_the_one_heard_longest_ago_gives_its_place() {
    const { assert!(HEARD >= 2, "the test needs two routers") };
    let mut s = end_device(AWAKE);
    for i in 0..HEARD as u16 {
        let (short, ext) = router(i);
        s.upstream_heard(short, ext, 100, 10 + i as u32, 0);
    }
    let all: Vec<u16> = (0..HEARD as u16).rev().map(|i| router(i).0).collect();
    assert_eq!(heard_shorts(&s), all, "the newest first");
    let (first, first_ext) = router(0);
    s.upstream_heard(first, first_ext, 100, 50, 0);
    assert_eq!(heard_shorts(&s)[0], first, "heard again, first again");
    assert_eq!(s.heard_routers(), HEARD, "no entry twice");
    let (mid, mid_ext) = router(HEARD as u16 - 1);
    s.upstream_heard(mid, mid_ext, 100, 60, 0);
    let order: Vec<u16> = [HEARD as u16 - 1, 0].into_iter().chain((1..HEARD as u16 - 1).rev()).map(|i| router(i).0).collect();
    assert_eq!(heard_shorts(&s), order, "one heard again from the middle moves to the front, the others keep their places and none is lost");
    let (new, new_ext) = router(HEARD as u16);
    s.upstream_heard(new, new_ext, 100, 7, 1);
    assert_eq!(heard_shorts(&s).len(), HEARD);
    assert!(!heard_shorts(&s).contains(&router(1).0), "the one heard longest ago is gone");
    assert_eq!(s.upstream.counter(new_ext), Some((1, 8)), "its counter and key");
    assert_eq!(s.upstream.counter(first_ext), Some((0, 51)));
    assert_eq!(s.upstream.counter(router(1).1), None);
}

#[test]
fn a_sleepy_end_device_and_a_frame_of_its_parent_keep_no_router() {
    let mut s = end_device(SLEEPY);
    s.upstream_heard(router(0).0, router(0).1, 100, 10, 0);
    assert_eq!(s.heard_routers(), 0);
    let mut s = end_device(AWAKE);
    s.upstream_heard(PARENT, PARENT_EXT, 100, 41, 2);
    assert_eq!(s.heard_routers(), 0, "the parent is not a router heard");
    assert_eq!(s.upstream.parent, Some(ParentLink { short: PARENT, ext: PARENT_EXT, lqi: 175, fc_next: 42, fc_seq: 2 }), "a quarter of the new LQI");
    assert_eq!(s.upstream.counter(PARENT_EXT), Some((2, 42)));
}

#[test]
fn the_parent_learns_its_address_from_its_frames() {
    let mut s = end_device(SLEEPY);
    s.adopt_parent(0x7777, 0, 90);
    assert_eq!(s.parent_ieee(), None, "a parent of another address, its IEEE address not known");
    s.nib.parent = 0x7777;
    s.upstream_heard(0x7777, 0xABCD, 90, 0, 0);
    assert_eq!(s.parent_ieee(), Some(0xABCD));
    assert_eq!(s.upstream.short_of(0xABCD), Some(0x7777));
}

#[test]
fn a_parent_adopted_again_keeps_its_counter_and_another_starts_afresh() {
    let mut s = end_device(AWAKE);
    s.upstream_heard(PARENT, PARENT_EXT, 200, 99, 0);
    for ext in [PARENT_EXT, 0] {
        s.adopt_parent(PARENT, ext, 10);
        assert_eq!(s.upstream.parent.map(|p| (p.ext, p.lqi, p.fc_next)), Some((PARENT_EXT, 200, 100)), "{ext:x}");
    }
    s.adopt_parent(PARENT, 0x99, 10);
    assert_eq!(s.upstream.parent, Some(ParentLink { short: PARENT, ext: 0x99, lqi: 10, fc_next: 0, fc_seq: 0 }), "another device at the same address");
    s.adopt_parent(0x5555, 0x99, 20);
    assert_eq!(s.upstream.parent, Some(ParentLink { short: 0x5555, ext: 0x99, lqi: 20, fc_next: 0, fc_seq: 0 }), "another parent");
}

#[test]
fn a_router_heard_that_becomes_the_parent_brings_its_counter_and_leaves_its_place() {
    let mut s = end_device(AWAKE);
    for i in 0..3 {
        s.upstream_heard(router(i).0, router(i).1, 100, 30 + i as u32, 1);
    }
    s.adopt_parent(router(1).0, router(1).1, 120);
    assert_eq!(s.upstream.parent, Some(ParentLink { short: router(1).0, ext: router(1).1, lqi: 120, fc_next: 32, fc_seq: 1 }));
    assert_eq!(heard_shorts(&s), [router(2).0, router(0).0], "the others in their order");
    assert_eq!(s.upstream.heard[2], None, "the place left at the end");
    s.adopt_parent(router(0).0, 0x99, 120);
    assert_eq!(s.upstream.parent.map(|p| (p.ext, p.fc_next)), Some((0x99, 0)), "another device at the address of a router heard");
    assert_eq!(heard_shorts(&s), [router(2).0]);
}

#[test]
fn the_counters_of_a_key_given_up_are_forgotten() {
    let mut s = end_device(AWAKE);
    s.upstream_heard(PARENT, PARENT_EXT, 200, 99, 1);
    s.upstream_heard(router(0).0, router(0).1, 200, 50, 1);
    s.upstream_heard(router(1).0, router(1).1, 200, 60, 2);
    s.upstream.forget_counters(1);
    assert_eq!([PARENT_EXT, router(0).1, router(1).1].map(|e| s.upstream.counter(e)), [Some((1, 0)), Some((1, 0)), Some((2, 61))]);
}

#[test]
fn an_end_device_takes_secured_frames_of_its_parent_and_of_the_parent_it_asked_to_rejoin_and_one_that_listens_of_anyone() {
    let mut s = end_device(SLEEPY);
    assert!(s.takes_secured_from(PARENT));
    assert!(!s.takes_secured_from(0x2B00));
    s.rejoin_wait = Some((true, 2_000, 0x2B00, 1));
    assert!(s.takes_secured_from(0x2B00));
    assert!(!s.takes_secured_from(0x2B01));
    let s = end_device(AWAKE);
    assert!(s.takes_secured_from(0x2B01));
}

#[test]
fn the_addresses_of_the_parent_and_of_the_routers_heard_are_found_both_ways() {
    let mut s = end_device(AWAKE);
    s.upstream.heard[0] = Some(Heard { short: 0x2B00, ext: 0, lqi: 1, fc_next: 1, fc_seq: 0 });
    s.upstream.heard[1] = Some(Heard { short: 0x2B01, ext: 0x2B01, lqi: 1, fc_next: 1, fc_seq: 0 });
    assert_eq!(s.ext_of(PARENT), Some(PARENT_EXT));
    assert_eq!(s.ext_of(0x2B00), None, "an address not known is none");
    assert_eq!(s.ext_of(0x2B01), Some(0x2B01));
    assert_eq!(s.resolve(0x2B01), Some(0x2B01));
    assert_eq!(s.resolve(PARENT_EXT), Some(PARENT));
    assert_eq!(s.upstream.routers().map(|r| r.1).collect::<Vec<_>>(), [PARENT, 0x2B00, 0x2B01]);
    assert_eq!(s.live_neighbors(), 3);
    s.upstream.forget();
    assert_eq!((s.ext_of(PARENT), s.live_neighbors(), s.heard_routers()), (None, 0, 0));
}

#[test]
fn a_new_upstream_has_no_parent_no_router_and_nothing_stored() {
    let u = Upstream::new();
    assert_eq!((u.parent, u.heard.iter().flatten().count(), u.stored), (None, 0, None));
}
