use super::super::address_tests::{Scripted, IDENTITY};
use super::{Owner, INDIRECT_MS};
use crate::stack::{Stack, INDIRECT};
extern crate std;
use std::vec::Vec;

fn stack() -> Stack<Scripted, crate::stack::TestApp> {
    Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY)
}

fn child(s: &mut Stack<Scripted, crate::stack::TestApp>, i: usize, short: u16, polled_at: u32, poll_ms: u32) {
    let c = &mut s.parent.children[i];
    c.used = true;
    c.joined = true;
    c.short = short;
    c.polled_at = polled_at;
    c.poll_ms = poll_ms;
}

fn put(s: &mut Stack<Scripted, crate::stack::TestApp>, slot: usize, short: u16, expires: u32) {
    let e = &mut s.parent.indirect[slot];
    e.used = true;
    e.ext = false;
    e.addr = short as u64;
    e.expires = expires;
    e.broadcast = false;
}

#[test]
fn a_child_with_its_four_frames_waiting_gives_up_the_one_that_expires_first_the_earliest_placed_of_a_tie() {
    let mut s = stack();
    child(&mut s, 0, 0x0A00, 0, 0);
    for (slot, expires) in [(3, 5_000), (5, 2_000), (7, 2_000), (9, 6_000)] {
        put(&mut s, slot, 0x0A00, expires);
    }
    assert_eq!(s.indirect_slot(Owner::Child(0)), Some(5));
    child(&mut s, 1, 0x0B00, 0, 0);
    assert_eq!(s.indirect_slot(Owner::Child(1)), Some(0), "another child takes a free slot");
}

#[test]
fn a_full_pool_gives_up_the_frame_whose_child_polls_latest_after_it_expires() {
    let mut s = stack();
    child(&mut s, 0, 0x0A00, 1_000, 10_000);
    child(&mut s, 1, 0x0B00, 1_000, 12_000);
    child(&mut s, 2, 0x0C00, 1_000, 100);
    for slot in 0..INDIRECT {
        let owner = [0x0A00u16, 0x0B00, 0x0C00][slot % 3];
        put(&mut s, slot, owner, 1_000 + 5_000 + slot as u32);
    }
    assert_eq!(s.indirect_slot(Owner::Other(false, 0x0D00)), Some(1), "child 1's frame expires 8 s before its poll, the most");
    child(&mut s, 3, 0x0E00, 1_000, 1_000_000);
    assert_eq!(s.indirect_slot(Owner::Child(3)), None, "a frame for a child that polls later still is not worth one");
}

#[test]
fn a_full_pool_without_late_frames_gives_up_the_oldest_frame_of_whoever_holds_most() {
    let mut s = stack();
    for slot in 0..INDIRECT {
        let short = if slot < 10 { 0x0A00 } else { 0x0B00 + slot as u16 };
        put(&mut s, slot, short, 1_000 + INDIRECT_MS - slot as u32);
    }
    assert_eq!(s.indirect_slot(Owner::Other(false, 0x0D00)), Some(9));
}

#[test]
fn a_poll_that_leaves_frames_waiting_does_not_count_as_the_childs_poll_interval() {
    let mut s = stack();
    child(&mut s, 0, 0x0A00, 0, 0);
    put(&mut s, 0, 0x0A00, 1_000 + INDIRECT_MS);
    put(&mut s, 1, 0x0A00, 1_000 + INDIRECT_MS + 1);
    s.on_data_request(crate::mac::Addr::Short(0x0A00));
    assert!(s.parent.children[0].more, "another frame waits");
    s.hal.now = 1_050;
    s.on_data_request(crate::mac::Addr::Short(0x0A00));
    assert!(!s.parent.children[0].more);
    assert_eq!(s.parent.children[0].poll_ms, 0, "50 ms after a poll that had more is no interval");
    s.hal.now = 8_050;
    s.on_data_request(crate::mac::Addr::Short(0x0A00));
    assert_eq!(s.parent.children[0].poll_ms, 7_000);
}

