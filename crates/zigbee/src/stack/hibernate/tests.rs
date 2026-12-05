use super::super::deadline::tests::{quiet, Bulb};
use super::super::upstream::Heard;
use super::{ota, Hibernation, ParentLink, HIBERNATE_MAX, REPORTS};

fn every(v: u32, b: u8, on: bool) -> Hibernation {
    let mut reports = [(0, 0, false, 0); REPORTS];
    for (i, r) in reports.iter_mut().enumerate() {
        *r = (v ^ i as u32, v.wrapping_sub(i as u32), on ^ (i % 2 == 0), u16::from_le_bytes([b ^ i as u8, b.wrapping_add(i as u8)]));
    }
    Hibernation {
        fc_out: v,
        aps_fc_out: v ^ 1,
        tc_fc_next: v ^ 2,
        parent: on.then_some(ParentLink { short: v as u16, ext: (v as u64) << 32 | v as u64, lqi: b, fc_next: v ^ 3, fc_seq: b ^ 1 }),
        mac_seq: b,
        nwk_seq: b ^ 2,
        aps_counter: b ^ 3,
        zdo_seq: b ^ 4,
        zcl_seq: b ^ 5,
        tclk_step: b ^ 6,
        tclk_tries: b ^ 7,
        parent_info: b ^ 8,
        timeout_agreed: on.then(|| super::EndDeviceTimeout::of(b % 15).unwrap()),
        lapsed: on,
        parent_failures: b ^ 9,
        announce_at: on.then_some(v ^ 4),
        keepalive_at: on.then_some(v ^ 12),
        kept_until: (!on).then_some(v ^ 13),
        tclk_at: v ^ 5,
        booted: v ^ 6,
        heard_at: v ^ 7,
        started: v ^ 8,
        ota_at: v ^ 9,
        report_at: v ^ 10,
        snapshot_at: v ^ 11,
        polled_at: v ^ 14,
        rejoin: on.then_some(super::Rejoin { at: v ^ 15, interval: v ^ 16, scanned: b.is_multiple_of(2), found: b.is_multiple_of(5), trust_center: b.is_multiple_of(7), waiting: (!b.is_multiple_of(3)).then_some((v as u16 ^ 17, b ^ 18)) }),
        reports,
        ota: core::array::from_fn(|i| b ^ v as u8 ^ i as u8),
    }
}

#[test]
fn every_field_comes_back_at_its_bounds() {
    for (v, b, on) in [(0, 0, false), (u32::MAX, u8::MAX, true), (0x8000_0001, 0x80, true), (1, 1, false)] {
        let h = every(v, b, on);
        let e = h.encode();
        assert!(e.ok());
        assert_eq!(e.len(), HIBERNATE_MAX);
        assert_eq!(Hibernation::decode(e.as_slice()), Some(h));
    }
}

#[test]
fn a_record_one_octet_short_is_none() {
    let e = every(0x1234_5678, 0x5A, true).encode();
    assert_eq!(Hibernation::decode(&e.as_slice()[..HIBERNATE_MAX - 1]), None);
    assert_eq!(Hibernation::decode(&[]), None);
}

#[test]
fn a_record_with_any_octet_changed_is_none() {
    let e = every(0x1234_5678, 0x5A, true).encode();
    for i in 0..HIBERNATE_MAX {
        let mut b = [0u8; HIBERNATE_MAX];
        b.copy_from_slice(e.as_slice());
        b[i] ^= 0x10;
        assert_eq!(Hibernation::decode(&b), None, "octet {i}");
    }
}

#[test]
fn a_record_of_another_version_is_none_even_with_its_sum() {
    let e = every(7, 7, true).encode();
    for version in [1, 2, 3, 4, 5, 6, 7, super::VERSION + 1] {
        let mut b = [0u8; HIBERNATE_MAX];
        b.copy_from_slice(e.as_slice());
        b[0] = version;
        let sum = super::digest(&b[..HIBERNATE_MAX - 4]);
        b[HIBERNATE_MAX - 4..].copy_from_slice(&sum.to_le_bytes());
        assert_eq!(Hibernation::decode(&b), None, "version {version}: the first without the keep-alive, the second without the waiting reports, the third without the last poll, the fourth without the rejoin, the fifth without the OTA download, the sixth with the reports of one record, the seventh with the bindings a report owes in one octet");
    }
}

