use super::super::address_tests::{Scripted, IDENTITY};
use super::Candidate;
use crate::mac::Beacon;
use crate::stack::Stack;
extern crate std;
use std::vec::Vec;

fn stack() -> Stack<Scripted, crate::stack::TestApp> {
    Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY)
}

fn candidate(short: u16, lqi: u8, router_capacity: bool, depth: u8) -> Candidate {
    Candidate {
        channel: 11,
        lqi,
        beacon: Beacon {
            pan: 0x1A62,
            short,
            permit_join: true,
            pan_coordinator: false,
            stack_profile: 2,
            protocol_version: 2,
            router_capacity,
            end_device_capacity: true,
            depth,
            ext_pan: 1,
            update_id: 0,
        },
    }
}

fn order(s: &Stack<Scripted, crate::stack::TestApp>) -> Vec<u16> {
    s.scan_found.iter().flatten().map(|c| c.beacon.short).collect()
}

const AWAKE: crate::mac::Role = crate::mac::Role::EndDevice { rx_on_when_idle: true };

fn end_device() -> Stack<Scripted, crate::stack::TestApp> {
    let scripted = Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None };
    Stack::new(scripted, crate::stack::Identity { role: AWAKE, mains_powered: true, ..IDENTITY })
}

#[cfg(feature = "router")]
fn with_room(short: u16, lqi: u8, router_capacity: bool, end_device_capacity: bool) -> Candidate {
    let mut c = candidate(short, lqi, router_capacity, 1);
    c.beacon.end_device_capacity = end_device_capacity;
    c
}

#[cfg(feature = "router")]
#[test]
fn an_end_device_ranks_candidates_by_their_room_for_end_devices_and_a_router_by_their_room_for_routers() {
    let mut s = end_device();
    s.candidate_add(with_room(1, 250, true, false));
    s.candidate_add(with_room(2, 120, false, true));
    s.candidate_add(with_room(3, 200, true, true));
    assert_eq!(order(&s), [3, 2, 1]);
    let mut s = stack();
    s.candidate_add(with_room(1, 250, false, true));
    s.candidate_add(with_room(2, 120, true, false));
    s.candidate_add(with_room(3, 200, true, true));
    assert_eq!(order(&s), [3, 2, 1]);
}

#[cfg(feature = "router")]
#[test]
fn a_scan_of_an_end_device_takes_only_beacons_with_room_for_end_devices_and_one_of_a_router_only_those_with_room_for_routers() {
    for (router_capacity, end_device_capacity) in [(false, false), (true, false), (false, true), (true, true)] {
        let c = with_room(1, 200, router_capacity, end_device_capacity);
        let mut f = crate::util::Buf::new();
        c.beacon.write(1, &mut f);
        let (h, off) = crate::mac::Header::parse(f.as_slice()).unwrap();
        for (mut s, taken) in [(end_device(), end_device_capacity), (stack(), router_capacity)] {
            s.state = crate::stack::State::Scan;
            s.on_beacon(&h, &f.as_slice()[off..], 200);
            assert_eq!(s.scan_found[0].is_some(), taken, "{:?} {router_capacity} {end_device_capacity}", s.role());
        }
    }
}

#[cfg(feature = "router")]
#[test]
fn candidates_are_ranked_by_room_for_routers_and_a_good_link_then_by_link_quality() {
    let mut s = stack();
    s.candidate_add(candidate(1, 200, false, 1));
    s.candidate_add(candidate(2, 100, true, 1));
    s.candidate_add(candidate(3, 60, true, 1));
    s.candidate_add(candidate(4, 160, true, 1));
    assert_eq!(order(&s), [4, 2, 1, 3], "a link of cost 3 at most and room first, then the LQI");
    s.candidate_add(candidate(5, 250, false, 1));
    assert_eq!(order(&s), [4, 2, 5, 1], "four are kept");
    s.candidate_add(candidate(3, 90, true, 1));
    assert_eq!(order(&s), [4, 2, 3, 5], "heard again, better: moved up");
    s.candidate_add(candidate(4, 120, true, 1));
    assert_eq!(order(&s), [4, 2, 3, 5], "heard again, worse: kept as it was");
    assert_eq!(s.scan_found[0].unwrap().lqi, 160);
}