#[test]
fn an_unauthenticated_child_goes_after_thirty_seconds_and_a_joined_end_device_after_its_timeout() {
    let mut s = stack();
    child(&mut s, 0, 0x0A00, 0, 0);
    s.parent.children[0].joined = false;
    s.parent.children[0].heard = 500;
    s.parent_timers(500 + 30_000);
    assert!(s.parent.children[0].used);
    s.parent_timers(500 + 30_001);
    assert!(!s.parent.children[0].used);
    child(&mut s, 1, 0x0B00, 0, 0);
    s.parent.children[1].heard = 500;
    s.parent.children[1].timeout = 0;
    let limit = s.parent.children[1].timeout_ms();
    s.parent_timers(500 + limit);
    assert!(s.parent.children[1].used);
    s.parent_timers(500 + limit + 1);
    assert!(!s.parent.children[1].used);
    child(&mut s, 2, 0x0C00, 0, 0);
    s.parent.children[2].heard = 500;
    s.parent.children[2].capability = 0x8E;
    s.parent_timers(500 + 60_000);
    assert!(s.parent.children[2].used);
    s.parent_timers(500 + 60_001);
    assert!(!s.parent.children[2].used, "a router child silent for four link status periods");
}

#[test]
fn an_associating_device_is_heard_now_and_unauthenticated() {
    let mut s = stack();
    s.hal.now = 100_000;
    s.parent.permit_until = Some(160_000);
    s.on_association_request(0x00124B00000000C3, 0x80);
    let c = s.parent.children.iter().find(|c| c.used).copied().expect("a child");
    assert_eq!((c.ext, c.heard, c.heard_up, c.joined, c.capability), (0x00124B00000000C3, 100_000, true, false, 0x80));
    s.parent_timers(100_000 + 5_000);
    assert!(s.parent.children.iter().any(|c| c.used), "kept while it gets its key");
}

#[test]
fn an_association_request_at_the_end_of_the_permit_window_is_denied_before_the_timers_close_it() {
    let mut s = stack();
    s.hal.now = 100_000;
    s.parent.permit_until = Some(100_000);
    s.on_association_request(0x00124B00000000C3, 0x80);
    assert!(!s.parent.children.iter().any(|c| c.used), "no child once PermitDuration has run out (R22 3.6.1.4.1, 2.4.3.3.7)");
    assert_eq!(s.parent.permit_until, None, "the window closed by the request that found it over");
    let rsp = s.parent.indirect.iter().find(|e| e.used).expect("an association response kept for the device's poll");
    assert_eq!((rsp.ext, rsp.addr, rsp.association), (true, 0x00124B00000000C3, false));
    assert!(rsp.frame.as_slice().ends_with(&[crate::mac::CMD_ASSOC_RSP, 0xFF, 0xFF, super::STATUS_ACCESS_DENIED]), "short address 0xFFFF and PAN access denied (IEEE 802.15.4 7.3.2.3)");
    assert!(!s.permit_open(), "and stays closed");
}

const EXT: u64 = 0x00124B00_0000_7777;

#[test]
fn a_network_key_is_not_sent_under_an_aps_frame_counter_that_has_run_out() {
    let mut s = up_parent();
    s.nib.tc_ext = super::super::NO_TRUST_CENTER;
    s.hal.sent.clear();
    s.distribute_key(0x2000, EXT);
    assert_eq!(s.hal.sent.len(), 1, "the Transport-Key to the joining device");
    let mut s = up_parent();
    s.nib.tc_ext = super::super::NO_TRUST_CENTER;
    s.aps_fc_out = u32::MAX;
    s.hal.sent.clear();
    s.distribute_key(0x2000, EXT);
    assert!(s.hal.sent.is_empty(), "a frame counter of 0xFFFFFFFF secures no frame (R22 4.4.1.1)");
    assert_eq!(s.aps_fc_out, u32::MAX, "and is not wrapped round");
}

