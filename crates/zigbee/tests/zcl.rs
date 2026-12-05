#![cfg(any(feature = "eui64", feature = "sender-check"))]

use crate::application::Rig;
use crate::sim::*;
use zigbee::hal::Hal;
use zigbee::nwk;
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, Peer, Request, Status, ZclCommand};
use std::cell::RefCell;
use zigbee::util::Long;
use zigbee_sim::rig::EXT;

const EP: u8 = 5;
const CLUSTER: u16 = 0xFC01;
const OTHER_CLUSTER: u16 = 0xFC02;
const ADDRESS: u16 = 0x0010;
const COUNT: u16 = 0x0011;
const STATES: u16 = 0x0012;
const T_ARRAY: u8 = 0x48;
const T_STRING: u8 = 0x42;
const READ_ONLY: u8 = 0x88;
const T_EUI64: u8 = 0xF0;
const T_U8: u8 = 0x20;
const T_U32: u8 = 0x23;
const SUCCESS: u8 = 0x00;
const INVALID_DATA_TYPE: u8 = 0x8D;
const NOT_AUTHORIZED: u8 = 0x7E;
const ZDO_NOT_AUTHORIZED: u8 = 0x8D;
const STRANGER: u16 = 0x7C7C;
const KEPT: u64 = 0x0011_2233_4455_6677;

static ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: 0x0104, device_id: 0x0402, device_version: 0, in_clusters: &[CLUSTER, OTHER_CLUSTER], out_clusters: &[] }];

#[derive(Default)]
struct Guarded {
    address: u64,
    count: u8,
    only: Option<u64>,
    asked: RefCell<Vec<(u8, u16, Request, Peer)>>,
    written_by: Vec<Option<Peer>>,
    commands: Vec<u16>,
}

impl Application for Guarded {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, _mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if ep == EP && (cluster == CLUSTER || cluster == OTHER_CLUSTER) {
            each(ADDRESS, AttrInfo { ty: T_EUI64, writable: true, reportable: false });
            each(COUNT, AttrInfo { ty: T_U8, writable: true, reportable: false });
            each(STATES, AttrInfo { ty: T_ARRAY, writable: false, reportable: false });
        }
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        match at.id {
            ADDRESS => out.bytes(&self.address.to_le_bytes()),
            STATES => out.bytes(&states()),
            _ => out.u8(self.count),
        }
    }

    fn write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, value: &[u8]) {
        self.written_by.push(cx.sender());
        match at.id {
            ADDRESS => self.address = u64::from_le_bytes(value.try_into().unwrap()),
            _ => self.count = value[0],
        }
    }

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        self.commands.push(c.src);
        Some(Status::SUCCESS)
    }

    fn accepts(&self, ep: u8, cluster: u16, request: Request, from: Peer) -> bool {
        self.asked.borrow_mut().push((ep, cluster, request, from));
        cluster != CLUSTER || self.only.is_none_or(|only| from.ext == Some(only))
    }
}

#[cfg(feature = "sender-check")]
fn asked(rig: &Rig<Guarded>) -> Vec<(u8, u16, Request, Peer)> {
    rig.stack.app().asked.take()
}

fn write(rig: &mut Rig<Guarded>, cluster: u16, record: &[u8]) -> Vec<u8> {
    let rsp = rig.asked(EP, cluster, 0x00, 0x02, record);
    assert_eq!(rsp.len(), 1, "one Write Attributes Response");
    assert_eq!(rsp[0].1[1], 0x04);
    rsp[0].1[2..].to_vec()
}

fn record(id: u16, ty: u8, value: &[u8]) -> Vec<u8> {
    [&id.to_le_bytes()[..], &[ty], value].concat()
}

