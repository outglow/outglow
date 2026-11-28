use super::super::address_tests::{Scripted, IDENTITY};
use super::super::join::RESPONSE_WAIT_MS;
use super::EndDeviceTimeout;
use crate::mac::Role;
use crate::nwk;
use crate::stack::{Identity, Stack, State};
extern crate std;
use std::vec::Vec;

const PARENT: u16 = 0x1003;
const PARENT_EXT: u64 = 0x00124B00_0000_1003;
const AWAKE: Role = Role::EndDevice { rx_on_when_idle: true };

fn as_role(role: Role) -> Stack<Scripted, crate::stack::TestApp> {
    let scripted = Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None };
    let mut s = Stack::new(scripted, Identity { role, ..IDENTITY });
    (s.state, s.nib.short, s.ext, s.nib.parent) = (State::Up, 0x0042, 0x00124B00_0000_0042, PARENT);
    match role.routes() {
        true => s.neighbors.iter_mut().take(1).for_each(|n| (n.used, n.short, n.ext) = (true, PARENT, PARENT_EXT)),
        false => s.adopt_parent(PARENT, PARENT_EXT, 0),
    }
    s
}

fn end_device() -> Stack<Scripted, crate::stack::TestApp> {
    as_role(AWAKE)
}

fn sent(s: &Stack<Scripted, crate::stack::TestApp>, i: usize) -> (crate::mac::Header, nwk::Header, Vec<u8>) {
    let f = &s.hal.sent[i];
    let (mh, at) = crate::mac::Header::parse(f).unwrap();
    let (h, hl) = nwk::Header::parse(&f[at..]).unwrap();
    let mut frame = f[at..].to_vec();
    let aux = nwk::parse_aux(&frame, hl).unwrap();
    let len = nwk::unsecure(&crate::aes::Aes128::new(&[0; 16]), &aux, &mut frame, hl).unwrap();
    (mh, h, frame[hl + nwk::AUX_LEN..hl + nwk::AUX_LEN + len].to_vec())
}

fn answer(s: &mut Stack<Scripted, crate::stack::TestApp>, mac_src: u16, src: u16, p: &[u8]) {
    let h = nwk::Header::new(nwk::FRAME_CMD, 0x0042, src, 1, 7);
    s.on_timeout_response(&h, mac_src, p);
}

#[cfg(feature = "router")]
#[test]
fn an_end_device_asks_its_parent_for_its_timeout_with_both_addresses_a_radius_of_one_and_an_acknowledgement() {
    for (timeout, value) in [(EndDeviceTimeout::DEFAULT, 8), (EndDeviceTimeout::Seconds10, 0), (EndDeviceTimeout::Minutes16384, 14)] {
        let mut s = end_device();
        s.set_end_device_timeout(timeout);
        s.ask_for_timeout(1_000);
        assert_eq!(s.hal.sent.len(), 1);
        let (mh, h, p) = sent(&s, 0);
        assert_eq!((mh.dst, mh.ack_request), (crate::mac::Addr::Short(PARENT), true));
        assert_eq!((h.frame_type, h.dst, h.src, h.radius, h.security), (nwk::FRAME_CMD, PARENT, 0x0042, 1, true));
        assert_eq!((h.src_ext, h.dst_ext, h.end_device_initiator), (Some(0x00124B00_0000_0042), Some(PARENT_EXT), false));
        assert_eq!(p, [nwk::CMD_TIMEOUT_REQUEST, value, 0x00]);
        assert_eq!(s.ed_timeout.wait, Some(1_000 + RESPONSE_WAIT_MS));
    }
    let mut s = as_role(Role::Router);
    s.ask_for_timeout(1_000);
    assert!(s.hal.sent.is_empty() && s.ed_timeout.wait.is_none(), "a router asks nobody");
}