fn rejoin(s: &mut Stack<Scripted, crate::stack::TestApp>, src: u16, capability: u8, secured: bool) -> Option<(u16, u8)> {
    let mut h = crate::nwk::Header::new(crate::nwk::FRAME_CMD, 0x0042, src, 1, 1);
    h.src_ext = Some(EXT);
    s.hal.sent.clear();
    s.on_rejoin_request(&h, src, &[crate::nwk::CMD_REJOIN_REQUEST, capability], secured);
    let f = s.hal.sent.first()?;
    let r = &f[f.len() - 4..];
    (!secured).then(|| (u16::from_le_bytes([r[1], r[2]]), r[3]))
}

fn up_parent() -> Stack<Scripted, crate::stack::TestApp> {
    let mut s = stack();
    s.state = crate::stack::State::Up;
    s.nib.short = 0x0042;
    s.nib.tc_ext = 0x00124B00_0000_0001;
    s
}

#[test]
fn an_unsecured_rejoin_is_taken_only_from_a_known_device_with_its_address_and_kind() {
    let cases: [(u16, u8, u16, u8, Option<(u16, u8)>); 5] = [
        (0x2000, 0x88, 0x2000, 0x88, Some((0x2000, 0x00))),
        (0x2000, 0x88, 0x2000, 0x8C, Some((0x2000, 0x00))),
        (0x2000, 0x88, 0x2000, 0x80, Some((0x2000, 0x02))),
        (0x2000, 0x8A, 0x2000, 0x88, Some((0x2000, 0x02))),
        (0x2000, 0x88, 0x2001, 0x88, Some((0x2001, 0x02))),
    ];
    for (short, capability, src, asked, answer) in cases {
        let mut s = up_parent();
        let c = &mut s.parent.children[0];
        c.used = true;
        c.ext = EXT;
        c.short = short;
        c.capability = capability;
        assert_eq!(rejoin(&mut s, src, asked, false), answer, "{capability:02X} {src:04X} {asked:02X}");
    }
}

#[test]
fn an_unsecured_rejoin_of_a_neighbour_is_taken_only_for_a_router_with_its_address() {
    for (src, asked, answer) in [(0x3000, 0x8E, (0x3000, 0x00)), (0x3000, 0x88, (0x3000, 0x02)), (0x3001, 0x8E, (0x3001, 0x02))] {
        let mut s = up_parent();
        let n = &mut s.neighbors[0];
        n.used = true;
        n.short = 0x3000;
        n.ext = EXT;
        assert_eq!(rejoin(&mut s, src, asked, false), Some(answer), "{src:04X} {asked:02X}");
    }
}

#[test]
fn an_unsecured_rejoin_of_a_neighbour_heard_with_the_network_key_in_use_is_refused() {
    for (fc_next, fc_seq, status) in [(0, 1, 0x00), (9, 0, 0x00), (9, 1, 0x02)] {
        let mut s = up_parent();
        s.nib.key_seq = 1;
        let n = &mut s.neighbors[0];
        n.used = true;
        n.short = 0x3000;
        n.ext = EXT;
        n.fc_next = fc_next;
        n.fc_seq = fc_seq;
        assert_eq!(rejoin(&mut s, 0x3000, 0x8E, false), Some((0x3000, status)), "{fc_next} {fc_seq}");
        assert_eq!(s.parent.children.iter().any(|c| c.used), status == 0x00);
    }
}

#[test]
fn an_unsecured_rejoin_of_a_router_with_its_receiver_off_is_refused() {
    for (asked, taken) in [(0x02, false), (0x82, false), (0x8E, true), (0x80, true), (0x0A, true)] {
        let mut s = up_parent();
        rejoin(&mut s, 0x3000, asked, false);
        assert_eq!(s.parent.children.iter().any(|c| c.used), taken, "{asked:02X}");
    }
}

#[test]
fn a_key_tunnelled_to_a_child_does_not_make_it_joined_or_heard() {
    let mut s = up_parent();
    child(&mut s, 0, 0x0A00, 0, 0);
    s.parent.children[0].ext = EXT;
    s.parent.children[0].capability = 0x88;
    s.parent.children[0].joined = false;
    s.parent.children[0].heard = 500;
    s.on_tunnel(EXT, &[0x21, 0x00]);
    assert_eq!((s.parent.children[0].joined, s.parent.children[0].heard), (false, 500));
    assert_eq!(s.hal.sent.len(), 1, "the key goes on");
}

