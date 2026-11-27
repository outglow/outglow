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

fn as_role(role: Role) -> Stack<Scripted> {
    let scripted = Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None };
    let mut s = Stack::new(scripted, Identity { role, ..IDENTITY });
    (s.state, s.nib.short, s.ext, s.nib.parent) = (State::Up, 0x0042, 0x00124B00_0000_0042, PARENT);
    let n = &mut s.neighbors[0];
    (n.used, n.short, n.ext) = (true, PARENT, PARENT_EXT);
    s
}

fn end_device() -> Stack<Scripted> {
    as_role(AWAKE)
}

fn sent(s: &Stack<Scripted>, i: usize) -> (crate::mac::Header, nwk::Header, Vec<u8>) {
    let f = &s.hal.sent[i];
    let (mh, at) = crate::mac::Header::parse(f).unwrap();
    let (h, hl) = nwk::Header::parse(&f[at..]).unwrap();
    let mut frame = f[at..].to_vec();
    let aux = nwk::parse_aux(&frame, hl).unwrap();
    let len = nwk::unsecure(&crate::aes::Aes128::new(&[0; 16]), &aux, &mut frame, hl).unwrap();
    (mh, h, frame[hl + nwk::AUX_LEN..hl + nwk::AUX_LEN + len].to_vec())
}

fn answer(s: &mut Stack<Scripted>, mac_src: u16, src: u16, p: &[u8]) {
    let h = nwk::Header::new(nwk::FRAME_CMD, 0x0042, src, 1, 7);
    s.on_timeout_response(&h, mac_src, p);
}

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