#[cfg(feature = "eui64")]
#[test]
fn an_eui64_attribute_is_read_written_and_refused_with_a_wrong_length() {
    let mut rig = Rig::joined(Guarded::default());
    let value = 0x00124B00_1122_3344u64;
    assert_eq!(write(&mut rig, CLUSTER, &record(ADDRESS, T_EUI64, &value.to_le_bytes())), [SUCCESS], "ZCL8 2.6.2: EUI64 is 8 octets");
    assert_eq!(rig.stack.app().address, value);
    let read = rig.asked(EP, CLUSTER, 0x00, 0x00, &ADDRESS.to_le_bytes());
    assert_eq!(read[0].1[1..], [&[0x01][..], &ADDRESS.to_le_bytes(), &[SUCCESS, T_EUI64], &value.to_le_bytes()].concat(), "Read Attributes Response with the type and the 8 octets");
    let short = record(ADDRESS, T_EUI64, &KEPT.to_le_bytes()[..7]);
    assert_eq!(write(&mut rig, CLUSTER, &short), [INVALID_DATA_TYPE, 0x10, 0x00], "seven octets: the record is cut short");
    assert_eq!(write(&mut rig, CLUSTER, &record(ADDRESS, T_U32, &[1, 2, 3, 4])), [INVALID_DATA_TYPE, 0x10, 0x00], "another type");
    let both = [record(ADDRESS, T_EUI64, &KEPT.to_le_bytes()), record(COUNT, T_U8, &[9])].concat();
    assert_eq!(write(&mut rig, CLUSTER, &both), [SUCCESS], "the record after an EUI64 is read at the right place");
    assert_eq!((rig.stack.app().address, rig.stack.app().count), (KEPT, 9));
}

#[cfg(feature = "sender-check")]
fn end_device(app: Guarded) -> Rig<Guarded> {
    let net = Net::new();
    let port = net.air.borrow_mut().add_port(EXT);
    let node = zigbee::stack::NodeInfo { role: zigbee::mac::Role::EndDevice { rx_on_when_idle: true }, mains_powered: true, ..IDENTITY };
    let stack = zigbee::stack::Stack::with(zigbee_sim::rig::hal(&net, port), node, |_| app);
    let mut rig = Rig { net, port, stack, seq: 0x80 };
    for _ in 0..20_000 {
        if rig.stack.state() == zigbee::stack::State::Up && rig.net.coord.devices.iter().any(|d| d.ext == EXT && d.announced && d.verified) {
            return rig;
        }
        rig.run(1);
    }
    panic!("the end device did not join");
}

#[cfg(feature = "sender-check")]
fn from(rig: &mut Rig<Guarded>, src: u16, cluster: u16, zcl: &[u8]) {
    let aps = rig.net.coord.aps_frame(0x40, EP, cluster, 0x0104, 1, zcl);
    let mut h = rig.net.coord.header(nwk::FRAME_DATA, rig.short(), 30);
    h.src = src;
    rig.net.coord.nwk_send(h, &aps, None);
    rig.run(100);
}

#[cfg(feature = "sender-check")]
fn default_responses_to(rig: &Rig<Guarded>, dst: u16, since: u32) -> Vec<(u16, u8, u8)> {
    let at_cluster = 2;
    let frames = rig.net.nwk_sent_by(rig.port, since).into_iter().filter(|(_, h, p)| h.frame_type == nwk::FRAME_DATA && h.dst == dst && p.len() > at_cluster + 10 && p[0] & 3 == 0 && p[at_cluster + 8] == 0x0B);
    let mut seen = Vec::new();
    frames.filter(|(_, h, _)| !seen.contains(&h.seq) && { seen.push(h.seq); true }).map(|(_, _, p)| (u16::from_le_bytes([p[at_cluster], p[at_cluster + 1]]), p[at_cluster + 9], p[at_cluster + 10])).collect()
}

#[cfg(feature = "sender-check")]
#[test]
fn the_application_is_asked_about_each_command_and_its_refusal_is_not_authorized() {
    let mut rig = end_device(Guarded { only: Some(COORD_EXT), ..Guarded::default() });
    let _ = asked(&rig);
    let since = rig.net.now();
    from(&mut rig, STRANGER, CLUSTER, &[0x01, 0x41, 0x07]);
    from(&mut rig, STRANGER, CLUSTER, &[0x00, 0x42, 0x02, 0x11, 0x00, T_U8, 5]);
    from(&mut rig, STRANGER, OTHER_CLUSTER, &[0x01, 0x43, 0x07]);
    from(&mut rig, 0x0000, CLUSTER, &[0x01, 0x44, 0x07]);
    let stranger = Peer { short: STRANGER, ep: 1, ext: None };
    let coordinator = Peer { short: 0x0000, ep: 1, ext: Some(COORD_EXT) };
    assert_eq!(
        asked(&rig),
        [(EP, CLUSTER, Request::Command(0x07), stranger), (EP, CLUSTER, Request::Global(0x02), stranger), (EP, OTHER_CLUSTER, Request::Command(0x07), stranger), (EP, CLUSTER, Request::Command(0x07), coordinator)],
        "the node as the core knows it: the Trust Center's IEEE address for 0x0000, none for a stranger"
    );
    assert_eq!(rig.stack.app().commands, [STRANGER, 0x0000], "the refused command never reaches the application");
    assert_eq!(rig.stack.app().count, 0, "nor the refused write");
    assert_eq!(default_responses_to(&rig, STRANGER, since), [(CLUSTER, 0x07, NOT_AUTHORIZED), (CLUSTER, 0x02, NOT_AUTHORIZED), (OTHER_CLUSTER, 0x07, SUCCESS)], "ZCL8 2.6.3");
}