#[test]
fn a_rejoining_device_keeps_its_address_unless_it_is_taken() {
    let cases: [(u16, Option<(u16, u64)>, bool); 6] = [
        (0x5000, None, true),
        (0x0042, None, false),
        (0xFFF8, None, false),
        (0xFFF7, None, true),
        (0x5000, Some((0x5000, 0x99)), false),
        (0x5000, Some((0x5000, 0)), true),
    ];
    for (src, neighbor, kept) in cases {
        let mut s = up_parent();
        if let Some((short, ext)) = neighbor {
            let n = &mut s.neighbors[0];
            n.used = true;
            n.short = short;
            n.ext = ext;
        }
        s.hal.random = [0x0777].to_vec();
        let (short, status) = rejoin(&mut s, src, 0x8E, false).unwrap();
        assert_eq!((short == src, status), (kept, 0x00), "{src:04X} {neighbor:?}");
    }
    let mut s = up_parent();
    s.parent.children[3].used = true;
    s.parent.children[3].short = 0x5000;
    s.parent.children[3].capability = 0x8E;
    s.hal.random = [0x0777].to_vec();
    assert_eq!(rejoin(&mut s, 0x5000, 0x8E, false), Some((0x0777, 0x00)), "another child's");
}

#[test]
fn a_secured_rejoin_renews_a_known_child_and_an_end_device_is_no_longer_a_neighbour() {
    let mut s = up_parent();
    let c = &mut s.parent.children[2];
    c.used = true;
    c.ext = EXT;
    c.short = 0x2000;
    c.capability = 0x80;
    c.timeout = 3;
    c.heard = 5;
    let n = &mut s.neighbors[0];
    n.used = true;
    n.short = 0x2000;
    n.ext = EXT;
    s.hal.now = 4_000;
    rejoin(&mut s, 0x2000, 0x88, true);
    let c = s.parent.children[2];
    assert_eq!((c.short, c.capability, c.joined, c.timeout, c.heard, c.heard_up), (0x2000, 0x88, true, super::DEFAULT_TIMEOUT, 4_000, true));
    assert!(!s.neighbors[0].used);
    let mut s = up_parent();
    let n = &mut s.neighbors[0];
    n.used = true;
    n.short = 0x3000;
    n.ext = EXT;
    n.fc_next = 77;
    n.fc_seq = 2;
    s.hal.now = 4_000;
    rejoin(&mut s, 0x3000, 0x8E, true);
    let c = s.parent.children[0];
    assert_eq!((c.used, c.ext, c.joined, c.fc_next, c.fc_seq, c.heard, c.heard_up), (true, EXT, true, 77, 2, 4_000, true));
    assert!(s.neighbors[0].used, "a router stays a neighbour");
}

#[test]
fn a_child_removed_takes_its_frames_and_its_share_of_broadcasts_with_it() {
    let mut s = up_parent();
    let c = &mut s.parent.children[2];
    c.used = true;
    c.joined = true;
    c.ext = EXT;
    c.short = 0x2002;
    let entries: [(bool, u64, bool, u32); 6] = [
        (true, EXT, false, 0),
        (false, 0x2002, false, 0),
        (false, 0x2003, false, 0),
        (true, EXT + 1, false, 0),
        (false, 0, true, 1 << 2 | 1 << 5),
        (false, 0, true, 1 << 2),
    ];
    for (k, (ext, addr, broadcast, due)) in entries.into_iter().enumerate() {
        let e = &mut s.parent.indirect[k];
        e.used = true;
        e.ext = ext;
        e.addr = addr;
        e.broadcast = broadcast;
        e.due = due;
        e.expires = 50_000;
    }
    s.remove_child(2);
    let used: Vec<bool> = s.parent.indirect[..6].iter().map(|e| e.used).collect();
    assert_eq!(used, [false, false, true, true, true, false]);
    assert_eq!(s.parent.indirect[4].due, 1 << 5);
    assert!(!s.parent.children[2].used);
    #[cfg(feature = "diagnostics")]
    assert_eq!(s.diag.n[crate::stack::diag::k::CHILD_MOVED], 1);
}

