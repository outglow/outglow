use super::{kind, kind_of, BlackBox, RowNow, Totals, BOX_LEN, BOX_PAGES, ROWS_AT};
#[cfg(feature = "router")]
use super::{LINKS_AT, LINK_ENTRY};
use crate::nwk::{Header, FRAME_CMD, FRAME_DATA};
use crate::stack::NEIGHBORS;
extern crate std;
use std::vec::Vec;

fn read(b: &mut BlackBox, now: u32, links: &[(u16, u8); NEIGHBORS]) -> Vec<u8> {
    let mut all = Vec::new();
    for p in 0..BOX_PAGES as u16 {
        let mut out = [0u8; 64];
        let n = b.page(p, now, links, &mut out);
        all.extend_from_slice(&out[..n]);
    }
    assert_eq!(all.len(), BOX_LEN);
    all
}

#[test]
fn the_box_is_held_until_the_hold_ends() {
    let mut b = BlackBox::EMPTY;
    b.hold_until = Some(1_000);
    assert!(b.held(999));
    assert!(!b.held(1_000));
    assert_eq!(b.hold_until, None);
}

#[cfg(feature = "router")]
#[test]
fn a_links_frames_are_read_back_oldest_first_two_to_a_byte_after_its_address_and_count() {
    let mut b = BlackBox::EMPTY;
    for (attempts, ok) in [(1, true), (2, false), (3, true), (4, false), (5, true)] {
        b.link_frame(0, 2, attempts, ok);
    }
    let mut shorts = [(0u16, 0xFFu8); NEIGHBORS];
    shorts[2] = (0x1234, 87);
    let all = read(&mut b, 0, &shorts);
    let e = &all[LINKS_AT + 2 * LINK_ENTRY..LINKS_AT + 3 * LINK_ENTRY];
    assert_eq!(e[..7], [0x34, 0x12, 5, 87, 0x29, 0x4B, 0x0D], "the share of its link status heard after the count");
    assert_eq!(all[LINKS_AT + LINK_ENTRY + 3], 0xFF, "not known yet");
    assert!(e[7..].iter().all(|x| *x == 0));
    let mut b = BlackBox::EMPTY;
    for k in 0..66u8 {
        b.link_frame(0, 1, k % 8, k % 3 == 0);
    }
    let all = read(&mut b, 0, &shorts);
    let e = &all[LINKS_AT + LINK_ENTRY..LINKS_AT + 2 * LINK_ENTRY];
    assert_eq!(e[2], 64, "the last 64");
    let v = |k: u8| (k % 8).min(7) | (k.is_multiple_of(3) as u8) << 3;
    assert_eq!(e[4], v(2) | v(3) << 4, "from the third");
    assert_eq!(e[35], v(64) | v(65) << 4);
    b.clear_link(1);
    let all = read(&mut b, 0, &shorts);
    assert_eq!(all[LINKS_AT + LINK_ENTRY + 2], 0, "cleared");
}

#[test]
fn a_row_keeps_the_cost_to_the_coordinator_in_its_low_three_bits() {
    let mut b = BlackBox::EMPTY;
    let row = |now: u32, tx: u32| RowNow {
        now,
        totals: Totals { tx, rx: 0, retries: 0, fails: 0, route_disc: 0 },
        coord_hop: 0x1000,
        coord_cost: 2,
        coord_measured: true,
        coord_delivery: 200,
        stale: 1,
        noise: -90,
    };
    b.row(row(0, 10));
    b.row(row(120_000, 17));
    let all = read(&mut b, 120_000, &[(0, 0xFF); NEIGHBORS]);
    let r = &all[ROWS_AT..ROWS_AT + 12];
    assert_eq!(r[..4], [2, 0, 7, 0]);
    assert_eq!(r[8], 2 | 1 << 3);
    assert_eq!((r[9], r[10], r[11]), (200, 1, -90i8 as u8));
}

#[test]
fn reading_the_first_page_holds_the_box_until_the_last_page_is_read() {
    let mut b = BlackBox::EMPTY;
    let mut out = [0u8; 64];
    b.page(0, 1_000, &[(0, 0xFF); NEIGHBORS], &mut out);
    assert_eq!(b.hold_until, Some(1_000 + super::HOLD_MS));
    b.page(1, 1_000, &[(0, 0xFF); NEIGHBORS], &mut out);
    assert!(b.hold_until.is_some());
    let n = b.page(BOX_PAGES as u16 - 1, 1_000, &[(0, 0xFF); NEIGHBORS], &mut out);
    assert_eq!(n, BOX_LEN - (BOX_PAGES - 1) * 64);
    assert_eq!(b.hold_until, None);
}