#[cfg(feature = "router")]
#[test]
fn for_a_rejoin_the_shallowest_router_comes_first() {
    let mut s = stack();
    s.rejoin = Some(true);
    s.candidate_add(candidate(1, 250, true, 4));
    s.candidate_add(candidate(2, 120, true, 1));
    s.candidate_add(candidate(3, 200, true, 1));
    s.candidate_add(candidate(4, 250, false, 0));
    assert_eq!(order(&s), [3, 2, 1, 4]);
    let mut other = candidate(3, 200, true, 1);
    other.channel = 15;
    s.candidate_add(other);
    assert_eq!(order(&s), [3, 3, 2, 1], "the same router on another channel is another candidate");
    assert_eq!(s.candidate_take().map(|c| c.channel), Some(11));
    assert_eq!(order(&s), [3, 2, 1]);
}

fn header(src: crate::mac::Addr, dst: crate::mac::Addr) -> crate::mac::Header {
    crate::mac::Header { frame_type: crate::mac::FRAME_CMD, security: false, pending: false, ack_request: false, seq: 1, dst_pan: 0x1A62, dst, src_pan: 0x1A62, src }
}

#[test]
fn a_bulb_that_is_not_up_answers_no_mac_command() {
    use crate::mac::Addr;
    let mut s = stack();
    s.nib.short = 0x1234;
    s.nib.pan = 0x1A62;
    let me = Addr::Short(0x1234);
    s.on_mac_command(&header(Addr::Ext(7), me), &[crate::mac::CMD_ASSOC_REQ, 0x80]);
    s.on_mac_command(&header(Addr::Short(0x0A00), me), &[crate::mac::CMD_DATA_REQ]);
    s.on_mac_command(&header(Addr::Ext(7), Addr::Short(0xFFFF)), &[crate::mac::CMD_ORPHAN]);
    s.on_mac_command(&header(Addr::None, Addr::Short(0xFFFF)), &[crate::mac::CMD_BEACON_REQ]);
    s.core.on_mac_command(&header(Addr::Ext(9), Addr::Ext(s.core.ext)), &[crate::mac::CMD_ASSOC_RSP, 0x34, 0x12, 0x00]);
    assert!(s.hal.sent.is_empty());
    assert!(s.beacon_at.is_none());
    assert_eq!(s.nib.short, 0x1234, "an association response while not waiting for one is no address");
}

#[cfg(feature = "router")]
fn beacon(permit_join: bool, router_capacity: bool, stack_profile: u8, pan: u16) -> Candidate {
    let mut c = candidate(0x0001, 200, router_capacity, 1);
    c.beacon.permit_join = permit_join;
    c.beacon.stack_profile = stack_profile;
    c.beacon.pan = pan;
    c
}

#[cfg(feature = "router")]
#[test]
fn a_scan_takes_only_beacons_of_zigbee_pro_routers_that_let_it_in() {
    let mut s = stack();
    s.state = crate::stack::State::Scan;
    for (c, taken) in [
        (beacon(true, true, 2, 0x1A62), true),
        (beacon(false, true, 2, 0x1A63), false),
        (beacon(true, false, 2, 0x1A64), false),
        (beacon(true, true, 1, 0x1A65), false),
        (beacon(true, true, 2, 0xFFFF), false),
    ] {
        let mut f = crate::util::Buf::new();
        c.beacon.write(1, &mut f);
        let (h, off) = crate::mac::Header::parse(f.as_slice()).unwrap();
        s.scan_found = [None; super::CANDIDATES];
        s.on_beacon(&h, &f.as_slice()[off..], 200);
        assert_eq!(s.scan_found[0].is_some(), taken, "{:?}", c.beacon);
    }
}

#[cfg(feature = "router")]
fn assoc_rsp(s: &mut Stack<Scripted, crate::stack::TestApp>, src: crate::mac::Addr, short: u16) {
    let h = crate::mac::Header {
        frame_type: crate::mac::FRAME_CMD,
        security: false,
        pending: false,
        ack_request: true,
        seq: 1,
        dst_pan: 0x1A62,
        dst: crate::mac::Addr::Ext(s.ext),
        src_pan: 0x1A62,
        src,
    };
    let a = short.to_le_bytes();
    s.on_mac_command(&h, &[crate::mac::CMD_ASSOC_RSP, a[0], a[1], 0x00]);
}

