use super::super::address_tests::{Scripted, IDENTITY};
use super::{attribute, k, Attr, Diag, Octets, Src, T_OCTETS, T_U32};
use crate::stack::Stack;
extern crate std;
use std::vec::Vec;

#[test]
fn a_diagnostics_attribute_is_a_number_of_its_type_or_octets() {
    assert_eq!(attribute(false, 0x0100).map(Attr::ty), Some(T_U32));
    assert!(attribute(false, 0x0100).and_then(Attr::number).is_some_and(|(ty, src)| ty == T_U32 && src == Src::Counter(k::MAC_RX_BCAST)));
    assert!(attribute(true, 0x5032) == Some(Attr::Octets(Octets::ExtPan)));
    assert_eq!(attribute(true, 0x5032).map(Attr::ty), Some(T_OCTETS));
    assert!(attribute(true, 0x5032).and_then(Attr::number).is_none());
}

#[test]
fn the_average_retries_of_nothing_sent_is_zero() {
    let mut d = Diag::new(0);
    assert_eq!((d.average_retries(), d.average_retries_x100()), (0, 0));
    d.n[k::APS_SENT] = 4;
    d.n[k::APS_MAC_RETRIES] = 6;
    assert_eq!((d.average_retries(), d.average_retries_x100()), (2, 150));
}

#[test]
fn without_a_noise_measurement_the_next_try_is_a_second_later() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    s.diag.noise_at = 1_000;
    s.diag_noise(1_000);
    assert_eq!(s.diag.noise_at, 2_000);
}

#[test]
fn rssi_falls_in_buckets_split_at_minus_90_80_70_and_60_dbm() {
    let mut d = Diag::new(0);
    for rssi in [-91, -90, -81, -80, -71, -70, -61, -60, 0] {
        d.rssi_add(rssi);
    }
    assert_eq!(d.rssi, [1, 2, 2, 2, 2]);
}

#[test]
fn a_peak_keeps_the_largest_value() {
    let mut d = Diag::new(0);
    d.peak(k::APS_SENT, 5);
    d.peak(k::APS_SENT, 4);
    assert_eq!(d.n[k::APS_SENT], 5);
    d.peak(k::APS_SENT, 6);
    assert_eq!(d.n[k::APS_SENT], 6);
}

#[test]
fn relays_lost_add_up_the_three_causes() {
    let mut d = Diag::new(0);
    d.n[k::RELAY_DROP_QUEUE_FULL] = 1;
    d.n[k::RELAY_DROP_NO_ROUTE] = 20;
    d.n[k::RELAY_DROP_MAC_FAIL] = 300;
    assert_eq!(d.relays_lost(), 321);
}

#[test]
fn the_event_log_round_trips_and_one_with_an_impossible_head_or_length_or_cut_short_is_not_taken() {
    let mut d = Diag::new(0);
    for k in 0..3u16 {
        d.event(1_000 * k as u32, 7, k, 100 + k);
    }
    let mut b = [0u8; super::EVENTS_LEN];
    d.encode_events(&mut b);
    let mut e = Diag::new(0);
    e.decode_events(&b);
    assert!((e.ev_head, e.ev_len, e.events[1].a, e.events[2].b, e.events[2].t) == (d.ev_head, d.ev_len, 1, 102, 2));
    for (at, v, taken) in [(0, super::EVENTS as u8 - 1, true), (0, super::EVENTS as u8, false), (1, super::EVENTS as u8, true), (1, super::EVENTS as u8 + 1, false)] {
        let mut c = b;
        c[at] = v;
        let mut e = Diag::new(0);
        e.decode_events(&c);
        assert_eq!(e.ev_len == c[1] && e.ev_head == c[0], taken, "{at} {v}");
    }
    let mut e = Diag::new(0);
    e.decode_events(&b[..super::EVENTS_LEN - 1]);
    assert_eq!(e.ev_len, 0, "cut short");
}