#[test]
fn a_timeout_request_of_up_to_fourteen_is_taken_from_an_end_device_child_without_configuration() {
    for (timeout, configuration, taken) in [(14, 0, true), (15, 0, false), (3, 1, false)] {
        let mut s = up_parent();
        let c = &mut s.parent.children[0];
        c.used = true;
        c.joined = true;
        c.short = 0x2000;
        c.capability = 0x88;
        let h = crate::nwk::Header::new(crate::nwk::FRAME_CMD, 0x0042, 0x2000, 1, 1);
        s.on_timeout_request(&h, &[crate::nwk::CMD_TIMEOUT_REQUEST, timeout, configuration]);
        assert_eq!(s.parent.children[0].timeout == timeout, taken, "{timeout} {configuration}");
        assert_eq!(s.hal.sent.len(), 1, "answered either way");
    }
}

#[test]
fn a_refused_rejoin_of_a_sleepy_device_waits_for_its_poll_when_there_is_room() {
    let mut s = up_parent();
    s.nib.tc_ext = crate::stack::NO_TRUST_CENTER;
    rejoin(&mut s, 0x5000, 0x80, false);
    assert!(s.hal.sent.is_empty());
    assert!(s.parent.indirect.iter().any(|e| e.used && !e.ext && e.addr == 0x5000));
    let mut s = up_parent();
    s.nib.tc_ext = crate::stack::NO_TRUST_CENTER;
    for e in s.parent.indirect.iter_mut() {
        e.used = true;
        e.addr = 0x7000;
        e.expires = 50_000;
    }
    rejoin(&mut s, 0x5000, 0x80, false);
    assert!(s.parent.indirect.iter().all(|e| e.addr == 0x7000), "no room");
    s.parent.indirect[3].expires = 900;
    rejoin(&mut s, 0x5000, 0x80, false);
    assert_eq!(s.parent.indirect.iter().filter(|e| e.addr == 0x5000).count(), 1, "an expired one makes room");
}

fn frame(s: &mut Stack<Scripted, crate::stack::TestApp>, slot: usize) {
    let mut f = crate::util::Buf::new();
    crate::mac::Header {
        frame_type: crate::mac::FRAME_DATA,
        security: false,
        pending: false,
        ack_request: true,
        seq: 1,
        dst_pan: 0x1A62,
        dst: crate::mac::Addr::Short(0x2000),
        src_pan: 0x1A62,
        src: crate::mac::Addr::Short(0x0042),
    }
    .write(&mut f);
    f.u8(0x55);
    s.parent.indirect[slot].frame = f;
}

#[test]
fn a_poll_takes_a_frame_kept_for_the_childs_extended_address_and_one_without_a_source_takes_nothing() {
    let mut s = up_parent();
    child(&mut s, 0, 0x2000, 0, 7_500);
    s.parent.children[0].ext = EXT;
    put(&mut s, 0, 0x2000, 50_000);
    s.parent.indirect[0].ext = true;
    s.parent.indirect[0].addr = EXT;
    frame(&mut s, 0);
    s.on_data_request(crate::mac::Addr::None);
    assert!(s.hal.sent.is_empty());
    s.on_data_request(crate::mac::Addr::Short(0x2000));
    assert_eq!(s.hal.sent.len(), 1);
    assert!(!s.parent.indirect[0].used);
}

#[test]
fn an_association_response_delivered_after_its_child_is_gone_tells_the_trust_center_nothing() {
    let mut s = up_parent();
    put(&mut s, 0, 0, 50_000);
    s.parent.indirect[0].ext = true;
    s.parent.indirect[0].addr = EXT;
    s.parent.indirect[0].association = true;
    frame(&mut s, 0);
    s.on_data_request(crate::mac::Addr::Ext(EXT));
    assert_eq!(s.hal.sent.len(), 1, "the response, no update device");
}