#[cfg(feature = "sender-check")]
#[test]
fn the_sender_of_a_write_is_known_to_the_application_and_none_outside_a_frame() {
    let mut rig = Rig::joined(Guarded::default());
    assert_eq!(write(&mut rig, CLUSTER, &record(COUNT, T_U8, &[3])), [SUCCESS]);
    assert_eq!(rig.stack.app().written_by, [Some(Peer { short: 0x0000, ep: 1, ext: Some(COORD_EXT) })]);
    assert_eq!(rig.stack.with_app(|_, cx| (cx.sender(), cx.short_of(COORD_EXT), cx.ext_of(0x0000), cx.ext_of(STRANGER))), (None, Some(0x0000), Some(COORD_EXT), None));
}

#[cfg(feature = "sender-check")]
fn bind_request(cluster: u16) -> Vec<u8> {
    [&EXT.to_le_bytes()[..], &[EP], &cluster.to_le_bytes(), &[3], &COORD_EXT.to_le_bytes(), &[1]].concat()
}

#[cfg(feature = "sender-check")]
#[test]
fn a_bind_the_application_refuses_is_not_authorized_and_leaves_the_table() {
    let mut rig = Rig::joined(Guarded { only: Some(KEPT), ..Guarded::default() });
    let _ = asked(&rig);
    assert_eq!(rig.zdo(0x0021, &bind_request(CLUSTER)), [ZDO_NOT_AUTHORIZED], "R22 2.4.4.3.2, ZCL8 8.2.2.1.3");
    assert_eq!(rig.zdo(0x0022, &bind_request(CLUSTER)), [ZDO_NOT_AUTHORIZED]);
    assert!(!rig.stack.with_app(|_, cx| cx.has_binding(EP, CLUSTER)), "no binding stored");
    let coordinator = Peer { short: 0x0000, ep: 0, ext: Some(COORD_EXT) };
    assert_eq!(asked(&rig), [(EP, CLUSTER, Request::Bind, coordinator), (EP, CLUSTER, Request::Unbind, coordinator)]);
    assert_eq!(rig.zdo(0x0021, &bind_request(OTHER_CLUSTER)), [SUCCESS], "another cluster");
    assert!(rig.stack.with_app(|_, cx| cx.has_binding(EP, OTHER_CLUSTER)));
}

#[cfg(feature = "sender-check")]
#[test]
fn a_bind_too_short_to_name_its_cluster_is_not_asked_about_and_not_answered() {
    let mut rig = Rig::joined(Guarded { only: Some(KEPT), ..Guarded::default() });
    let _ = asked(&rig);
    let short = rig.short();
    rig.net.coord.zdo(short, 0x0021, &bind_request(CLUSTER)[..10]);
    rig.run(100);
    assert_eq!(asked(&rig), [], "no cluster to ask about");
    assert!(rig.net.coord.last_zdo(short, 0x8021).is_none(), "no Bind_rsp to a Bind_req (R22 2.4.3.2.2) too short to be read");
}

#[cfg(feature = "sleepy")]
#[test]
fn polling_bounded_by_the_application_is_never_longer_than_the_bound() {
    let mut rig = Rig::joined(Guarded::default());
    let now = rig.net.now();
    rig.stack.set_poll(zigbee::stack::PollRate { long_ms: 60_000, short_ms: 9_000 });
    assert_eq!(rig.stack.poll_interval(now + 1_000_000), Some(60_000));
    rig.stack.with_app(|_, cx| cx.poll_at_most(Some(7_000)));
    assert_eq!(rig.stack.poll_interval(now + 1_000_000), Some(7_000));
    rig.stack.stay_awake(zigbee::stack::Holder::App, 10_000);
    assert_eq!(rig.stack.poll_interval(rig.net.now()), Some(7_000), "the short period as well");
    rig.stack.with_app(|_, cx| cx.poll_at_most(None));
    assert_eq!(rig.stack.poll_interval(rig.net.now()), Some(9_000));
}

