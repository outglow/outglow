use super::super::address_tests::{Scripted, IDENTITY};
use super::{MGMT_LQI_REQ, NODE_DESC_REQ, RESPONSE};
use crate::util::Buf;
use crate::stack::Stack;
use crate::util::Reader;
extern crate std;
use std::vec::Vec;

fn stack() -> Stack<Scripted, crate::stack::TestApp> {
    Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY)
}

#[test]
fn a_node_descriptor_that_failed_or_is_not_the_coordinators_leaves_the_key_step_alone() {
    let desc = |status: u8, of: u16| {
        let o = of.to_le_bytes();
        let mut p = std::vec![status, o[0], o[1]];
        p.extend_from_slice(&[0; 8]);
        p.extend_from_slice(&(22u16 << 9).to_le_bytes());
        p
    };
    for (status, of, step) in [(0x80, 0x0000, 2), (0x00, 0x1234, 2), (0x00, 0x0000, 0)] {
        let mut s = stack();
        s.tclk_step = 2;
        let p = desc(status, of);
        let _ = s.on_zdo_response(0x0000, NODE_DESC_REQ | RESPONSE, Reader::new(&p));
        assert_eq!(s.tclk_step == 2, step == 2, "{status:02X} {of:04X}");
    }
}

#[cfg(feature = "parent")]
#[test]
fn a_parent_announce_response_takes_away_only_children_not_heard_lately() {
    let mut s = stack();
    for (i, (ext, heard, heard_up)) in [(0xA, 1_000, false), (0xB, 1_500, true)].into_iter().enumerate() {
        let c = &mut s.parent.children[i];
        c.used = true;
        c.joined = true;
        c.ext = ext;
        (c.heard, c.heard_up) = (heard, heard_up);
    }
    s.hal.now = 1_000;
    let mut p = std::vec![0x00, 3];
    for ext in [0xAu64, 0xB, 0xC] {
        p.extend_from_slice(&ext.to_le_bytes());
    }
    let _ = s.on_zdo_response(0x1000, super::PARENT_ANNCE | RESPONSE, Reader::new(&p));
    assert_eq!((s.parent.children[0].used, s.parent.children[1].used), (false, true));
}

#[cfg(feature = "parent")]
#[test]
fn the_neighbour_table_lists_the_neighbours_and_the_joined_end_device_children() {
    let mut s = stack();
    s.neighbors[0].used = true;
    s.neighbors[0].short = 0x0000;
    for (i, (joined, capability, short)) in [(true, 0x80u8, 0x2000u16), (false, 0x80, 0x2001), (true, 0x8E, 0x2002), (true, 0x88, 0x2003)].into_iter().enumerate() {
        let c = &mut s.parent.children[i];
        (c.used, c.joined, c.capability, c.short) = (true, joined, capability, short);
    }
    let mut rsp = Buf::new();
    let _ = s.core.zdo_request(&mut s.app, 0, MGMT_LQI_REQ, Reader::new(&[0]), true, &mut rsp);
    let r = rsp.as_slice();
    assert_eq!((r[0], r[1], r[2], r[3]), (0x00, 3, 0, 3));
    let short = |k: usize| u16::from_le_bytes([r[4 + k * 22 + 16], r[4 + k * 22 + 17]]);
    assert_eq!([short(0), short(1), short(2)], [0x0000, 0x2000, 0x2003]);
}

#[test]
fn a_node_descriptor_nobody_asked_for_changes_nothing() {
    let mut s = stack();
    s.tclk_step = 0;
    s.nib.tclk_state = 1;
    let mut p = std::vec![0x00, 0x00, 0x00];
    p.extend_from_slice(&[0; 8]);
    p.extend_from_slice(&(22u16 << 9).to_le_bytes());
    let _ = s.on_zdo_response(0x0000, NODE_DESC_REQ | RESPONSE, Reader::new(&p));
    assert_eq!((s.tclk_step, s.nib.tclk_state), (0, 1));
}