#[cfg(feature = "router")]
#[test]
fn an_association_starts_the_tables_anew_with_the_parent_as_the_one_confirmed_neighbour() {
    let mut s = stack();
    s.state = crate::stack::State::AssocWait;
    s.nib.parent = 0x0000;
    s.join_lqi = 180;
    s.neighbors[3].used = true;
    s.routing.routes[2].status = crate::stack::ROUTE_ACTIVE;
    s.routing.discoveries[1].used = true;
    s.seen[4].used = true;
    s.aps_dups[2].used = true;
    s.routing.held[1].used = true;
    s.routing.bcast[2].used = true;
    assoc_rsp(&mut s, crate::mac::Addr::Ext(0x00124B00_0000_0001), 0x1234);
    assert_eq!((s.state, s.nib.short), (crate::stack::State::WaitKey, 0x1234));
    let n = s.neighbors[0];
    assert_eq!((n.used, n.short, n.ext, n.lqi, n.age, n.confirmed), (true, 0x0000, 0x00124B00_0000_0001, 180, 0, true));
    assert!(!s.neighbors[3].used && s.routing.routes[2].status == crate::stack::routing::ROUTE_FREE && !s.routing.discoveries[1].used);
    assert!(!s.seen[4].used && !s.aps_dups[2].used && !s.routing.held[1].used && !s.routing.bcast[2].used);
    let mut s = stack();
    s.state = crate::stack::State::AssocWait;
    s.nib.parent = 0x0000;
    assoc_rsp(&mut s, crate::mac::Addr::Short(0x0000), 0x1234);
    assert_eq!(s.neighbors[0].ext, 0, "a parent known only by its short address");
}

use crate::mac::{self, Addr};
use crate::stack::State;

#[cfg(feature = "parent")]
fn mac_cmd(s: &mut Stack<Scripted, crate::stack::TestApp>, dst: Addr, dst_pan: u16, src: Addr, payload: &[u8]) {
    let h = mac::Header { frame_type: mac::FRAME_CMD, security: false, pending: false, ack_request: true, seq: 1, dst_pan, dst, src_pan: dst_pan, src };
    s.on_mac_command(&h, payload);
}

#[test]
fn a_candidate_heard_again_with_a_better_link_moves_up() {
    let mut s = stack();
    s.candidate_add(candidate(1, 120, true, 1));
    s.candidate_add(candidate(2, 150, true, 1));
    s.candidate_add(candidate(1, 200, true, 1));
    assert_eq!(order(&s), [1, 2]);
    assert_eq!(s.scan_found[0].unwrap().lqi, 200);
}

#[test]
fn a_bulb_waiting_for_a_key_outside_a_join_goes_down_when_the_wait_is_over() {
    let mut s = stack();
    s.state = State::WaitKey;
    s.steering = 0;
    s.timer = 1_001;
    s.core.timers(&mut s.app, 1_000);
    assert_eq!(s.state, State::WaitKey);
    s.core.timers(&mut s.app, 1_001);
    assert_eq!(s.state, State::Down);
}

#[test]
fn a_rejoin_response_without_a_rejoin_is_ignored() {
    let mut s = stack();
    s.state = State::Up;
    s.nib.short = 0x0042;
    let h = crate::nwk::Header::new(crate::nwk::FRAME_CMD, 0x0042, 0x0000, 1, 1);
    s.on_rejoin_response(&h, 0x0000, &[crate::nwk::CMD_REJOIN_RESPONSE, 0x34, 0x12, 0x00]);
    assert_eq!(s.nib.short, 0x0042);
}

#[test]
fn beacons_are_taken_only_while_scanning_and_when_searching_only_those_of_the_network() {
    let beacon = |s: &mut Stack<Scripted, crate::stack::TestApp>, ext_pan: u64| {
        let mut c = candidate(1, 200, true, 1).beacon;
        c.ext_pan = ext_pan;
        let mut f = crate::util::Buf::new();
        c.write(7, &mut f);
        let (h, off) = mac::Header::parse(f.as_slice()).unwrap();
        s.on_beacon(&h, &f.as_slice()[off..], 200);
    };
    let mut s = stack();
    s.state = State::Scan;
    beacon(&mut s, 1);
    assert_eq!(order(&s), [1]);
    let mut s = stack();
    s.state = State::AssocPoll;
    beacon(&mut s, 1);
    assert!(order(&s).is_empty(), "not while associating");
    let mut s = stack();
    s.state = State::Scan;
    s.searching = Some(0);
    s.nib.ext_pan = 9;
    s.nib.pan = 0x1A62;
    beacon(&mut s, 1);
    assert!(order(&s).is_empty(), "another network");
    beacon(&mut s, 9);
    assert_eq!(order(&s), [1]);
    let mut s = stack();
    s.state = State::Scan;
    let h = mac::Header { frame_type: mac::FRAME_BEACON, security: false, pending: false, ack_request: false, seq: 1, dst_pan: 0, dst: Addr::None, src_pan: 0x1A62, src: Addr::Short(1) };
    s.on_beacon(&h, &[0x00], 200);
    assert!(order(&s).is_empty(), "not a beacon");
}