#[cfg(feature = "router")]
#[test]
fn every_parent_information_of_a_successful_response_is_kept_and_marks_the_frames_after_it() {
    for info in 0x00..=0x07u8 {
        let mut s = end_device();
        s.ask_for_timeout(1_000);
        answer(&mut s, PARENT, PARENT, &[nwk::CMD_TIMEOUT_RESPONSE, 0x00, info]);
        assert_eq!((s.parent_information(), s.end_device_timeout(), s.ed_timeout.wait), (info, Some(EndDeviceTimeout::DEFAULT), None), "{info}");
        let data = s.new_header(nwk::FRAME_DATA, 0x0000, 30);
        let command = s.new_header(nwk::FRAME_CMD, PARENT, 1);
        assert_eq!((data.end_device_initiator, command.end_device_initiator), (info != 0, info != 0), "{info}");
        s.ask_for_timeout(2_000);
        assert_eq!(sent(&s, 1).1.end_device_initiator, info != 0, "the next request, a keepalive: {info}");
    }
    let mut s = as_role(Role::Router);
    s.nib.parent_info = 0x01;
    assert!(!s.new_header(nwk::FRAME_DATA, 0x0000, 30).end_device_initiator, "a router never marks its frames");
}

#[test]
fn a_refusal_leaves_the_parent_information_empty_and_the_timeout_not_set() {
    for status in [0x01, 0x02, 0xFF] {
        let mut s = end_device();
        s.nib.parent_info = 0x03;
        s.ask_for_timeout(1_000);
        answer(&mut s, PARENT, PARENT, &[nwk::CMD_TIMEOUT_RESPONSE, status, 0x03]);
        assert_eq!((s.parent_information(), s.end_device_timeout(), s.ed_timeout.wait), (0, None, None), "{status:02X}");
        assert!(!s.new_header(nwk::FRAME_DATA, 0x0000, 30).end_device_initiator);
    }
}

#[test]
fn a_response_from_another_device_unasked_or_too_short_is_ignored() {
    let cases: [(&str, u16, u16, &[u8], bool); 4] = [
        ("from another router", 0x2222, 0x2222, &[nwk::CMD_TIMEOUT_RESPONSE, 0x00, 0x01], true),
        ("relayed by the parent for another", PARENT, 0x2222, &[nwk::CMD_TIMEOUT_RESPONSE, 0x00, 0x01], true),
        ("of the parent's address from another", 0x2222, PARENT, &[nwk::CMD_TIMEOUT_RESPONSE, 0x00, 0x01], true),
        ("too short", PARENT, PARENT, &[nwk::CMD_TIMEOUT_RESPONSE, 0x00], true),
    ];
    for (what, mac_src, src, p, asked) in cases {
        let mut s = end_device();
        s.ask_for_timeout(1_000);
        answer(&mut s, mac_src, src, p);
        assert_eq!((s.parent_information(), s.end_device_timeout(), s.ed_timeout.wait.is_some()), (0, None, asked), "{what}");
    }
    let mut s = end_device();
    answer(&mut s, PARENT, PARENT, &[nwk::CMD_TIMEOUT_RESPONSE, 0x00, 0x01]);
    assert_eq!((s.parent_information(), s.end_device_timeout()), (0, None), "not asked");
}

#[test]
fn no_response_within_the_wait_is_a_refusal_and_is_not_asked_again() {
    let mut s = end_device();
    s.nib.parent_info = 0x01;
    s.ask_for_timeout(1_000);
    assert_eq!(s.timeout_deadline(1_000), Some(1_000 + RESPONSE_WAIT_MS));
    s.timeout_timers(1_000 + RESPONSE_WAIT_MS - 1);
    assert_eq!((s.parent_information(), s.ed_timeout.wait.is_some()), (0x01, true), "not yet");
    s.timeout_timers(1_000 + RESPONSE_WAIT_MS);
    assert_eq!((s.parent_information(), s.end_device_timeout(), s.ed_timeout.wait), (0, None, None));
    assert_eq!(s.timeout_deadline(1_000 + RESPONSE_WAIT_MS), None);
    s.timeout_timers(1_000 + 10 * RESPONSE_WAIT_MS);
    assert_eq!(s.hal.sent.len(), 1, "one request");
}

#[test]
fn the_parent_information_is_forgotten_with_the_answer_waited_for() {
    let mut s = end_device();
    s.ask_for_timeout(1_000);
    answer(&mut s, PARENT, PARENT, &[nwk::CMD_TIMEOUT_RESPONSE, 0x00, 0x03]);
    s.ed_timeout.wait = Some(5_000);
    s.forget_parent_information();
    assert_eq!((s.parent_information(), s.end_device_timeout(), s.ed_timeout.wait), (0, None, None));
}