#[cfg(feature = "parent")]
#[test]
fn a_frame_sent_is_counted_as_unicast_or_broadcast_and_one_not_sent_on_a_busy_channel_is_not() {
    let stack = || Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    let mut s = stack();
    s.neighbors[0].used = true;
    s.neighbors[0].short = 0x1000;
    let h = crate::nwk::Header::new(crate::nwk::FRAME_DATA, 0x1000, 0x0042, 5, 1);
    s.transmit_nwk(0x1000, &h, &[0x00]);
    assert_eq!((s.diag.n[k::MAC_TX_UCAST], s.diag.n[k::MAC_TX_BCAST], s.neighbors[0].tx), (1, 0, 1));
    s.transmit_nwk(crate::mac::BROADCAST, &h, &[0x00]);
    assert_eq!((s.diag.n[k::MAC_TX_UCAST], s.diag.n[k::MAC_TX_BCAST]), (1, 1));
    s.hal.busy = true;
    s.transmit_nwk(0x1000, &h, &[0x00]);
    assert_eq!((s.diag.n[k::MAC_TX_UCAST], s.diag.n[k::CHANNEL_ACCESS_FAILURES], s.neighbors[0].tx), (1, 1, 1));
    let mut s = stack();
    s.state = crate::stack::State::Up;
    s.neighbors[0].used = true;
    s.neighbors[0].short = 0x1000;
    s.parent.children[0].used = true;
    s.parent.children[0].ext = 0x00124B00_0000_1000;
    let mh = crate::mac::Header {
        frame_type: crate::mac::FRAME_CMD,
        security: false,
        pending: false,
        ack_request: false,
        seq: 1,
        dst_pan: 0xFFFF,
        dst: crate::mac::Addr::Short(0xFFFF),
        src_pan: 0xFFFF,
        src: crate::mac::Addr::Ext(0x00124B00_0000_1000),
    };
    s.on_mac_command(&mh, &[crate::mac::CMD_ORPHAN]);
    assert_eq!((s.hal.sent.len(), s.diag.n[k::MAC_TX_UCAST], s.neighbors[0].tx), (1, 1, 0), "to an extended address: no neighbour's");
}

#[test]
fn a_frame_sent_after_attempts_on_a_busy_channel_counts_as_sent() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: true, attempts: 3, bx: None }, IDENTITY);
    let h = crate::nwk::Header::new(crate::nwk::FRAME_DATA, 0x1000, 0x0042, 5, 1);
    s.transmit_nwk(0x1000, &h, &[0x00]);
    assert_eq!((s.diag.n[k::MAC_TX_UCAST], s.diag.n[k::MAC_TX_UCAST_RETRY], s.diag.n[k::CHANNEL_ACCESS_FAILURES]), (1, 2, 1));
}

#[cfg(feature = "router")]
fn with_neighbors() -> Stack<Scripted, crate::stack::TestApp> {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: Some(std::boxed::Box::new(crate::BlackBox::EMPTY)) }, IDENTITY);
    for (i, short) in [0x0000u16, 0x1000, 0x1001, 0x1002, 0x1003, 0x1004].into_iter().enumerate() {
        let n = &mut s.neighbors[i];
        n.used = true;
        n.short = short;
        n.ext = 0x00124B00_0000_0000 + short as u64 + 1;
        n.age = 1;
        n.lqi = 255;
    }
    s
}

#[cfg(feature = "router")]
fn route(s: &mut Stack<Scripted, crate::stack::TestApp>, i: usize, dst: u16, next: u16, status: u8, many_to_one: bool) {
    s.routing.routes[i] = crate::stack::Route { status, dst, next, many_to_one, no_cache: false, record_due: false, at: 0 };
}