#[test]
fn an_end_device_searching_for_its_network_passes_over_a_parent_without_room_for_end_devices() {
    let end_device = crate::mac::Role::EndDevice { rx_on_when_idle: true };
    for (role, room, taken) in [(end_device, false, false), (end_device, true, true)].into_iter().chain(crate::mac::Role::ROUTER.map(|r| (r, false, true))) {
        let mut s = stack();
        s.node.role = role;
        (s.state, s.searching, s.nib.ext_pan, s.nib.pan) = (State::Scan, Some(0), 9, 0x1A62);
        let mut c = candidate(1, 200, true, 1).beacon;
        (c.ext_pan, c.end_device_capacity) = (9, room);
        let mut f = crate::util::Buf::new();
        c.write(7, &mut f);
        let (h, off) = mac::Header::parse(f.as_slice()).unwrap();
        s.on_beacon(&h, &f.as_slice()[off..], 200);
        assert_eq!(order(&s).len() == 1, taken, "{role:?}, room for end devices: {room}");
    }
}

#[test]
fn an_association_request_that_is_not_sent_moves_on_to_the_next_candidate() {
    let mut s = stack();
    s.state = State::Scan;
    s.scan_found[0] = Some(candidate(0x0001, 200, true, 1));
    s.scan_found[1] = Some(candidate(0x0002, 200, true, 1));
    s.hal.deaf = std::vec![0x0001];
    s.join_next(1_000);
    let to: Vec<u16> = s.hal.sent.iter().map(|f| u16::from_le_bytes([f[5], f[6]])).collect();
    assert_eq!(to, [0x0001, 0x0002]);
    assert_eq!(s.state, State::AssocPoll);
}

#[cfg(feature = "parent")]
#[test]
fn mac_commands_of_a_bulb_that_is_up_answer_only_its_own_address_and_its_children() {
    let mut s = stack();
    s.state = State::Up;
    s.nib.short = 0x0042;
    s.nib.pan = 0x1A62;
    s.parent.allow_children = true;
    s.parent.permit_until = Some(100_000);
    mac_cmd(&mut s, Addr::Short(0x0042), 0x1A62, Addr::Short(0x0005), &[mac::CMD_ASSOC_REQ, 0x8E]);
    mac_cmd(&mut s, Addr::Short(0x0042), 0x1A62, Addr::Ext(0x77), &[mac::CMD_ASSOC_REQ]);
    mac_cmd(&mut s, Addr::Short(0x0043), 0x1A62, Addr::Ext(0x77), &[mac::CMD_ASSOC_REQ, 0x8E]);
    assert!(s.parent.children.iter().all(|c| !c.used));
    mac_cmd(&mut s, Addr::Short(0xFFFF), 0xFFFF, Addr::Short(0x0005), &[mac::CMD_ORPHAN]);
    mac_cmd(&mut s, Addr::Short(0xFFFF), 0xFFFF, Addr::Ext(0x77), &[mac::CMD_ORPHAN]);
    assert!(s.hal.sent.is_empty(), "an orphan that is no child is not realigned");
}

#[test]
fn a_bulb_resumed_with_its_trust_center_key_requested_but_not_confirmed_asks_to_verify_it() {
    for (state, step) in [(0u8, 1u8), (1, 5), (2, 0), (3, 0)] {
        let mut s = stack();
        s.nib.tclk_state = state;
        s.resume(1_000);
        assert_eq!(s.tclk_step, step, "{state}");
    }
}

#[test]
fn outside_a_rejoin_the_depth_of_a_router_does_not_rank_it() {
    let mut s = stack();
    s.candidate_add(candidate(1, 250, true, 4));
    s.candidate_add(candidate(2, 200, true, 1));
    assert_eq!(order(&s), [1, 2]);
}

#[test]
fn a_bulb_that_goes_down_tries_again_after_up_to_two_more_seconds() {
    let mut s = stack();
    s.hal.random = std::vec![1_999];
    s.down(1_000);
    assert_eq!((s.state, s.timer), (State::Down, 1_000 + super::RETRY_MS + 1_999));
}