const ALL: [EndDeviceTimeout; 15] = [
    EndDeviceTimeout::Seconds10,
    EndDeviceTimeout::Minutes2,
    EndDeviceTimeout::Minutes4,
    EndDeviceTimeout::Minutes8,
    EndDeviceTimeout::Minutes16,
    EndDeviceTimeout::Minutes32,
    EndDeviceTimeout::Minutes64,
    EndDeviceTimeout::Minutes128,
    EndDeviceTimeout::Minutes256,
    EndDeviceTimeout::Minutes512,
    EndDeviceTimeout::Minutes1024,
    EndDeviceTimeout::Minutes2048,
    EndDeviceTimeout::Minutes4096,
    EndDeviceTimeout::Minutes8192,
    EndDeviceTimeout::Minutes16384,
];
const SECONDS10_KEEPALIVE_MS: u32 = 3_333;

fn agreed(info: u8, timeout: EndDeviceTimeout) -> Stack<Scripted, crate::stack::TestApp> {
    let mut s = end_device();
    s.set_end_device_timeout(timeout);
    s.ask_for_timeout(1_000);
    answer(&mut s, PARENT, PARENT, &[nwk::CMD_TIMEOUT_RESPONSE, 0x00, info]);
    s.hal.sent.clear();
    s
}

fn mac_sent(s: &Stack<Scripted, crate::stack::TestApp>, i: usize) -> (crate::mac::Header, Vec<u8>) {
    let f = &s.hal.sent[i];
    let (mh, at) = crate::mac::Header::parse(f).unwrap();
    (mh, f[at..].to_vec())
}

fn is_data_request(s: &Stack<Scripted, crate::stack::TestApp>, i: usize) -> bool {
    let (mh, p) = mac_sent(s, i);
    mh.frame_type == crate::mac::FRAME_CMD && p == [crate::mac::CMD_DATA_REQ]
}

fn is_timeout_request(s: &Stack<Scripted, crate::stack::TestApp>, i: usize) -> bool {
    mac_sent(s, i).0.frame_type == crate::mac::FRAME_DATA && sent(s, i).2.first() == Some(&nwk::CMD_TIMEOUT_REQUEST)
}

#[test]
fn three_keepalives_fit_in_every_timeout() {
    for (value, timeout) in ALL.into_iter().enumerate() {
        let table = if value == 0 { 10_000 } else { 60_000u32 << value };
        assert_eq!((timeout as usize, timeout.ms()), (value, table), "Table 3.52: {timeout:?}");
        let period = super::keepalive_ms(timeout);
        assert_eq!(period, table / 3, "{timeout:?}");
        assert!(3 * period <= table && table < 4 * period, "three keepalives and no more in {table} ms: {period} ms");
    }
    assert_eq!(super::keepalive_ms(EndDeviceTimeout::Seconds10), SECONDS10_KEEPALIVE_MS);
    assert_eq!(super::timeout_ms(15), super::timeout_ms(14), "beyond the range the longest");
}

#[test]
fn a_successful_response_arms_the_keepalive_and_the_local_timeout() {
    for info in 0x00..=0x07u8 {
        let s = agreed(info, EndDeviceTimeout::Seconds10);
        let keepalive = (info & 0x03 != 0).then_some(1_000 + SECONDS10_KEEPALIVE_MS);
        assert_eq!((s.ed_timeout.keepalive_at, s.ed_timeout.kept_until), (keepalive, Some(1_000 + 10_000)), "{info}");
        assert_eq!(s.timeout_deadline(1_000), Some(keepalive.unwrap_or(11_000)), "{info}");
    }
    for status in [0x01, 0xFF] {
        let mut s = end_device();
        s.ask_for_timeout(1_000);
        answer(&mut s, PARENT, PARENT, &[nwk::CMD_TIMEOUT_RESPONSE, status, 0x03]);
        assert_eq!((s.ed_timeout.keepalive_at, s.ed_timeout.kept_until, s.timeout_deadline(1_000)), (None, None, None), "{status:02X}");
    }
    let mut s = end_device();
    s.ask_for_timeout(1_000);
    s.timeout_timers(1_000 + RESPONSE_WAIT_MS);
    assert_eq!((s.ed_timeout.keepalive_at, s.ed_timeout.kept_until), (None, None), "no response, no keepalive");
}