#[test]
fn a_timeout_request_out_of_range_from_a_device_that_is_no_child_is_refused_to_its_extended_address() {
    let mut s = up_parent();
    let mut h = crate::nwk::Header::new(crate::nwk::FRAME_CMD, 0x0042, 0x2000, 1, 1);
    h.src_ext = Some(EXT);
    s.on_timeout_request(&h, &[crate::nwk::CMD_TIMEOUT_REQUEST, 15, 0]);
    assert_eq!(s.hal.sent.len(), 1);
    let f = &s.hal.sent[0];
    let (nh, _) = crate::nwk::Header::parse(&f[9..]).unwrap();
    assert_eq!(nh.dst_ext, Some(EXT));
}

#[test]
fn a_broadcast_too_long_to_keep_for_sleeping_children_is_not_kept() {
    let mut s = up_parent();
    child(&mut s, 0, 0x2000, 0, 7_500);
    let h = crate::nwk::Header::new(crate::nwk::FRAME_DATA, 0xFFFF, 0x0000, 5, 1);
    s.broadcast_to_sleepy(&h, &[0; 120]);
    assert!(s.parent.indirect.iter().all(|e| !e.used));
    s.broadcast_to_sleepy(&h, &[0; 10]);
    assert!(s.parent.indirect.iter().any(|e| e.used && e.broadcast));
}

#[test]
fn a_router_already_a_neighbour_associating_keeps_its_address_and_an_end_device_in_its_place_gets_a_new_one() {
    for (capability, kept) in [(0x8Eu8, true), (0x80, false)] {
        let mut s = up_parent();
        s.parent.permit_until = Some(100_000);
        s.parent.allow_children = true;
        let n = &mut s.neighbors[0];
        n.used = true;
        n.short = 0x3000;
        n.ext = EXT;
        s.hal.random = std::vec![0x0777];
        s.on_association_request(EXT, capability);
        assert_eq!(s.parent.children[0].short == 0x3000, kept, "{capability:02X}");
    }
}

#[test]
fn of_frames_equally_late_the_first_is_given_up_and_a_new_one_as_late_is_not_worth_its_place() {
    let mut s = stack();
    child(&mut s, 0, 0x0A00, 1_000, 10_000);
    child(&mut s, 1, 0x0B00, 1_000, 10_000);
    for slot in 0..INDIRECT {
        put(&mut s, slot, [0x0A00u16, 0x0B00][slot % 2], 6_000);
    }
    assert_eq!(s.indirect_slot(Owner::Other(false, 0x0D00)), Some(0), "the first of the latest");
    child(&mut s, 2, 0x0C00, 1_000, 10_000 + INDIRECT_MS - 5_000);
    assert_eq!(s.indirect_slot(Owner::Child(2)), None, "as late as the latest");
}

#[test]
fn a_frame_late_by_half_the_clock_or_more_is_not_late_but_early() {
    let mut s = stack();
    child(&mut s, 0, 0x0A00, 0, 1);
    assert_eq!(s.too_late(Owner::Child(0), 1u32.wrapping_sub(0x8000_0000)), None);
    assert_eq!(s.too_late(Owner::Child(0), 1u32.wrapping_sub(0x7FFF_FFFF)), Some(0x7FFF_FFFF));
}

fn marked(s: &mut Stack<Scripted, crate::stack::TestApp>, slot: usize, ext: bool, addr: u64, expires: u32, mark: u8) {
    let e = &mut s.parent.indirect[slot];
    e.used = true;
    e.ext = ext;
    e.addr = addr;
    e.expires = expires;
    e.broadcast = false;
    e.association = false;
    let mut f = crate::util::Buf::new();
    f.bytes(&[0x63, 0xCC, 0x01, 0x62, 0x1A, 0x00, 0x00, 0x00, 0x00, mark]);
    e.frame = f;
}