#[cfg(feature = "parent")]
#[test]
fn association_answers_requests_and_polls_count_only_in_the_state_they_belong_to() {
    let mut s = stack();
    s.state = State::Up;
    s.nib.short = 0x0042;
    s.nib.pan = 0x1A62;
    let me = s.ext;
    mac_cmd(&mut s, Addr::Ext(me), 0x1A62, Addr::Ext(0x00124B00_0000_0001), &[mac::CMD_ASSOC_RSP, 0x34, 0x12, 0x00]);
    assert_eq!((s.state, s.nib.short), (State::Up, 0x0042), "an answer nobody waits for");
    for state in [State::Scan, State::WaitKey] {
        let mut s = stack();
        s.state = state;
        s.nib.short = 0x0042;
        s.nib.pan = 0x1A62;
        s.parent.allow_children = true;
        s.parent.permit_until = Some(100_000);
        mac_cmd(&mut s, Addr::Short(0x0042), 0x1A62, Addr::Ext(0x77), &[mac::CMD_ASSOC_REQ, 0x8E]);
        mac_cmd(&mut s, Addr::Short(0x0042), 0x1A62, Addr::Short(0x1234), &[mac::CMD_DATA_REQ]);
        assert!(s.parent.children.iter().all(|c| !c.used), "{state:?}");
        assert!(s.hal.sent.is_empty(), "{state:?}");
    }
}

#[test]
fn a_network_up_without_a_trust_center_opens_after_a_join_only() {
    for (steering, after) in [(super::STEERING_JOINING, super::STEERING_OPEN_DUE), (0, 0)] {
        let mut s = stack();
        s.nib.tc_ext = crate::stack::NO_TRUST_CENTER;
        s.steering = steering;
        s.network_up(1_000);
        assert_eq!(s.steering, after, "{steering}");
    }
}

#[cfg(feature = "parent")]
#[test]
fn an_association_through_a_router_makes_it_the_neighbour_and_a_request_for_another_address_is_not_taken() {
    let mut s = stack();
    s.state = State::AssocWait;
    s.nib.parent = 0x1234;
    let me = s.ext;
    mac_cmd(&mut s, Addr::Ext(me), 0x1A62, Addr::Ext(0x00124B00_0000_1234), &[mac::CMD_ASSOC_RSP, 0x78, 0x56, 0x00]);
    assert_eq!((s.neighbors[0].short, s.neighbors[0].used), (0x1234, true));
    let mut s = stack();
    s.state = State::Up;
    s.nib.short = 0x0042;
    s.nib.pan = 0x1A62;
    s.parent.allow_children = true;
    s.parent.permit_until = Some(100_000);
    mac_cmd(&mut s, Addr::Short(0x0043), 0x1A62, Addr::Ext(0x77), &[mac::CMD_ASSOC_REQ, 0x8E]);
    mac_cmd(&mut s, Addr::Short(0x0042), 0x1B00, Addr::Ext(0x77), &[mac::CMD_ASSOC_REQ, 0x8E]);
    assert!(s.parent.children.iter().all(|c| !c.used));
    mac_cmd(&mut s, Addr::Short(0x0042), 0x1A62, Addr::Ext(0x77), &[mac::CMD_ASSOC_REQ, 0x8E]);
    assert!(s.parent.children[0].used, "its own address and PAN");
}

#[cfg(feature = "parent")]
#[test]
fn a_resumed_bulb_announces_its_children_only_when_it_has_end_devices() {
    let mut s = stack();
    s.resume(1_000);
    assert_eq!(s.parent.annce_at, None);
    s.parent.children[3].used = true;
    s.parent.children[3].capability = 0x8E;
    s.resume(1_000);
    assert_eq!(s.parent.annce_at, None, "a router child");
    s.parent.children[4].used = true;
    s.parent.children[4].capability = 0x80;
    s.resume(1_000);
    assert!(s.parent.annce_at.is_some());
}

#[test]
fn with_every_channel_scanned_and_no_candidate_the_bulb_goes_down() {
    let mut s = stack();
    s.state = State::Scan;
    s.scan_index = 15;
    s.join_next(1_000);
    assert_eq!(s.state, State::Scan, "one channel left");
    s.scan_index = 16;
    s.join_next(1_000);
    assert_eq!(s.state, State::Down);
}

#[cfg(feature = "parent")]
#[test]
fn a_poll_for_another_address_or_an_orphan_notice_before_the_bulb_is_up_is_not_answered() {
    let mut s = stack();
    s.state = State::Up;
    s.nib.short = 0x0042;
    s.nib.pan = 0x1A62;
    let c = &mut s.parent.children[0];
    (c.used, c.joined, c.short, c.ext) = (true, true, 0x2000, 0x77);
    let e = &mut s.parent.indirect[0];
    (e.used, e.ext, e.addr, e.expires) = (true, false, 0x2000, 50_000);
    mac_cmd(&mut s, Addr::Short(0x0043), 0x1A62, Addr::Short(0x2000), &[mac::CMD_DATA_REQ]);
    assert!(s.hal.sent.is_empty() && s.parent.indirect[0].used, "a poll for another address");
    s.state = State::Scan;
    mac_cmd(&mut s, Addr::Short(0xFFFF), 0xFFFF, Addr::Ext(0x77), &[mac::CMD_ORPHAN]);
    assert!(s.hal.sent.is_empty(), "an orphan notice while scanning");
}