#[cfg(feature = "router")]
#[test]
fn the_way_to_the_coordinator_is_the_active_route_the_frames_take_or_else_a_live_neighbour() {
    let mut s = with_neighbors();
    assert_eq!(s.coordinator_route(), (0x0000, s.neighbors[0].link_cost(), false));
    route(&mut s, 0, 0x7777, 0x1002, crate::stack::ROUTE_ACTIVE, false);
    route(&mut s, 1, 0x0000, 0x1003, crate::stack::ROUTE_DISCOVERY, false);
    assert_eq!(s.coordinator_route().0, 0x0000, "a route still being discovered is not taken");
    route(&mut s, 2, 0x0000, 0x1001, crate::stack::ROUTE_ACTIVE, true);
    assert_eq!(s.coordinator_route(), (0x1001, s.neighbors[2].link_cost(), true), "the many-to-one route wins over the coordinator heard directly");
    s.neighbors[2].used = false;
    assert_eq!(s.coordinator_route(), (0x1001, 0, true), "a next hop that is no neighbour has no cost");
    s.routing.routes[2].status = crate::stack::routing::ROUTE_FREE;
    assert_eq!(s.coordinator_route().0, 0x0000);
    s.neighbors[0].age = crate::stack::AGE_LIMIT;
    assert_eq!(s.coordinator_route().0, 0x0000);
    s.neighbors[0].age = crate::stack::AGE_LIMIT + 1;
    assert_eq!(s.coordinator_route(), (0xFFFF, 0, false));
    s.neighbors[0].age = 0;
    s.neighbors[0].used = false;
    assert_eq!(s.coordinator_route(), (0xFFFF, 0, false));
}

#[cfg(all(feature = "router", feature = "blackbox"))]
#[test]
fn a_black_box_row_has_the_coordinators_link_measured_and_the_stale_neighbours() {
    let mut s = with_neighbors();
    s.neighbors[0].attempts = 200;
    s.neighbors[0].delivery = 0xC812;
    s.neighbors[3].confirmed = true;
    s.neighbors[3].age = crate::stack::AGE_LIMIT + 1;
    s.neighbors[4].confirmed = true;
    s.neighbors[4].age = crate::stack::AGE_LIMIT;
    s.neighbors[5].age = crate::stack::AGE_LIMIT + 1;
    s.neighbors[1].confirmed = true;
    s.neighbors[1].age = crate::stack::AGE_LIMIT + 5;
    for now in [1_000, 1_000 + super::blackbox::ROW_MS] {
        s.hal.bx.as_mut().unwrap().row_at = now;
        s.box_timers(now);
    }
    let mut out = [0u8; 64];
    let mut rows = Vec::new();
    for p in 0..super::blackbox::BOX_PAGES as u16 {
        let n = s.hal.bx.as_mut().unwrap().page(p, 1_000, &[(0, 0xFF); crate::stack::NEIGHBORS], &mut out);
        rows.extend_from_slice(&out[..n]);
    }
    let at = super::blackbox::BOX_LEN - super::blackbox::ROWS * super::blackbox::ROW_ENTRY;
    let r = &rows[at..at + super::blackbox::ROW_ENTRY];
    assert!(s.neighbors[0].measured());
    assert_eq!((r[8] & 0x18, r[9], r[10]), (0x08 | 0x10, 0xC8, 2));
}

#[cfg(all(feature = "router", feature = "blackbox"))]
#[test]
fn a_hop_that_is_no_address_is_not_measured_even_by_a_neighbour_listed_under_it() {
    let mut s = with_neighbors();
    s.neighbors[0].used = false;
    s.neighbors[1].short = 0xFFFF;
    s.neighbors[1].attempts = 200;
    s.neighbors[1].delivery = 0xC812;
    for now in [1_000, 1_000 + super::blackbox::ROW_MS] {
        s.hal.bx.as_mut().unwrap().row_at = now;
        s.box_timers(now);
    }
    let mut out = [0u8; 64];
    let mut rows = Vec::new();
    for p in 0..super::blackbox::BOX_PAGES as u16 {
        let n = s.hal.bx.as_mut().unwrap().page(p, 1_000, &[(0, 0xFF); crate::stack::NEIGHBORS], &mut out);
        rows.extend_from_slice(&out[..n]);
    }
    let at = super::blackbox::BOX_LEN - super::blackbox::ROWS * super::blackbox::ROW_ENTRY;
    assert_eq!((rows[at + 8] & 0x08, rows[at + 9]), (0, 0));
}