#[cfg(feature = "router")]
#[test]
fn a_link_history_one_past_full_reads_back_the_last_64_with_the_oldest_kept_intact() {
    let mut b = BlackBox::EMPTY;
    for k in 0..65u8 {
        b.link_frame(0, 0, k % 8, k % 2 == 0);
    }
    let all = read(&mut b, 0, &[(0, 0xFF); NEIGHBORS]);
    let e = &all[LINKS_AT..LINKS_AT + LINK_ENTRY];
    let v = |k: u8| (k % 8).min(7) | (k.is_multiple_of(2) as u8) << 3;
    assert_eq!(e[2], 64);
    assert_eq!(e[4], v(1) | v(2) << 4, "from the second frame");
    assert_eq!(e[35], v(63) | v(64) << 4);
}

#[test]
fn frames_are_read_back_oldest_first() {
    let mut b = BlackBox::EMPTY;
    for k in 0..3u8 {
        b.frame(1_000 + k as u32, 0x1000, 0x2000, 0x0042, k, 1, 0, 1, 0);
    }
    let all = read(&mut b, 2_000, &[(0, 0xFF); NEIGHBORS]);
    let ring = &all[super::RING_AT..super::RING_AT + 3 * super::RING_ENTRY];
    let seqs: Vec<u8> = ring.chunks(super::RING_ENTRY).map(|e| e[13]).collect();
    assert_eq!(seqs, [0, 1, 2]);
    assert_eq!(all[4], 3, "three in the ring");
}

#[test]
fn a_row_is_due_at_its_time_or_when_a_hold_that_lasts_longer_ends() {
    let mut b = BlackBox::EMPTY;
    b.row_at = 5_000;
    assert_eq!(b.row_due_at(), 5_000);
    for (hold, due) in [(4_999, 5_000), (5_000, 5_000), (5_001, 5_001), (65_000, 65_000)] {
        b.hold_until = Some(hold);
        assert_eq!(b.row_due_at(), due, "held until {hold}");
    }
    b.row_at = u32::MAX - 5;
    for (hold, due) in [(10, 10), (u32::MAX - 6, u32::MAX - 5)] {
        b.hold_until = Some(hold);
        assert_eq!(b.row_due_at(), due, "held until {hold}");
    }
}

#[test]
fn the_row_of_a_black_box_is_a_deadline_of_the_stack_that_has_one() {
    use crate::stack::address_tests::IDENTITY;
    use crate::stack::deadline::tests::{announced_in, quiet_as, Bulb, Set};
    const TIMERS: [(&str, Set); 2] = [
        ("row of the black box", |s, at| s.hal.bx.as_mut().unwrap().row_at = at),
        ("row after a hold", |s, at| {
            let b = s.hal.bx.as_mut().unwrap();
            (b.row_at, b.hold_until) = (at.wrapping_sub(200), Some(at));
        }),
    ];
    let boxed: fn(u32) -> Bulb = |now| quiet_as(now, IDENTITY, true);
    for (name, set) in TIMERS {
        announced_in(name, boxed, set);
    }
    let s = boxed(1_000);
    assert_eq!(s.box_deadline(1_000), Some(101_000));
}

#[test]
fn a_frame_is_classified_by_its_type_security_addresses_and_first_octets() {
    let me = 0x1234;
    let h = |frame_type: u8, security: bool, src: u16| Header { security, ..Header::new(frame_type, 0x0000, src, 30, 1) };
    let cases: [(Header, u16, &[u8], (u8, u16)); 13] = [
        (h(FRAME_DATA, false, me), 0x0000, &[], (0, 0)),
        (h(FRAME_DATA, true, me), 0x0000, &[], (kind::SECURED, 0)),
        (h(FRAME_DATA, false, me), 0xFFFF, &[], (kind::BROADCAST, 0)),
        (h(FRAME_DATA, false, 0x0001), 0x0000, &[], (kind::RELAYED, 0)),
        (h(FRAME_CMD, false, me), 0x0000, &[0x08], (1 | kind::ID_COMMAND, 0x08)),
        (h(FRAME_CMD, false, me), 0x0000, &[], (1, 0)),
        (h(FRAME_DATA, false, me), 0x0000, &[0x00, 0x01, 0x06, 0x00], (kind::ID_CLUSTER, 0x0006)),
        (h(FRAME_DATA, false, me), 0x0000, &[0x08, 0x01, 0x08, 0x00], (kind::ID_CLUSTER, 0x0008)),
        (h(FRAME_DATA, false, me), 0x0000, &[0x0C, 0x05, 0x01, 0x00, 0x03], (kind::ID_CLUSTER, 0x0300)),
        (h(FRAME_DATA, false, me), 0x0000, &[0x02, 0x01, 0x06, 0x00], (kind::ID_APS_ACK, 0x0006)),
        (h(FRAME_DATA, false, me), 0x0000, &[0x12, 0x01, 0x06, 0x00], (0, 0)),
        (h(FRAME_DATA, false, me), 0x0000, &[0x04, 0x01, 0x06, 0x00], (0, 0)),
        (h(FRAME_DATA, false, me), 0x0000, &[0x00, 0x01, 0x06], (0, 0)),
    ];
    for (i, (h, mac_dst, payload, want)) in cases.iter().enumerate() {
        assert_eq!(kind_of(h, *mac_dst, me, payload), *want, "case {i}");
    }
}