#[test]
fn a_pan_conflict_heard_long_after_the_last_report_is_reported_again() {
    let mut s = stack();
    s.state = crate::stack::State::Up;
    s.nib.pan = 0x1A62;
    s.nib.ext_pan = 9;
    s.nib.short = 0x1234;
    s.manager = 0x0000;
    let beacon = |s: &mut Stack<Scripted, crate::stack::TestApp>| {
        let c = candidate(1, 200, true, 1).beacon;
        let mut f = crate::util::Buf::new();
        c.write(7, &mut f);
        let (h, off) = crate::mac::Header::parse(f.as_slice()).unwrap();
        s.on_beacon(&h, &f.as_slice()[off..], 200);
    };
    let t = s.hal.now;
    beacon(&mut s);
    assert_eq!(s.pan_report_at, Some(t + 60_000), "the first conflict is reported");
    s.net_timers(t + 59_999);
    s.hal.now = t + 59_999;
    beacon(&mut s);
    assert_eq!(s.pan_report_at, Some(t + 60_000), "quiet");
    s.net_timers(t + 60_000);
    assert_eq!(s.pan_report_at, None, "the quiet minute is over");
    s.hal.now = t + 60_000;
    beacon(&mut s);
    assert_eq!(s.pan_report_at, Some(t + 120_000), "after the quiet minute");
    s.net_timers(t + 120_000);
    s.hal.now = t + 120_000 + 0x8000_0000;
    beacon(&mut s);
    assert_eq!(s.pan_report_at, Some(s.hal.now + 60_000), "24.9 days later the conflict is reported again");
}

#[test]
fn a_pan_conflict_reported_just_before_leaving_does_not_quiet_the_next_network() {
    let mut s = stack();
    s.pan_report_at = Some(s.hal.now + 60_000);
    s.core.network_up(s.core.hal.now);
    assert_eq!(s.pan_report_at, None);
}

#[test]
fn when_searching_a_beacon_of_the_network_under_another_pan_is_taken_only_with_a_newer_update_id() {
    for (pan, update_id, taken) in [
        (0x1A62, 5, true),
        (0x1A62, 4, true),
        (0x2B00, 5, false),
        (0x2B00, 4, false),
        (0x2B00, 6, true),
        (0x2B00, 5 + 0x7F, true),
        (0x2B00, 5 + 0x80, false),
    ] {
        let mut s = stack();
        s.state = State::Scan;
        s.searching = Some(11);
        s.nib.ext_pan = 1;
        s.nib.pan = 0x1A62;
        s.nib.update_id = 5;
        let mut c = candidate(1, 200, true, 1).beacon;
        (c.pan, c.update_id) = (pan, update_id);
        let mut f = crate::util::Buf::new();
        c.write(7, &mut f);
        let (h, off) = mac::Header::parse(f.as_slice()).unwrap();
        s.on_beacon(&h, &f.as_slice()[off..], 200);
        assert_eq!(order(&s).len() == 1, taken, "{pan:04x} {update_id}");
    }
}

#[test]
fn asked_to_steer_a_bulb_that_is_down_scans_at_once_and_one_already_scanning_keeps_its_channel_time() {
    let mut s = stack();
    s.bdb.config = crate::stack::Commissioning::ON_REQUEST;
    s.bdb.rounds = None;
    (s.state, s.timer) = (State::Down, 7);
    s.commission(crate::stack::Mode::Steering);
    assert_eq!((s.timer, s.bdb.rounds, s.steering), (1_000, Some(0), 0));
    (s.state, s.timer) = (State::Scan, 1_140);
    s.bdb.rounds = Some(2);
    s.commission(crate::stack::Mode::Steering);
    assert_eq!((s.timer, s.bdb.rounds, s.steering), (1_140, Some(0), 0));
}

#[test]
fn a_round_that_ends_without_a_network_is_counted_once_it_is_down() {
    let mut s = stack();
    s.bdb.config = crate::stack::Commissioning { scan_rounds: core::num::NonZeroU8::new(1), ..crate::stack::Commissioning::ON_REQUEST };
    s.state = State::Scan;
    s.bdb.rounds = Some(1);
    s.scan_index = 16;
    s.join_next(1_000);
    assert_eq!((s.state, s.bdb.rounds, s.bdb.finished), (State::Down, None, Some(crate::stack::CommissioningStatus::NoNetwork)));
    let sent = s.hal.sent.len();
    let Stack { core, app } = &mut s;
    core.timers(app, 60_000);
    assert_eq!((s.state, s.hal.sent.len()), (State::Down, sent), "no round after the last");
}