#[test]
fn the_application_asks_for_the_address_of_a_node_by_a_broadcast_nwk_addr_req() {
    let mut rig = Rig::joined(Guarded::default());
    assert_eq!(rig.stack.basic(), None, "an application without Basic (Application::basic by default)");
    rig.net.coord.zdo_rx.clear();
    rig.stack.with_app(|_, cx| cx.ask_address(KEPT));
    rig.run(100);
    let short = rig.short();
    let asked: Vec<Vec<u8>> = rig.net.coord.zdo_rx.iter().filter(|(s, c, _)| *s == short && *c == 0x0000).map(|e| e.2[1..].to_vec()).collect();
    assert_eq!(asked, [[&KEPT.to_le_bytes()[..], &[0, 0]].concat()], "NWK_addr_req of that IEEE address, a single device's answer from index 0 (R22 2.4.3.1.1)");
}

#[test]
fn the_application_sees_the_join_and_the_parent_as_the_stack_does() {
    let rig = end_device(Guarded::default());
    let stack = (rig.stack.join_link_key_type(), rig.stack.parent_information(), rig.stack.end_device_timeout());
    let mut rig = rig;
    assert_eq!(rig.stack.with_app(|_, cx| (cx.join_link_key_type(), cx.parent_information(), cx.end_device_timeout())), stack);
    assert!(stack.0.is_some(), "joined with a key of a known type (BDB 5.3.2, bdbNodeJoinLinkKeyType)");
}

fn states() -> Vec<u8> {
    let mut v = vec![T_STRING, 2, 0];
    for t in ["On", "Off"] {
        v.push(t.len() as u8);
        v.extend_from_slice(t.as_bytes());
    }
    v
}

#[test]
fn an_array_of_strings_is_read_and_a_write_of_it_is_read_only_and_skipped_whole() {
    let mut rig = Rig::joined(Guarded::default());
    let read = rig.asked(EP, CLUSTER, 0x00, 0x00, &STATES.to_le_bytes());
    assert_eq!(read[0].1[1..], [&[0x01][..], &STATES.to_le_bytes(), &[SUCCESS, T_ARRAY], &states()].concat(), "ZCL8 2.6.2: element type, two-octet count, the elements");
    let both = [record(STATES, T_ARRAY, &states()), record(COUNT, T_U8, &[7])].concat();
    assert_eq!(write(&mut rig, CLUSTER, &both), [READ_ONLY, 0x12, 0x00], "READ_ONLY for the array, and the record after it read at the right place");
    assert_eq!(rig.stack.app().count, 7);
    let short = record(STATES, T_ARRAY, &states()[..6]);
    assert_eq!(write(&mut rig, CLUSTER, &short), [INVALID_DATA_TYPE, 0x12, 0x00], "an array cut short");
}

#[test]
fn a_long_string_an_absent_array_and_an_array_of_arrays_in_a_write_are_skipped_whole_or_end_it() {
    let mut rig = Rig::joined(Guarded::default());
    let long = record(STATES, 0x44, &[3, 0, b'a', b'b', b'c']);
    let absent = record(STATES, T_ARRAY, &[T_STRING, 0xFF, 0xFF]);
    let both = [long, absent, record(COUNT, T_U8, &[9])].concat();
    assert_eq!(write(&mut rig, CLUSTER, &both), [INVALID_DATA_TYPE, 0x12, 0x00, READ_ONLY, 0x12, 0x00], "a long string and an array of no elements (count 0xFFFF) skipped by their lengths");
    assert_eq!(rig.stack.app().count, 9, "the record after them read at the right place");
    let nested = record(STATES, T_ARRAY, &[T_ARRAY, 1, 0, T_STRING, 0, 0]);
    assert_eq!(write(&mut rig, CLUSTER, &nested), [INVALID_DATA_TYPE, 0x12, 0x00], "an array of arrays is not taken");
}