#[cfg(feature = "parent")]
#[test]
fn a_neighbour_page_lists_its_four_neighbours_and_marks_those_that_are_children() {
    let mut s = with_neighbors();
    s.parent.children[0].used = true;
    s.parent.children[0].joined = true;
    s.parent.children[0].ext = s.neighbors[5].ext;
    s.parent.children[0].capability = 0x8E;
    let mut out = [0u8; 64];
    let n = s.diag_bytes(Octets::NeighborPage(1), &mut out);
    assert_eq!(n, 4 * super::NEIGHBOR_ENTRY);
    let e = |i: usize| &out[i * super::NEIGHBOR_ENTRY..(i + 1) * super::NEIGHBOR_ENTRY];
    assert_eq!((u16::from_le_bytes([e(0)[0], e(0)[1]]), u16::from_le_bytes([e(1)[0], e(1)[1]])), (0x1003, 0x1004));
    assert_eq!((e(0)[5] & 0x08, e(1)[5] & 0x08), (0, 0x08), "the second is a child");
}

#[cfg(feature = "parent")]
#[test]
fn end_devices_counted_are_joined_children_that_are_no_routers() {
    let mut s = with_neighbors();
    for (i, (joined, capability)) in [(true, 0x80u8), (false, 0x80), (true, 0x8E)].into_iter().enumerate() {
        let c = &mut s.parent.children[i];
        c.used = true;
        c.joined = joined;
        c.capability = capability;
    }
    assert_eq!(s.neighbor_counts().end_devices, 1);
}

#[test]
fn the_snapshot_and_the_noise_measurement_of_the_diagnostics_are_deadlines_and_a_copy_in_ram_only_when_the_hal_asks() {
    use super::super::deadline::tests::{announced, earlier_of_two, quiet, Set};
    const TIMERS: [(&str, Set); 2] = [("diagnostics snapshot", |s, at| s.diag.snapshot_at = at), ("noise measurement", |s, at| s.diag.noise_at = at)];
    for (name, set) in TIMERS {
        announced(name, set);
    }
    earlier_of_two(quiet, &TIMERS);
    let mut s = quiet(1_000);
    assert_eq!(s.diag_deadline(1_000), Some(61_000), "no copy in RAM for a HAL without a period");
    s.diag.retained_at = 0;
    assert_eq!(s.diag_deadline(2_500), Some(61_000));
    s.diag.noise_at = 2_000;
    assert_eq!(s.diag_deadline(2_500), Some(2_500));
}

fn as_role(role: crate::mac::Role) -> super::super::deadline::tests::Bulb {
    super::super::deadline::tests::quiet_as(1_000, crate::stack::Identity { role, mains_powered: false, ..IDENTITY }, false)
}

const SLEEPY: crate::mac::Role = crate::mac::Role::EndDevice { rx_on_when_idle: false };

#[cfg(feature = "ota-client")]
#[test]
fn a_sleepy_end_device_stores_its_snapshot_before_an_ota_image_is_activated() {
    for (role, writes) in [(SLEEPY, 1)].into_iter().chain(crate::mac::Role::ROUTER.map(|r| (r, 0))) {
        let mut s = as_role(role);
        (s.ota.state, s.ota.at) = (crate::stack::OtaState::Waiting, 1_000);
        let before = s.diag.n[k::PERSISTENT_WRITES];
        s.core.ota_timers(&s.app, 1_000);
        assert_eq!(s.diag.n[k::PERSISTENT_WRITES] - before, writes, "{role:?}: the device without an hourly snapshot stores it before the new image starts");
    }
}

#[test]
fn a_sleepy_end_device_has_no_deadline_for_an_hourly_snapshot() {
    for (role, woken) in [(SLEEPY, false), (crate::mac::Role::EndDevice { rx_on_when_idle: true }, true)] {
        let mut s = as_role(role);
        s.diag.snapshot_at = 2_000;
        assert_eq!(s.diag_deadline(1_000) == Some(2_000), woken, "{role:?}");
    }
}