#[cfg(feature = "parent")]
#[test]
fn an_end_device_that_is_up_answers_no_mac_command_of_a_parent() {
    let mut s = end_device();
    (s.state, s.nib.short, s.nib.pan) = (State::Up, 0x0042, 0x1A62);
    s.parent.permit_until = Some(100_000);
    let c = &mut s.parent.children[0];
    (c.used, c.joined, c.short, c.ext) = (true, true, 0x2000, 0x77);
    mac_cmd(&mut s, Addr::Short(0x0042), 0x1A62, Addr::Ext(0x99), &[mac::CMD_ASSOC_REQ, 0x8E]);
    mac_cmd(&mut s, Addr::Short(0x0042), 0x1A62, Addr::Short(0x5555), &[mac::CMD_DATA_REQ]);
    mac_cmd(&mut s, Addr::Short(0xFFFF), 0xFFFF, Addr::Ext(0x77), &[mac::CMD_ORPHAN]);
    mac_cmd(&mut s, Addr::Short(0xFFFF), 0xFFFF, Addr::None, &[mac::CMD_BEACON_REQ]);
    assert!(s.hal.sent.is_empty());
    assert!(s.beacon_at.is_none() && s.parent.children[1..].iter().all(|c| !c.used));
}

#[cfg(feature = "parent")]
#[test]
fn a_router_that_is_up_answers_each_mac_command_of_a_parent() {
    let up = || {
        let mut s = stack();
        (s.state, s.nib.short, s.nib.pan) = (State::Up, 0x0042, 0x1A62);
        s.parent.permit_until = Some(100_000);
        let c = &mut s.parent.children[0];
        (c.used, c.joined, c.short, c.ext) = (true, true, 0x2000, 0x77);
        s
    };
    let mut s = up();
    mac_cmd(&mut s, Addr::Short(0x0042), 0x1A62, Addr::Ext(0x99), &[mac::CMD_ASSOC_REQ, 0x8E]);
    assert!(s.parent.children[1].used, "an Association Request");
    let mut s = up();
    mac_cmd(&mut s, Addr::Short(0x0042), 0x1A62, Addr::Short(0x5555), &[mac::CMD_DATA_REQ]);
    assert_eq!(s.hal.sent.len(), 1, "a Data Request of a stranger: leave and rejoin");
    let mut s = up();
    mac_cmd(&mut s, Addr::Short(0xFFFF), 0xFFFF, Addr::Ext(0x77), &[mac::CMD_ORPHAN]);
    assert_eq!(s.hal.sent.len(), 1, "an Orphan Notification of a child: realignment");
    let mut s = up();
    mac_cmd(&mut s, Addr::Short(0xFFFF), 0xFFFF, Addr::None, &[mac::CMD_BEACON_REQ]);
    assert!(s.beacon_at.is_some(), "a Beacon Request");
}

#[cfg(feature = "parent")]
#[test]
fn after_its_join_an_end_device_asks_the_network_to_open_but_does_not_open_itself() {
    for (mut s, opens) in [(end_device(), false), (stack(), true)] {
        s.state = State::Up;
        s.open_after_join(1_000);
        assert_eq!(s.parent.permit_until.is_some(), opens, "{:?}", s.role());
        assert_eq!(s.hal.sent.len(), 1, "Mgmt_Permit_Joining_req from {:?}", s.role());
        assert_eq!(s.bdb.status, crate::stack::CommissioningStatus::Success);
    }
}

#[cfg(feature = "parent")]
#[test]
fn a_resumed_end_device_does_not_announce_the_end_devices_in_its_table() {
    for (mut s, announces) in [(end_device(), false), (stack(), true)] {
        s.parent.children[4].used = true;
        s.parent.children[4].capability = 0x80;
        s.resume(1_000);
        assert_eq!(s.parent.annce_at.is_some(), announces, "{:?}", s.role());
    }
}

#[cfg(feature = "router")]
#[test]
fn an_end_device_has_no_deadline_for_link_status_or_the_ageing_of_neighbours() {
    let mut s = end_device();
    s.routing_start(1_000, 1_000);
    assert_eq!(s.routing_deadline(1_000), None);
    let mut s = stack();
    s.routing_start(1_000, 1_000);
    assert!(s.routing_deadline(1_000).is_some());
}