#[cfg(feature = "router")]
#[test]
fn the_depth_of_a_neighbour_is_known_only_for_the_coordinator_and_the_parent() {
    let mut s = stack();
    (s.nib.parent, s.nib.depth) = (0x1111, 2);
    for (i, short) in [0x0000u16, 0x1111, 0x2222].into_iter().enumerate() {
        (s.neighbors[i].used, s.neighbors[i].short) = (true, short);
    }
    let mut rsp = Buf::new();
    let _ = s.core.zdo_request(&mut s.app, 0, MGMT_LQI_REQ, Reader::new(&[0]), true, &mut rsp);
    let r = rsp.as_slice();
    let entry = |k: usize| &r[4 + k * 22..4 + (k + 1) * 22];
    let got: Vec<(u8, u8)> = (0..3).map(|k| ((entry(k)[18] >> 4) & 7, entry(k)[20])).collect();
    assert_eq!(got, [(2, 0), (0, 1), (2, 0x0F)], "relation and depth: the coordinator, the parent one above us, the rest unknown");
}

#[cfg(feature = "parent")]
#[test]
fn a_child_heard_after_25_days_of_uptime_is_still_claimed_in_a_parent_announce() {
    for uptime in [5_000u32, 0x8000_1000] {
        let mut s = stack();
        s.booted = 1_000;
        s.hal.now = 1_000u32.wrapping_add(uptime);
        let c = &mut s.core.parent.children[0];
        (c.used, c.joined, c.capability, c.ext, c.short) = (true, true, 0x80, 0xA, 0x2000);
        c.hear(s.core.hal.now);
        let mut p = std::vec![1u8];
        p.extend_from_slice(&0xAu64.to_le_bytes());
        let _ = s.on_parent_announce(0x1000, 7, Reader::new(&p));
        assert!(!s.hal.sent.is_empty(), "uptime {uptime:#X} ms: no Parent_annce_rsp for a child heard just now");
    }
}

#[test]
fn an_end_device_lists_its_parent_first_one_above_it_and_then_the_routers_it_hears() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, crate::stack::Identity { role: crate::mac::Role::EndDevice { rx_on_when_idle: true }, ..IDENTITY });
    (s.nib.parent, s.nib.depth, s.nib.ext_pan) = (0x1111, 3, 0x0E);
    s.adopt_parent(0x1111, 0xAAAA, 180);
    s.upstream_heard(0x2222, 0xBBBB, 90, 5, 0);
    let mut rsp = Buf::new();
    let _ = s.core.zdo_request(&mut s.app, 0, MGMT_LQI_REQ, Reader::new(&[0]), true, &mut rsp);
    let r = rsp.as_slice();
    assert_eq!(&r[..4], [0x00, 2, 0, 2], "two entries, from the first, both in this response");
    let entry = |k: usize| &r[4 + k * 22..4 + (k + 1) * 22];
    assert_eq!(entry(0)[8..16], 0xAAAAu64.to_le_bytes());
    assert_eq!((u16::from_le_bytes([entry(0)[16], entry(0)[17]]), entry(0)[18], entry(0)[20], entry(0)[21]), (0x1111, 0x01 | 0x04, 2, 180), "a router with its receiver on, the parent, one above");
    assert_eq!((u16::from_le_bytes([entry(1)[16], entry(1)[17]]), entry(1)[18], entry(1)[20], entry(1)[21]), (0x2222, 0x01 | 0x04 | 0x20, 0x0F, 90), "a sibling of a depth not known");
}

#[cfg(not(feature = "green-power-proxy"))]
#[test]
fn without_the_proxy_only_an_announce_without_ieee_address_at_our_own_address_is_a_conflict() {
    const NO_IEEE: u64 = u64::MAX;
    for (short, ext, conflict) in [(0x0042, NO_IEEE, true), (0x0042, 0x00124B00_0000_0042, false), (0x1234, NO_IEEE, false)] {
        let mut s = stack();
        (s.state, s.nib.short, s.ext) = (crate::stack::State::Up, 0x0042, 0x00124B00_0000_0042);
        s.core.gp_device_announced(short, ext);
        assert_eq!(s.conflict.0 == short, conflict, "{short:04X} {ext:016X}");
    }
}