#[test]
fn a_poll_by_extended_address_takes_only_that_devices_frame_and_of_two_ending_together_the_first() {
    let mut s = up_parent();
    marked(&mut s, 0, true, 0xBB, 5_000, 0xB0);
    marked(&mut s, 1, true, 0xAA, 9_000, 0xA0);
    marked(&mut s, 2, false, 0xAA, 3_000, 0xC0);
    s.on_data_request(crate::mac::Addr::Ext(0xAA));
    assert_eq!(s.hal.sent.last().and_then(|f| f.last()), Some(&0xA0));
    let mut s = up_parent();
    child(&mut s, 0, 0x2000, 0, 0);
    marked(&mut s, 3, false, 0x2000, 5_000, 0x31);
    marked(&mut s, 4, false, 0x2000, 5_000, 0x32);
    s.on_data_request(crate::mac::Addr::Short(0x2000));
    assert_eq!(s.hal.sent.last().and_then(|f| f.last()), Some(&0x31));
}

#[test]
fn a_new_child_rejoining_takes_away_only_the_frames_kept_for_its_short_address() {
    let mut s = up_parent();
    marked(&mut s, 0, false, 0x5000, 50_000, 1);
    marked(&mut s, 1, true, 0x77, 50_000, 2);
    marked(&mut s, 2, false, 0x5001, 50_000, 3);
    rejoin(&mut s, 0x5000, 0x8E, true);
    assert_eq!([s.parent.indirect[0].used, s.parent.indirect[1].used, s.parent.indirect[2].used], [false, true, true]);
}

#[test]
fn an_expired_permit_join_window_is_closed_by_the_timers_and_does_not_reopen_when_the_clock_wraps() {
    let mut s = stack();
    s.state = crate::stack::State::Up;
    s.parent.permit_until = Some(1_000 + 180_000);
    s.parent_timers(1_000 + 179_999);
    assert!(s.parent.permit_until.is_some());
    s.parent_timers(1_000 + 180_000);
    s.hal.now = 1_000 + 180_000 + 0x8000_0000;
    assert!(!s.permit_open());
}

#[test]
fn a_sleepy_device_rejoining_on_a_taken_address_gets_its_answer_at_its_poll() {
    let mut s = up_parent();
    let n = &mut s.neighbors[0];
    n.used = true;
    n.short = 0x5000;
    n.ext = 0x99;
    s.hal.random = [0x0777].to_vec();
    s.hal.sent.clear();
    let mut h = crate::nwk::Header::new(crate::nwk::FRAME_CMD, 0x0042, 0x5000, 1, 1);
    h.src_ext = Some(EXT);
    s.on_rejoin_request(&h, 0x5000, &[crate::nwk::CMD_REJOIN_REQUEST, 0x80], false);
    let c = s.parent.children.iter().find(|c| c.used).copied().unwrap();
    assert_eq!(c.short, 0x0777);
    let answer = [crate::nwk::CMD_REJOIN_RESPONSE, 0x77, 0x07, 0x00];
    let on_air = |s: &Stack<Scripted, crate::stack::TestApp>| s.hal.sent.iter().filter(|f| f.ends_with(&answer)).count();
    let held = s.parent.indirect.iter().filter(|e| e.used).count();
    assert_eq!((on_air(&s), held), (0, 1), "the rejoin response to a sleepy child went straight on air instead of waiting for its poll");
    s.hal.sent.clear();
    s.on_data_request(crate::mac::Addr::Short(0x5000));
    assert_eq!(on_air(&s), 1, "the poll from the old address takes the held response");
    assert_eq!(&s.hal.sent[0][5..7], &[0x00, 0x50]);
}

#[test]
fn a_rejoin_request_counts_only_sent_straight_to_the_bulb_by_a_device_other_than_the_bulb_and_the_trust_center() {
    let s = up_parent();
    let own = s.ext;
    let cases: [(u16, u16, bool, u16, Option<u64>, bool); 9] = [
        (0x0042, 0x5000, true, 0x5000, Some(EXT), true),
        (0x0042, 0x5000, false, 0x5000, Some(EXT), false),
        (0xFFFD, 0x5000, true, 0x5000, Some(EXT), false),
        (0x0042, 0x4444, true, 0x5000, Some(EXT), false),
        (0x0042, 0x0000, true, 0x0000, Some(EXT), false),
        (0x0042, 0x0001, true, 0x0001, Some(EXT), true),
        (0x0042, 0x5000, true, 0x5000, Some(0x00124B00_0000_0001), false),
        (0x0042, 0x5000, true, 0x5000, Some(own), false),
        (0x0042, 0x5000, true, 0x5000, None, false),
    ];
    for (dst, mac_src, unicast, src, ext, sound) in cases {
        let mut h = crate::nwk::Header::new(crate::nwk::FRAME_CMD, dst, src, 1, 1);
        h.src_ext = ext;
        assert_eq!(s.rejoin_request_sound(&h, mac_src, unicast), sound, "{dst:04X} {mac_src:04X} {unicast} {src:04X} {ext:X?}");
    }
}