#[test]
fn the_keepalive_is_a_data_poll_when_bit_0_is_set_otherwise_a_timeout_request_otherwise_nothing() {
    for info in 0x00..=0x07u8 {
        let mut s = agreed(info, EndDeviceTimeout::Seconds10);
        s.ed_timeout.keepalive_at = Some(2_000);
        s.hal.now = 2_000;
        s.timeout_timers(2_000);
        match (info & 0x01, info & 0x02) {
            (0x01, _) => {
                assert_eq!(s.hal.sent.len(), 1, "{info}");
                assert!(is_data_request(&s, 0), "{info}");
                let (mh, _) = mac_sent(&s, 0);
                assert_eq!((mh.dst, mh.src, mh.ack_request, mh.dst_pan), (crate::mac::Addr::Short(PARENT), crate::mac::Addr::Short(0x0042), true, s.nib.pan), "{info}");
                assert_eq!(s.ed_timeout.wait, None, "nothing to wait for: {info}");
            }
            (_, 0x02) => {
                assert_eq!(s.hal.sent.len(), 1, "{info}");
                assert!(is_timeout_request(&s, 0), "{info}");
                assert_eq!(sent(&s, 0).2, [nwk::CMD_TIMEOUT_REQUEST, 0, 0x00], "the timeout asked for again: {info}");
                assert_eq!((s.ed_timeout.wait, s.ed_timeout.keepalive), (Some(2_000 + RESPONSE_WAIT_MS), true), "{info}");
            }
            _ => assert!(s.hal.sent.is_empty(), "{info}"),
        }
        let next = (info & 0x03 != 0).then_some(2_000 + SECONDS10_KEEPALIVE_MS);
        assert_eq!(s.ed_timeout.keepalive_at, next, "{info}");
    }
}

#[cfg(feature = "router")]
#[test]
fn a_keepalive_armed_for_now_goes_out_before_the_period() {
    let mut s = agreed(0x01, EndDeviceTimeout::Seconds10);
    s.arm_keepalive_now(5_000);
    assert_eq!(s.timeout_deadline(5_000), Some(5_000));
    s.hal.now = 5_000;
    s.timeout_timers(5_000);
    assert_eq!(s.hal.sent.len(), 1, "in the first turn");
    assert!(is_data_request(&s, 0));
    for at in [5_001, 5_000 + SECONDS10_KEEPALIVE_MS - 1] {
        s.timeout_timers(at);
        assert_eq!(s.hal.sent.len(), 1, "not again before the period: {at}");
    }
    assert_eq!(s.timeout_deadline(5_001), Some(5_000 + SECONDS10_KEEPALIVE_MS));
    s.timeout_timers(5_000 + SECONDS10_KEEPALIVE_MS);
    assert_eq!(s.hal.sent.len(), 2, "after the full period");
    let mut r = as_role(Role::Router);
    r.arm_keepalive_now(5_000);
    assert_eq!((r.ed_timeout.keepalive_at, r.timeout_deadline(5_000)), (None, None), "a router keeps nobody's place");
}

#[test]
fn only_a_keepalive_moves_the_local_timeout() {
    let mut s = agreed(0x01, EndDeviceTimeout::Seconds10);
    let h = s.new_header(nwk::FRAME_DATA, 0x0000, 30);
    s.nwk_send(&h, &[0x00]);
    assert_eq!(s.ed_timeout.kept_until, Some(11_000), "a frame of its own is no keepalive");
    s.hal.now = 4_333;
    s.timeout_timers(4_333);
    assert_eq!((s.ed_timeout.kept_until, s.ed_timeout.keepalive_at), (Some(14_333), Some(7_666)), "acknowledged: the parent keeps it from now");
}

#[test]
fn a_data_poll_not_acknowledged_is_a_parent_link_failure_and_a_busy_channel_is_none() {
    let mut s = agreed(0x01, EndDeviceTimeout::Seconds10);
    s.hal.deaf.push(PARENT);
    for (i, at) in [4_333u32, 7_666].into_iter().enumerate() {
        s.timeout_timers(at);
        assert_eq!(s.parent_link_failures(), i as u8 + 1);
    }
    assert_eq!(s.ed_timeout.kept_until, Some(11_000), "not kept by a failed keepalive");
    s.hal.deaf.clear();
    s.hal.busy = true;
    s.timeout_timers(10_999);
    assert_eq!((s.parent_link_failures(), s.ed_timeout.kept_until), (2, Some(11_000)), "busy: neither");
    s.hal.busy = false;
    s.timeout_timers(14_332);
    assert_eq!((s.parent_link_failures(), s.ed_timeout.kept_until, s.ed_timeout.lapsed), (0, Some(24_332), false), "acknowledged: counted again from 0");
}