#[cfg(feature = "router")]
#[test]
fn each_role_takes_the_broadcasts_of_its_kind_of_device() {
    use crate::mac::Role;
    let sleepy = Role::EndDevice { rx_on_when_idle: false };
    let table: [(u16, [bool; 3]); 6] = [
        (0xFFFF, [true, true, true]),
        (0xFFFD, [true, true, false]),
        (0xFFFC, [true, false, false]),
        (0xFFFB, [false, false, false]),
        (0xFFFE, [false, false, false]),
        (0xFFF8, [false, false, false]),
    ];
    for (dst, takes) in table {
        for (role, takes) in [Role::Router, AWAKE, sleepy].into_iter().zip(takes) {
            let mut s = stack();
            s.node.role = role;
            assert_eq!(s.takes_broadcast(dst), takes, "{dst:04X} {role:?}");
        }
    }
    let listens = |role| {
        let mut s = stack();
        s.node.role = role;
        s.listens()
    };
    assert_eq!([listens(Role::Router), listens(AWAKE), listens(sleepy)], [true, true, false]);
}

#[test]
fn a_join_a_rejoin_and_leaving_the_network_forget_the_parent_information() {
    let steps: [(&str, fn(&mut Stack<Scripted, crate::stack::TestApp>)); 3] = [
        ("association", |s| s.associate(1_000, &candidate(0x1234, 200, true, 1))),
        ("rejoin", |s| {
            s.scan_found[0] = Some(candidate(0x1234, 200, true, 1));
            s.rejoin_next(1_000, true);
        }),
        ("leave", |s| s.core.leave_network(&mut s.app, 1_000)),
    ];
    for (what, step) in steps {
        let mut s = end_device();
        s.nib.parent_info = 0x03;
        (s.ed_timeout.agreed, s.ed_timeout.wait) = (Some(crate::stack::EndDeviceTimeout::DEFAULT), Some(5_000));
        (s.ed_timeout.keepalive, s.ed_timeout.keepalive_at, s.ed_timeout.kept_until) = (true, Some(6_000), Some(7_000));
        step(&mut s);
        assert_eq!((s.nib.parent_info, s.ed_timeout.agreed, s.ed_timeout.wait), (0, None, None), "{what}");
        assert_eq!((s.ed_timeout.keepalive, s.ed_timeout.keepalive_at, s.ed_timeout.kept_until), (false, None, None), "no keepalive and no local timeout: {what}");
    }
}

#[test]
fn the_install_code_key_is_derived_once_when_the_stack_is_made() {
    let code = [0x83, 0xFE, 0xD3, 0x40, 0x7A, 0x93, 0x97, 0x23, 0xA5, 0xC6, 0x39, 0xB2, 0x69, 0x16, 0xD5, 0x05];
    let scripted = Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None };
    let s = Stack::new(scripted, crate::stack::Identity { role: AWAKE, mains_powered: true, install_code: Some(code), ..IDENTITY });
    assert_eq!(s.install_key, Some(crate::crypto::install_code_key(&code)), "BDB 10.1.2: the hash of the code and its CRC, kept from the start, not made again for each APS command");
    assert_eq!(s.install_key.map(|k| k[0]), Some(0x66), "the key of the example of BDB 10.1.2");
    assert_eq!(end_device().install_key, None, "nothing without a code");
}

#[test]
fn a_network_key_brought_by_a_rejoin_keeps_the_old_one_only_when_it_is_the_next_number() {
    use crate::stack::bdb::Rejoining;
    for (old, new, kept) in [(5u8, 6u8, true), (0xFF, 0x00, true), (5, 7, false), (5, 4, false), (0, 0x80, false)] {
        let mut s = end_device();
        s.core.bdb.rejoining = Some(Rejoining { interval: 1, scanned: false, found: false, trust_center: true });
        (s.core.nib.tc_ext, s.core.nib.key, s.core.nib.key_seq) = (0x00124B00_0000_0001, [0x11; 16], old);
        s.core.take_network_key([0x22; 16], new);
        let n = &s.core.nib;
        assert_eq!((n.key, n.key_seq), ([0x22; 16], new), "{old} to {new}: the new key is current");
        assert_eq!((n.alt_key, n.alt_seq, n.alt_old), ([0x11; 16], old, true), "{old} to {new}: the old one goes to the alternate slot as the previous key");
        assert_eq!(n.alt_valid, kept, "{old} to {new}: R22 4.3.4.1, only a previous key of the number just before the current one is held; after two missed changes or more the old key decrypts nothing");
    }
}