#[test]
fn a_longer_buffer_is_read_up_to_the_record() {
    let h = every(3, 3, false);
    let mut b = [0xEE; HIBERNATE_MAX + 4];
    b[..HIBERNATE_MAX].copy_from_slice(h.encode().as_slice());
    assert_eq!(Hibernation::decode(&b), Some(h));
}

fn stack_of(h: &Hibernation, parent: u16) -> Bulb {
    let mut s = quiet(1_000);
    s.core.nib.parent = parent;
    s.core.upstream.heard[0] = Some(Heard { short: 0x0BAD, ext: 9, lqi: 0, fc_next: 99, fc_seq: 0 });
    s.core.thaw(*h);
    (s.core.fc_out, s.core.aps_fc_out) = (h.fc_out, h.aps_fc_out);
    s
}

#[test]
fn what_a_stack_hibernates_another_takes_back_field_by_field() {
    for (v, b, on) in [(0x0102_0304, 0x11, true), (u32::MAX, u8::MAX, true), (0x0102_0304, 0x11, false)] {
        let polled_at = if cfg!(feature = "sleepy") { v ^ 14 } else { 0 };
        let ota_at = if cfg!(feature = "ota-client") { v ^ 9 } else { 0 };
        let kept: [u8; ota::KEPT] = quiet(1_000).core.ota_kept();
        let h = Hibernation { parent: Some(ParentLink { short: 0x4A2C, ..every(v, b, true).parent.unwrap() }), polled_at, ota_at, ota: kept, ..every(v, b, on) };
        let thawed = stack_of(&h, 0x4A2C);
        assert_eq!(thawed.core.hibernation(), h, "every field set by thaw and read by hibernation");
        assert_eq!(thawed.core.heard_routers(), 1, "the routers heard stay");
        let none = Hibernation { parent: None, ..h };
        assert_eq!(stack_of(&none, 0x4A2C).core.hibernation(), none, "no parent is added without one");
    }
}

#[test]
fn the_parent_is_the_end_devices_entry_of_its_parent_and_no_router_heard() {
    let mut s = quiet(1_000);
    s.core.nib.parent = 0x1234;
    s.core.upstream.heard[0] = Some(Heard { short: 0x9999, ext: 78, lqi: 0, fc_next: 1, fc_seq: 0 });
    assert_eq!(s.core.hibernation().parent, None);
    s.core.upstream.parent = Some(ParentLink { short: 0x1234, ext: 77, lqi: 200, fc_next: 4_000, fc_seq: 3 });
    assert_eq!(s.core.hibernation().parent, Some(ParentLink { short: 0x1234, ext: 77, lqi: 200, fc_next: 4_000, fc_seq: 3 }));
}

#[test]
fn a_record_with_a_timeout_out_of_the_enumeration_is_none() {
    let e = every(0x1234_5678, 0x5A, true).encode();
    let mut b = [0u8; HIBERNATE_MAX];
    b.copy_from_slice(e.as_slice());
    let at = 1 + 3 * 4 + super::PARENT_LEN + 5 + 2 + 1;
    assert_eq!(b[at], 0x5A % 15, "the agreed timeout");
    for (value, kept) in [(14, true), (15, false), (0xFE, false), (super::NOT_AGREED, true)] {
        b[at] = value;
        let sum = super::digest(&b[..HIBERNATE_MAX - 4]);
        b[HIBERNATE_MAX - 4..].copy_from_slice(&sum.to_le_bytes());
        assert_eq!(Hibernation::decode(&b).is_some(), kept, "{value}");
    }
}