#[test]
fn a_timeout_request_keepalive_without_an_answer_is_a_parent_link_failure() {
    let mut s = agreed(0x02, EndDeviceTimeout::Seconds10);
    s.timeout_timers(4_333);
    assert!(is_timeout_request(&s, 0));
    s.timeout_timers(4_333 + RESPONSE_WAIT_MS - 1);
    assert_eq!(s.parent_link_failures(), 0, "not yet");
    s.timeout_timers(4_333 + RESPONSE_WAIT_MS);
    assert_eq!(s.parent_link_failures(), 1, "after macResponseWaitTime");
    assert_eq!((s.parent_information(), s.end_device_timeout(), s.ed_timeout.wait), (0x02, Some(EndDeviceTimeout::Seconds10), None), "still agreed");
    assert_eq!(s.ed_timeout.keepalive_at, Some(4_333 + SECONDS10_KEEPALIVE_MS), "and kept alive");

    s.hal.now = 7_666;
    s.timeout_timers(7_666);
    answer(&mut s, PARENT, PARENT, &[nwk::CMD_TIMEOUT_RESPONSE, 0x01, 0x02]);
    assert_eq!((s.parent_link_failures(), s.ed_timeout.kept_until), (2, Some(11_000)), "a refusal is a failure too");
    assert_eq!((s.parent_information(), s.end_device_timeout()), (0x02, Some(EndDeviceTimeout::Seconds10)));

    s.hal.now = 10_999;
    s.timeout_timers(10_999);
    answer(&mut s, PARENT, PARENT, &[nwk::CMD_TIMEOUT_RESPONSE, 0x00, 0x03]);
    assert_eq!((s.parent_link_failures(), s.ed_timeout.kept_until, s.parent_information()), (0, Some(20_999), 0x03), "SUCCESS keeps it and the new information");
    s.timeout_timers(10_999 + RESPONSE_WAIT_MS);
    assert_eq!(s.parent_link_failures(), 0, "answered, no failure at the end of the wait");

    let mut s = agreed(0x02, EndDeviceTimeout::Seconds10);
    s.hal.deaf.push(PARENT);
    s.timeout_timers(4_333);
    assert_eq!((s.parent_link_failures(), s.ed_timeout.wait), (1, None), "not acknowledged: a failure at once, no wait");
    s.timeout_timers(4_333 + RESPONSE_WAIT_MS);
    assert_eq!(s.parent_link_failures(), 1, "counted once");
    let mut s = agreed(0x02, EndDeviceTimeout::Seconds10);
    s.hal.busy = true;
    s.timeout_timers(4_333);
    s.timeout_timers(4_333 + RESPONSE_WAIT_MS);
    assert_eq!((s.parent_link_failures(), s.ed_timeout.wait), (0, None), "busy: no failure and no wait");
}

#[test]
fn a_keepalive_timeout_request_takes_a_new_timeout_of_the_application() {
    let mut s = agreed(0x02, EndDeviceTimeout::Seconds10);
    s.set_end_device_timeout(EndDeviceTimeout::Minutes2);
    assert_eq!(s.end_device_timeout(), Some(EndDeviceTimeout::Seconds10), "the parent has the old one yet");
    s.hal.now = 4_333;
    s.timeout_timers(4_333);
    assert_eq!(sent(&s, 0).2, [nwk::CMD_TIMEOUT_REQUEST, 1, 0x00]);
    answer(&mut s, PARENT, PARENT, &[nwk::CMD_TIMEOUT_RESPONSE, 0x00, 0x02]);
    assert_eq!((s.end_device_timeout(), s.ed_timeout.kept_until), (Some(EndDeviceTimeout::Minutes2), Some(4_333 + 120_000)));
    assert_eq!(s.ed_timeout.keepalive_at, Some(4_333 + SECONDS10_KEEPALIVE_MS), "the period of the next one was taken before the answer");
    s.timeout_timers(4_333 + SECONDS10_KEEPALIVE_MS);
    assert_eq!(s.ed_timeout.keepalive_at, Some(4_333 + SECONDS10_KEEPALIVE_MS + 40_000), "then of the new timeout");
}