#[test]
fn a_device_rejoining_from_an_address_no_child_may_have_gets_a_new_one() {
    for (src, given) in [(0x0000u16, 0x0777u16), (0x0001, 0x0001), (0xFFF7, 0xFFF7), (0xFFF8, 0x0777)] {
        let mut s = up_parent();
        s.hal.random = std::vec![0x0777];
        assert_eq!(rejoin(&mut s, src, 0x8E, false), Some((given, 0x00)), "{src:04X}");
    }
}

#[test]
fn neither_the_trust_center_nor_a_device_with_the_bulbs_own_address_is_taken_as_a_child_on_association() {
    let mut s = up_parent();
    s.parent.permit_until = Some(100_000);
    s.parent.allow_children = true;
    let own = s.ext;
    for ext in [0x00124B00_0000_0001, own] {
        s.on_association_request(ext, 0x8E);
        assert!(s.parent.children.iter().all(|c| !c.used), "{ext:X}");
        assert!(s.parent.indirect.iter().all(|e| !e.used), "nor answered");
    }
    s.on_association_request(EXT, 0x8E);
    assert_eq!(s.parent.children.iter().filter(|c| c.used).count(), 1);
}

#[test]
fn leaving_the_network_forgets_the_children_their_frames_and_the_open_window_and_takes_end_devices_again() {
    let mut s = stack();
    child(&mut s, 0, 0x0A00, 0, 0);
    put(&mut s, 3, 0x0A00, 5_000);
    s.parent.permit_until = Some(60_000);
    s.parent.allow_children = false;
    s.parent.children_stored[0] = 0;
    s.core.leave_network(&mut s.app, 1_100);
    assert!(s.parent.children.iter().all(|c| !c.used), "no child of the old network");
    assert!(s.parent.indirect.iter().all(|e| !e.used), "no frame kept for one");
    assert_eq!((s.parent.permit_until, s.parent.allow_children), (None, true));
    assert_eq!(s.parent.children_stored, [super::NO_CHILDREN; super::CHILDREN_PARTS], "the erased store holds no child");
}

pub(crate) const TIMERS: [(&str, crate::stack::deadline::tests::Set); 4] = [
    ("key for a child", |s, at| s.parent.key_due = Some((at, 0x00124B00_0000_9999))),
    ("silence of a child", |s, at| (s.parent.children[0].used, s.parent.children[0].heard) = (true, at.wrapping_sub(30_001))),
    ("end of permit joining", |s, at| s.parent.permit_until = Some(at)),
    ("parent announce", |s, at| s.parent.annce_at = Some(at)),
];

#[test]
fn every_timer_of_the_parent_is_a_deadline_and_a_poll_before_it_changes_nothing() {
    use super::super::deadline::tests::{announced, earlier_of_two, quiet};
    for (name, set) in TIMERS {
        announced(name, set);
    }
    earlier_of_two(quiet, &TIMERS);
}

#[test]
fn the_children_to_poll_are_the_end_devices_in_table_order() {
    let mut s = stack();
    for (i, (short, capability, used)) in [(0x1111, 0x80, true), (0x2222, crate::mac::CAP_FFD, true), (0x3333, 0x00, false), (0x4444, 0x00, true)].into_iter().enumerate() {
        let c = &mut s.parent.children[i * 3];
        (c.used, c.short, c.capability) = (used, short, capability);
    }
    s.publish_children();
    let list = s.parent.polled;
    assert_eq!(list[..3], [0x1111, 0x4444, 0xFFFF]);
    assert!(list[3..].iter().all(|a| *a == 0xFFFF));
}