#[test]
fn when_the_local_timeout_runs_out_the_parent_may_have_forgotten_it_and_the_next_frame_is_a_rejoin() {
    let mut s = agreed(0x01, EndDeviceTimeout::Seconds10);
    s.hal.deaf.push(PARENT);
    s.timeout_timers(10_999);
    assert!(!s.parent_may_have_forgotten(), "not yet");
    s.timeout_timers(11_000);
    assert!(s.parent_may_have_forgotten());
    assert_eq!((s.ed_timeout.kept_until, s.timeout_deadline(11_000)), (None, Some(10_999 + SECONDS10_KEEPALIVE_MS)), "keepalives go on");
    s.hal.deaf.clear();
    s.hal.sent.clear();
    let h = s.new_header(nwk::FRAME_DATA, 0x0000, 30);
    s.nwk_send(&h, &[0x00]);
    assert_eq!((s.hal.sent.len(), s.state), (0, State::Rejoin), "the frame itself is not sent, the rejoin comes in the next step");
    s.step();
    assert_eq!(s.hal.sent.len(), 1);
    let (mh, rh, p) = sent(&s, 0);
    assert_eq!((mh.dst, rh.dst, rh.src, rh.security), (crate::mac::Addr::Short(PARENT), PARENT, 0x0042, true));
    assert_eq!(p.first(), Some(&nwk::CMD_REJOIN_REQUEST), "a secured rejoin with its parent, without a scan");
    assert_eq!(s.rejoin_wait.map(|w| w.2), Some(PARENT));
    let h = s.new_header(nwk::FRAME_DATA, 0x0000, 30);
    s.nwk_send(&h, &[0x00]);
    assert_eq!(s.hal.sent.len(), 1, "one rejoin at a time, the frame dropped");
    let now = s.hal.now;
    s.rejoin_next(now, true);
    assert!(s.parent_may_have_forgotten(), "no answer: still forgotten");
    assert_eq!(s.state, State::Scan, "and a scan of its network follows");
    s.ask_for_timeout(now);
    assert!(!s.parent_may_have_forgotten() && s.parent_link_failures() == 0, "a parent found again");
}

#[test]
fn a_frame_sent_after_the_local_timeout_while_the_network_is_searched_for_starts_no_rejoin() {
    let mut s = agreed(0x01, EndDeviceTimeout::Seconds10);
    s.ed_timeout.lapsed = true;
    let now = s.hal.now;
    s.start_rejoin(now, false);
    assert_eq!((s.state, s.searching.is_some(), s.bdb.rejoining.is_some()), (State::Scan, true, false), "a search for the network under a key it does not know");
    let timer = s.timer;
    let h = s.new_header(nwk::FRAME_DATA, 0x0000, 30);
    s.nwk_send(&h, &[0x00]);
    assert_eq!((s.state, s.timer, s.bdb.rejoining.is_some()), (State::Scan, timer, false), "the frame is dropped and the search goes on, no rejoin begins over it");
}

#[test]
fn a_data_poll_heard_after_the_local_timeout_keeps_the_place_again() {
    let mut s = agreed(0x01, EndDeviceTimeout::Seconds10);
    s.ed_timeout.lapsed = true;
    s.ed_timeout.kept_until = None;
    s.timeout_timers(4_333);
    assert_eq!((s.parent_may_have_forgotten(), s.ed_timeout.kept_until), (false, Some(14_333)), "3.6.10.4: the parent knows it after a data poll");
}

#[cfg(feature = "router")]
#[test]
fn a_router_never_waits_for_a_rejoin() {
    let mut r = as_role(Role::Router);
    assert!(!r.waits_for_a_rejoin());
    r.timeout_timers(1_000_000);
    assert!(r.hal.sent.is_empty());
}

#[cfg(feature = "router")]
#[test]
fn a_restart_arms_the_keepalive_for_at_once() {
    let mut s = end_device();
    s.resume(7_000);
    assert_eq!((s.ed_timeout.keepalive_at, s.timeout_deadline(7_000)), (Some(7_000), Some(7_000)), "3.6.10.8");
    s.timeout_timers(7_000);
    assert!(s.hal.sent.iter().all(|f| crate::mac::Header::parse(f).unwrap().0.frame_type != crate::mac::FRAME_CMD), "no Parent Information yet, so no method and nothing sent");
    assert_eq!(s.ed_timeout.keepalive_at, None);
    let mut r = as_role(Role::Router);
    r.resume(7_000);
    assert_eq!(r.ed_timeout.keepalive_at, None);
}
