#![cfg(feature = "zcl-client")]

use crate::application::Rig;
use crate::sim::rig::EXT;
use crate::sim::*;
use zigbee::hal::Hal;
use zigbee::nwk;
use zigbee::stack::client::{self, Direction};
#[cfg(feature = "sleepy")]
use zigbee::mac;
use zigbee::mac::Role;
use zigbee::stack::{Application, Attr, AttrInfo, CommissioningStatus, Cx, Dest, Endpoint, Event, Handle, NodeInfo, Outcome, SendError, SendOptions, Stack, State, Status, ZclCommand};
use zigbee::util::Long;

const EP: u8 = 1;
const ON_OFF: u16 = 0x0006;
const LEVEL: u16 = 0x0008;
const SCENES: u16 = 0x0005;
const IDENTIFY: u16 = 0x0003;
const COLOR: u16 = 0x0300;
const TOGGLE: u8 = 0x02;
const GROUP: u16 = 0x2B2B;
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: 0x0104, device_id: 0x0000, device_version: 1, in_clusters: &[0x0000], out_clusters: &[ON_OFF, LEVEL, SCENES, IDENTIFY] }];
const IDENTIFY_BOTH: [Endpoint; 1] = [Endpoint { in_clusters: &[0x0000, IDENTIFY], ..ENDPOINTS[0] }];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Heard {
    Sent(Handle, Outcome),
    DefaultResponse(Handle, u8, Status),
    Response(Handle, u16, u8, bool, Vec<u8>),
    Unanswered(Handle),
    Bound(u8, u16),
}

#[derive(Default)]
pub(crate) struct Switch {
    pub(crate) heard: Vec<Heard>,
    pub(crate) commands: Vec<(u16, u8, bool, Vec<u8>)>,
    pub(crate) toggles_on: Option<(u16, u16)>,
    pub(crate) toggled: Option<Handle>,
    pub(crate) identify_server: bool,
}

impl Application for Switch {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        if self.identify_server { IDENTIFY_BOTH.get(index) } else { ENDPOINTS.get(index) }.copied()
    }

    fn attributes(&self, _ep: u8, _cluster: u16, _mfr: Option<u16>, _each: &mut dyn FnMut(u16, AttrInfo)) {}

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _out: &mut Long) {}

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        self.commands.push((c.cluster, c.id, c.to_client, c.payload.to_vec()));
        if let Some((_, await_ms)) = self.toggles_on.filter(|(cluster, _)| *cluster == c.cluster) {
            self.toggled = cx.send(EP, Dest::Node { short: 0x0000, ep: 1 }, ON_OFF, TOGGLE, &[], SendOptions { await_ms, ..SendOptions::default() }).ok();
        }
        Some(Status::SUCCESS)
    }

    fn event<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, event: Event<'_>) {
        let heard = match event {
            Event::Sent { handle, outcome } => Heard::Sent(handle, outcome),
            Event::DefaultResponse { handle, command, status } => Heard::DefaultResponse(handle, command, status),
            Event::Response { handle, frame } => Heard::Response(handle, frame.cluster, frame.id, frame.global, frame.payload.to_vec()),
            Event::Unanswered { handle } => Heard::Unanswered(handle),
            Event::Bound { ep, cluster } => Heard::Bound(ep, cluster),
            _ => return,
        };
        self.heard.push(heard);
    }
}

pub(crate) fn send(rig: &mut Rig<Switch>, to: Dest, cluster: u16, command: u8, payload: &[u8], options: SendOptions) -> Result<Handle, SendError> {
    rig.stack.with_app(|_, cx| cx.send(EP, to, cluster, command, payload, options))
}

#[cfg(feature = "router")]
fn ext_of(net: &Net, n: usize) -> u64 {
    net.air.borrow().ports[net.nodes[n].id].ext
}

pub(crate) fn bind_node(rig: &mut Rig<Switch>, cluster: u16, ext: u64) -> u8 {
    let mut p = EXT.to_le_bytes().to_vec();
    p.push(EP);
    p.extend_from_slice(&cluster.to_le_bytes());
    p.push(3);
    p.extend_from_slice(&ext.to_le_bytes());
    p.push(1);
    rig.zdo(0x0021, &p)[0]
}

fn bind_group(rig: &mut Rig<Switch>, cluster: u16, group: u16) -> u8 {
    let mut p = EXT.to_le_bytes().to_vec();
    p.push(EP);
    p.extend_from_slice(&cluster.to_le_bytes());
    p.push(1);
    p.extend_from_slice(&group.to_le_bytes());
    rig.zdo(0x0021, &p)[0]
}

#[cfg(feature = "router")]
fn add_to_group(rig: &mut Rig<Switch>, n: usize, group: u16) {
    let short = rig.net.nodes[n].short();
    let g = group.to_le_bytes();
    rig.net.coord.zcl(short, 0x0004, 0x01, 0x00, &[g[0], g[1], 0]);
    rig.run(300);
    assert!(rig.net.coord.last_zcl(short, 0x0004, 0x00).is_some_and(|f| f[3] == 0x00), "bulb {n} added to the group");
}

pub(crate) struct Aps {
    #[cfg(feature = "router")]
    pub(crate) group: Option<u16>,
    pub(crate) dst: u16,
    pub(crate) cluster: u16,
    pub(crate) zcl: Vec<u8>,
}

pub(crate) fn sent_frames(rig: &Rig<Switch>, since: u32) -> Vec<Aps> {
    let mut seqs = Vec::new();
    let mut out = Vec::new();
    for (_, h, p) in rig.net.nwk_sent_by(rig.port, since) {
        if h.frame_type != nwk::FRAME_DATA || h.src != rig.short() || p.first().is_none_or(|fc| fc & 3 != 0) || seqs.contains(&h.seq) {
            continue;
        }
        let group = p[0] & 0x0C == 0x0C;
        let at = if group { 3 } else { 2 };
        let cluster = u16::from_le_bytes([p[at], p[at + 1]]);
        if p.len() < at + 6 || u16::from_le_bytes([p[at + 2], p[at + 3]]) != 0x0104 {
            continue;
        }
        seqs.push(h.seq);
        out.push(Aps {
            #[cfg(feature = "router")]
            group: group.then(|| u16::from_le_bytes([p[1], p[2]])),
            dst: h.dst,
            cluster,
            zcl: p[at + 6..].to_vec(),
        });
    }
    out
}

#[cfg(feature = "router")]
fn switch_with_bulbs(bulbs: usize) -> (Rig<Switch>, Vec<usize>) {
    let mut rig = Rig::joined(Switch::default());
    let n: Vec<usize> = (0..bulbs).map(|_| rig.net.join_node()).collect();
    rig.run(32_000);
    (rig, n)
}

#[cfg(feature = "router")]
#[test]
fn a_bound_switch_sends_toggle_to_every_binding_of_the_cluster() {
    let (mut rig, n) = switch_with_bulbs(2);
    let (a, b) = (n[0], n[1]);
    let (ext_a, ext_b) = (ext_of(&rig.net, a), ext_of(&rig.net, b));
    assert_eq!(bind_node(&mut rig, ON_OFF, ext_a), 0x00);
    assert_eq!(bind_group(&mut rig, ON_OFF, GROUP), 0x00);
    assert_eq!(bind_node(&mut rig, LEVEL, ext_b), 0x00);
    add_to_group(&mut rig, b, GROUP);
    let (on_a, on_b) = (rig.net.nodes[a].on, rig.net.nodes[b].on);
    rig.stack.app_mut().heard.clear();
    let since = rig.net.now();
    let handle = send(&mut rig, Dest::Bindings, ON_OFF, TOGGLE, &[], SendOptions::default()).expect("sent");
    rig.run(500);
    let frames = sent_frames(&rig, since);
    let to: Vec<(Option<u16>, u16, u16, u8)> = frames.iter().map(|f| (f.group, f.dst, f.cluster, f.zcl[2])).collect();
    assert_eq!(to, [(None, rig.net.nodes[a].short(), ON_OFF, TOGGLE), (Some(GROUP), nwk::BROADCAST_RX_ON, ON_OFF, TOGGLE)], "one frame to the bulb, one to the group, none of Level");
    assert!(frames.iter().all(|f| f.zcl[1] == handle.seq()), "one transaction for both");
    assert_eq!((rig.net.nodes[a].on, rig.net.nodes[b].on), (!on_a, !on_b), "both bulbs toggled");
    assert_eq!(rig.stack.app().heard, [Heard::Sent(handle, Outcome::Delivered)], "one Sent for the frames of one send");
}

#[cfg(feature = "router")]
#[test]
fn a_command_to_a_group_reaches_the_bulbs_of_that_group() {
    let (mut rig, n) = switch_with_bulbs(3);
    add_to_group(&mut rig, n[0], GROUP);
    add_to_group(&mut rig, n[1], GROUP);
    let before: Vec<bool> = n.iter().map(|&i| rig.net.nodes[i].on).collect();
    let since = rig.net.now();
    let handle = send(&mut rig, Dest::Group(GROUP), ON_OFF, TOGGLE, &[], SendOptions::default()).expect("sent");
    rig.run(500);
    let frames = sent_frames(&rig, since);
    assert_eq!(frames.iter().map(|f| (f.group, f.cluster)).collect::<Vec<_>>(), [(Some(GROUP), ON_OFF)], "one group frame");
    let after: Vec<bool> = n.iter().map(|&i| rig.net.nodes[i].on).collect();
    assert_eq!(after, [!before[0], !before[1], before[2]], "the two bulbs of the group toggled, the third not");
    assert_eq!(rig.stack.app().heard.last(), Some(&Heard::Sent(handle, Outcome::Delivered)));
}

#[test]
fn the_frame_says_client_to_server_and_counts_its_transactions() {
    let mut rig = Rig::joined(Switch::default());
    let coordinator = Dest::Node { short: 0x0000, ep: 1 };
    let mut seqs = Vec::new();
    for (options, header) in [
        (SendOptions::default(), vec![0x01]),
        (SendOptions { disable_default_response: true, ..SendOptions::default() }, vec![0x11]),
        (SendOptions { manufacturer: Some(0x1234), ..SendOptions::default() }, vec![0x05, 0x34, 0x12]),
        (SendOptions { manufacturer: Some(0x1234), disable_default_response: true, ..SendOptions::default() }, vec![0x15, 0x34, 0x12]),
    ] {
        let since = rig.net.now();
        let handle = send(&mut rig, coordinator, LEVEL, 0x04, &[200, 5, 0, 0, 0], options).expect("sent");
        rig.run(100);
        let frames = sent_frames(&rig, since);
        assert_eq!(frames.len(), 1);
        let mut expected = header.clone();
        expected.extend_from_slice(&[handle.seq(), 0x04, 200, 5, 0, 0, 0]);
        assert_eq!(frames[0].zcl, expected, "{options:?}");
        assert_eq!((frames[0].dst, frames[0].cluster), (0x0000, LEVEL));
        seqs.push(handle.seq());
    }
    assert!(seqs.windows(2).all(|w| w[1] == w[0].wrapping_add(1)), "a new transaction number for each: {seqs:?}");
    let mut last = *seqs.last().unwrap();
    let mut wrapped = false;
    for _ in 0..260 {
        let seq = send(&mut rig, coordinator, ON_OFF, TOGGLE, &[], SendOptions::default()).expect("sent").seq();
        assert_eq!(seq, last.wrapping_add(1));
        wrapped |= (last, seq) == (255, 0);
        last = seq;
        rig.run(5);
    }
    assert!(wrapped, "255 is followed by 0");
}

#[test]
fn without_a_binding_nothing_is_sent_and_the_application_is_told() {
    let mut rig = Rig::joined(Switch::default());
    assert_eq!(bind_group(&mut rig, LEVEL, GROUP), 0x00);
    rig.stack.app_mut().heard.clear();
    let since = rig.net.now();
    assert_eq!(send(&mut rig, Dest::Bindings, ON_OFF, TOGGLE, &[], SendOptions::default()), Err(SendError::NoBinding));
    rig.run(500);
    assert!(sent_frames(&rig, since).is_empty(), "nothing sent");
    assert_eq!(rig.stack.app().heard, [], "no event: the error is the answer");
    let seq = send(&mut rig, Dest::Bindings, LEVEL, 0x03, &[0, 0], SendOptions::default()).expect("Level is bound").seq();
    rig.run(100);
    assert_eq!(sent_frames(&rig, since).iter().map(|f| f.zcl[1]).collect::<Vec<_>>(), [seq], "the refused send took no transaction number");
}

#[test]
fn a_binding_removed_is_no_binding_of_a_send() {
    let mut rig = Rig::joined(Switch::default());
    assert_eq!(bind_node(&mut rig, ON_OFF, 0x00AB_CDEF_0000_0001), 0x00);
    let mut p = EXT.to_le_bytes().to_vec();
    p.push(EP);
    p.extend_from_slice(&ON_OFF.to_le_bytes());
    p.push(3);
    p.extend_from_slice(&0x00AB_CDEF_0000_0001u64.to_le_bytes());
    p.push(1);
    assert_eq!(rig.zdo(0x0022, &p)[0], 0x00, "unbound");
    assert_eq!(send(&mut rig, Dest::Bindings, ON_OFF, TOGGLE, &[], SendOptions::default()), Err(SendError::NoBinding), "the entry the binding left is free, not a binding");
}

#[test]
fn a_cluster_the_endpoint_does_not_list_as_output_is_refused() {
    let mut rig = Rig::new(Switch::default());
    assert_eq!(send(&mut rig, Dest::Group(GROUP), ON_OFF, TOGGLE, &[], SendOptions::default()), Err(SendError::NotJoined));
    let mut rig = Rig::joined(Switch::default());
    let since = rig.net.now();
    let to = Dest::Node { short: 0x0000, ep: 1 };
    for (ep, cluster, case) in [(EP, COLOR, "a cluster the endpoint does not have"), (EP, 0x0000, "an input cluster"), (2, ON_OFF, "an endpoint the application does not have")] {
        let refused = rig.stack.with_app(|_, cx| cx.send(ep, to, cluster, 0x00, &[], SendOptions::default()));
        assert_eq!(refused, Err(SendError::NotOutput), "{case}");
    }
    assert_eq!(send(&mut rig, to, ON_OFF, TOGGLE, &[0; 61], SendOptions::default()), Err(SendError::TooLong));
    let mfr = SendOptions { manufacturer: Some(0x1234), ..SendOptions::default() };
    assert_eq!(send(&mut rig, to, ON_OFF, TOGGLE, &[0; 59], mfr), Err(SendError::TooLong), "with a manufacturer code");
    assert!(send(&mut rig, to, ON_OFF, TOGGLE, &[0; 60], SendOptions::default()).is_ok(), "the longest payload that fits one secured frame");
    rig.run(1);
    for _ in 0..4 {
        assert!(send(&mut rig, to, ON_OFF, TOGGLE, &[], SendOptions::default()).is_ok());
    }
    assert_eq!(send(&mut rig, to, ON_OFF, TOGGLE, &[], SendOptions::default()), Err(SendError::Busy), "four transactions open until they are told");
    rig.run(1);
    assert!(send(&mut rig, to, ON_OFF, TOGGLE, &[], SendOptions::default()).is_ok(), "told in the next step");
    rig.run(100);
    assert_eq!(sent_frames(&rig, since).len(), 6);
}

#[test]
fn an_unknown_address_of_a_binding_is_asked_for_and_told() {
    let mut rig = Rig::joined(Switch::default());
    assert_eq!(bind_node(&mut rig, ON_OFF, 0x00AB_CDEF_0000_0001), 0x00);
    rig.stack.app_mut().heard.clear();
    let since = rig.net.now();
    let handle = send(&mut rig, Dest::Bindings, ON_OFF, TOGGLE, &[], SendOptions::default()).expect("sent");
    rig.run(100);
    let asked = rig.net.nwk_sent_by(rig.port, since).into_iter().filter(|(_, h, p)| h.dst == nwk::BROADCAST_RX_ON && p.get(2..4) == Some(&[0x00, 0x00][..])).count();
    assert_eq!(asked, 1, "NWK_addr_req for the binding's IEEE address");
    assert!(sent_frames(&rig, since).iter().all(|f| f.cluster != ON_OFF), "no frame without an address");
    assert_eq!(rig.stack.app().heard, [Heard::Sent(handle, Outcome::NoAddress)]);
}

#[test]
fn the_payloads_of_the_client_commands_are_those_of_zcl8() {
    let cases: [(client::Command, u16, u8, &[u8]); 15] = [
        (client::off(), ON_OFF, 0x00, &[]),
        (client::on(), ON_OFF, 0x01, &[]),
        (client::toggle(), ON_OFF, 0x02, &[]),
        (client::move_to_level(0x80, 0x0102, false), LEVEL, 0x00, &[0x80, 0x02, 0x01, 0, 0]),
        (client::move_to_level(0x80, 0x0102, true), LEVEL, 0x04, &[0x80, 0x02, 0x01, 0, 0]),
        (client::move_level(Direction::Up, 50, false), LEVEL, 0x01, &[0x00, 50, 0, 0]),
        (client::move_level(Direction::Down, 50, true), LEVEL, 0x05, &[0x01, 50, 0, 0]),
        (client::step_level(Direction::Up, 10, 0x0003, false), LEVEL, 0x02, &[0x00, 10, 0x03, 0x00, 0, 0]),
        (client::step_level(Direction::Down, 10, 0x0003, true), LEVEL, 0x06, &[0x01, 10, 0x03, 0x00, 0, 0]),
        (client::stop_level(false), LEVEL, 0x03, &[0, 0]),
        (client::stop_level(true), LEVEL, 0x07, &[0, 0]),
        (client::recall_scene(0x1234, 7, None), SCENES, 0x05, &[0x34, 0x12, 7]),
        (client::recall_scene(0x1234, 7, Some(0x0010)), SCENES, 0x05, &[0x34, 0x12, 7, 0x10, 0x00]),
        (client::identify(0x0102), IDENTIFY, 0x00, &[0x02, 0x01]),
        (client::identify(0), IDENTIFY, 0x00, &[0, 0]),
    ];
    for (c, cluster, id, payload) in cases {
        assert_eq!((c.cluster, c.id, c.payload()), (cluster, id, payload), "{c:?}");
    }
}

#[cfg(feature = "router")]
#[test]
fn the_helpers_send_what_a_bulb_takes() {
    let (mut rig, n) = switch_with_bulbs(1);
    let short = rig.net.nodes[n[0]].short();
    let to = Dest::Node { short, ep: 1 };
    for (c, on, level) in [(client::off(), false, None), (client::move_to_level(100, 0, true), true, Some(100)), (client::toggle(), false, None), (client::on(), true, None)] {
        rig.stack.with_app(|_, cx| cx.send(EP, to, c.cluster, c.id, c.payload(), SendOptions::default())).expect("sent");
        rig.run(300);
        assert_eq!(rig.net.nodes[n[0]].on, on, "{c:?}");
        if let Some(level) = level {
            assert_eq!(rig.net.nodes[n[0]].level, level, "{c:?}");
        }
    }
}

const COORDINATOR: Dest = Dest::Node { short: 0x0000, ep: 1 };
const IDENTIFY_QUERY: u8 = 0x01;
const IDENTIFY_QUERY_RESPONSE: u8 = 0x00;

fn waiting(ms: u16) -> SendOptions {
    SendOptions { await_ms: ms, ..SendOptions::default() }
}

fn from(rig: &mut Rig<Switch>, src: u16, broadcast: bool, cluster: u16, zcl: &[u8]) {
    let aps = rig.net.coord.aps_frame(if broadcast { 0x08 } else { 0x40 }, EP, cluster, 0x0104, 1, zcl);
    let dst = if broadcast { nwk::BROADCAST_RX_ON } else { rig.short() };
    let mut h = rig.net.coord.header(nwk::FRAME_DATA, dst, 30);
    h.src = src;
    rig.net.coord.nwk_send(h, &aps, None);
}

fn answered(rig: &mut Rig<Switch>, cluster: u16, zcl: &[u8]) {
    from(rig, 0x0000, false, cluster, zcl);
    rig.run(100);
}

fn replies(rig: &Rig<Switch>, since: u32, seq: u8) -> Vec<Vec<u8>> {
    sent_frames(rig, since).into_iter().filter(|f| f.zcl.get(1) == Some(&seq) && f.zcl[0] & 0x03 == 0).map(|f| f.zcl).collect()
}

#[test]
fn a_default_response_reaches_the_application_with_the_status_and_the_handle() {
    let mut rig = Rig::joined(Switch::default());
    let handle = send(&mut rig, COORDINATOR, ON_OFF, 0x40, &[0, 0], waiting(2_000)).expect("sent");
    rig.run(50);
    assert_eq!(rig.stack.app().heard, [Heard::Sent(handle, Outcome::Delivered)], "sent, not yet answered");
    let since = rig.net.now();
    answered(&mut rig, ON_OFF, &[0x18, handle.seq(), 0x0B, 0x40, 0x81]);
    assert_eq!(rig.stack.app().heard, [Heard::Sent(handle, Outcome::Delivered), Heard::DefaultResponse(handle, 0x40, Status::UNSUP_COMMAND)]);
    rig.run(3_000);
    assert_eq!(rig.stack.app().heard.len(), 2, "the transaction is closed: no Unanswered after its time");
    assert_eq!(replies(&rig, since, handle.seq()), Vec::<Vec<u8>>::new(), "a Default Response answers no Default Response (ZCL8 2.5.12.2)");
    assert_eq!(rig.stack.app().commands, [], "nor reaches command");
}

#[test]
fn a_default_response_for_another_transaction_or_from_another_node_closes_nothing() {
    let mut rig = Rig::joined(Switch::default());
    let handle = send(&mut rig, COORDINATOR, ON_OFF, 0x01, &[], waiting(1_500)).expect("sent");
    rig.run(50);
    let seq = handle.seq();
    for (src, cluster, other, case) in [(0x0000, ON_OFF, seq.wrapping_add(1), "another number"), (0x7777, ON_OFF, seq, "another sender"), (0x0000, LEVEL, seq, "another cluster")] {
        from(&mut rig, src, false, cluster, &[0x18, other, 0x0B, 0x01, 0x00]);
        rig.run(100);
        assert_eq!(rig.stack.app().heard, [Heard::Sent(handle, Outcome::Delivered)], "{case}");
    }
    from(&mut rig, 0x0000, false, ON_OFF, &[0x1A, seq, 0x0B, 0x01, 0x00]);
    rig.run(100);
    assert_eq!(rig.stack.app().heard, [Heard::Sent(handle, Outcome::Delivered)], "a frame of the reserved type 0b10 is no answer");
    from(&mut rig, 0x0000, false, ON_OFF, &[0x18, seq, 0x0B, 0x01]);
    rig.run(100);
    assert_eq!(rig.stack.app().heard, [Heard::Sent(handle, Outcome::Delivered)], "nor a Default Response cut short before its status");
    rig.run(1_500);
    assert_eq!(rig.stack.app().heard, [Heard::Sent(handle, Outcome::Delivered), Heard::Unanswered(handle)], "still open, so unanswered at its time");
    answered(&mut rig, ON_OFF, &[0x18, seq, 0x0B, 0x01, 0x00]);
    assert_eq!(rig.stack.app().heard.len(), 2, "an answer after the time is no event");
}

#[test]
fn a_cluster_command_from_a_server_reaches_command_with_its_direction() {
    let mut rig = Rig::joined(Switch::default());
    let seq = rig.send(EP, IDENTIFY, &[0x19], IDENTIFY_QUERY_RESPONSE, &[0x0A, 0x00]);
    rig.run(100);
    assert_eq!(rig.stack.app().commands, [(IDENTIFY, IDENTIFY_QUERY_RESPONSE, true, vec![0x0A, 0x00])], "without a transaction: to command, from the server");
    assert_eq!(rig.answers(IDENTIFY, 1, seq), [], "a response with Disable Default Response gets none");
    let handle = send(&mut rig, COORDINATOR, IDENTIFY, IDENTIFY_QUERY, &[], waiting(2_000)).expect("sent");
    rig.run(50);
    let since = rig.net.now();
    answered(&mut rig, IDENTIFY, &[0x19, handle.seq(), IDENTIFY_QUERY_RESPONSE, 0x05, 0x00]);
    assert_eq!(rig.stack.app().heard.last(), Some(&Heard::Response(handle, IDENTIFY, IDENTIFY_QUERY_RESPONSE, false, vec![0x05, 0x00])), "the Identify Query Response of the transaction (ZCL8 3.5.2.4.1)");
    assert_eq!(rig.stack.app().commands.len(), 1, "an answer is not a command");
    assert_eq!(replies(&rig, since, handle.seq()), Vec::<Vec<u8>>::new());
    let read = send(&mut rig, COORDINATOR, ON_OFF, 0x00, &[], waiting(2_000)).expect("sent");
    rig.run(50);
    answered(&mut rig, ON_OFF, &[0x18, read.seq(), 0x01, 0x00, 0x00, 0x00, 0x10, 0x01]);
    assert_eq!(rig.stack.app().heard.last(), Some(&Heard::Response(read, ON_OFF, 0x01, true, vec![0x00, 0x00, 0x00, 0x10, 0x01])), "a global response of the transaction");
}

#[test]
fn a_server_to_client_frame_for_a_cluster_not_listed_as_output_gets_unsupported_cluster() {
    let mut rig = Rig::joined(Switch::default());
    assert_eq!(rig.asked(EP, COLOR, 0x09, 0x00, &[]), [(EP, vec![0x10, 0x0B, 0x00, 0xC3])], "UNSUPPORTED_CLUSTER, client to server (ZCL8 2.5.12.2, 2.4.1.1.3)");
    assert_eq!(rig.asked(EP, COLOR, 0x19, 0x00, &[]), [(EP, vec![0x10, 0x0B, 0x00, 0xC3])], "an error is answered whatever the bit says");
    assert_eq!(rig.asked(EP, 0x0000, 0x09, 0x00, &[]), [(EP, vec![0x10, 0x0B, 0x00, 0xC3])], "the server side of Basic is no client of it");
    assert_eq!(rig.asked(EP, COLOR, 0x08, 0x0B, &[0x00, 0x00]), [], "a global frame of a server outside a transaction is dropped");
    let since = rig.net.now();
    from(&mut rig, 0x0000, true, COLOR, &[0x09, 0x42, 0x00]);
    rig.run(100);
    assert_eq!(replies(&rig, since, 0x42), Vec::<Vec<u8>>::new(), "the same as a broadcast: discarded without a Default Response");
    assert_eq!(rig.stack.app().commands, [], "the application is not called");
}

#[test]
fn a_command_of_the_server_side_says_server_to_client_and_takes_an_input_cluster() {
    const BASIC: u16 = 0x0000;
    let mut rig = Rig::joined(Switch::default());
    let server = SendOptions { server: true, disable_default_response: true, ..SendOptions::default() };
    assert_eq!(send(&mut rig, COORDINATOR, ON_OFF, 0x00, &[], server), Err(SendError::NotOutput), "On/Off is no input cluster of the switch");
    assert_eq!(send(&mut rig, COORDINATOR, BASIC, 0x00, &[], SendOptions::default()), Err(SendError::NotOutput), "nor Basic an output cluster");
    let since = rig.net.now();
    let handle = send(&mut rig, COORDINATOR, BASIC, 0x42, &[0x07], server).expect("sent");
    rig.run(100);
    let frames: Vec<Vec<u8>> = sent_frames(&rig, since).into_iter().filter(|f| f.cluster == BASIC).map(|f| f.zcl).collect();
    assert_eq!(frames, [vec![0x19, handle.seq(), 0x42, 0x07]], "cluster-specific, server to client, Disable Default Response (ZCL8 2.4.1.1.3)");
    let mfr = send(&mut rig, COORDINATOR, BASIC, 0x42, &[], SendOptions { server: true, manufacturer: Some(0x1234), ..SendOptions::default() }).expect("sent");
    rig.run(100);
    assert!(sent_frames(&rig, since).iter().any(|f| f.zcl == [0x0D, 0x34, 0x12, mfr.seq(), 0x42]), "with a manufacturer code");
    rig.stack.app_mut().heard.clear();
    let waiting = send(&mut rig, COORDINATOR, BASIC, 0x42, &[], SendOptions { server: true, await_ms: 2_000, ..SendOptions::default() }).expect("sent");
    rig.run(50);
    answered(&mut rig, BASIC, &[0x09, waiting.seq(), 0x05]);
    assert_eq!(rig.stack.app().heard, [Heard::Sent(waiting, Outcome::Delivered)], "a frame of a server is no answer to a server");
    answered(&mut rig, BASIC, &[0x11, waiting.seq(), 0x05, 0xAA]);
    assert_eq!(rig.stack.app().heard.last(), Some(&Heard::Response(waiting, BASIC, 0x05, false, vec![0xAA])), "a command of the client with its number is");
    assert_eq!(rig.stack.app().commands, [], "and reaches no command");
}

#[test]
fn no_default_response_answers_a_default_response() {
    let mut rig = Rig::joined(Switch::default());
    let since = rig.net.now();
    for (fc, case) in [(0x08, "outside a transaction, Disable Default Response clear"), (0x18, "outside a transaction")] {
        from(&mut rig, 0x0000, false, ON_OFF, &[fc, 0x55, 0x0B, 0x02, 0x81]);
        rig.run(100);
        assert_eq!(replies(&rig, since, 0x55), Vec::<Vec<u8>>::new(), "{case}");
    }
    let handle = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], waiting(1_000)).expect("sent");
    rig.run(50);
    answered(&mut rig, ON_OFF, &[0x08, handle.seq(), 0x0B, TOGGLE, 0x00]);
    assert_eq!(rig.stack.app().heard.last(), Some(&Heard::DefaultResponse(handle, TOGGLE, Status::SUCCESS)));
    assert_eq!(replies(&rig, since, handle.seq()), Vec::<Vec<u8>>::new(), "nor in a transaction, with the bit clear");
    let query = send(&mut rig, COORDINATOR, IDENTIFY, IDENTIFY_QUERY, &[], waiting(1_000)).expect("sent");
    rig.run(50);
    answered(&mut rig, IDENTIFY, &[0x09, query.seq(), IDENTIFY_QUERY_RESPONSE, 0x05, 0x00]);
    assert_eq!(replies(&rig, since, query.seq()), [vec![0x10, query.seq(), 0x0B, IDENTIFY_QUERY_RESPONSE, 0x00]], "but a response that asks for one gets it (ZCL8 2.5.12.2)");
}

const DEVICE_EXT: u64 = 0x00124B00_0000_5A17;

pub(crate) fn end_device(sleepy: bool) -> Rig<Switch> {
    let mut net = Net::new();
    net.coord.holds_for_sleepy = sleepy;
    let port = net.air.borrow_mut().add_port(DEVICE_EXT);
    let hal = crate::sim::rig::hal(&net, port);
    let node = NodeInfo { role: Role::EndDevice { rx_on_when_idle: !sleepy }, mains_powered: !sleepy, ..IDENTITY.node() };
    let stack = Stack::with(hal, node, |_| Switch::default());
    let mut rig = Rig { net, port, stack, seq: 0x80 };
    for _ in 0..30_000 {
        if rig.stack.state() == State::Up && rig.stack.commissioning_status() == CommissioningStatus::Success {
            break;
        }
        rig.run(1);
    }
    assert_eq!(rig.stack.state(), State::Up, "the end device joined");
    while rig.stack.fast_poll_until(rig.net.now()).is_some() {
        rig.run(1);
    }
    rig.run(12_000);
    rig.stack.app_mut().heard.clear();
    rig
}

#[test]
fn the_application_learns_that_the_parent_did_not_acknowledge() {
    let mut rig = end_device(false);
    let handle = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], SendOptions::default()).expect("sent");
    rig.run(10);
    assert_eq!(rig.stack.app().heard, [Heard::Sent(handle, Outcome::Delivered)], "acknowledged by the parent");
    let coord = rig.net.coord.id;
    rig.net.air.borrow_mut().link(rig.port, coord, 0);
    let lost = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], SendOptions::default()).expect("sent");
    rig.run(10);
    assert_eq!(rig.stack.app().heard.last(), Some(&Heard::Sent(lost, Outcome::NoAck)), "the parent out of reach");
}

#[cfg(feature = "sleepy")]
pub(crate) fn polls(rig: &Rig<Switch>, since: u32) -> Vec<u32> {
    let air = rig.net.air.borrow();
    let sent = air.log.iter().filter(|e| e.1 == rig.port && e.0 >= since).filter_map(|(at, _, f)| mac::Header::parse(f).map(|(h, off)| (*at, h, f.get(off).copied())));
    sent.filter(|(_, h, cmd)| h.frame_type == mac::FRAME_CMD && *cmd == Some(mac::CMD_DATA_REQ)).map(|(at, _, _)| at).collect()
}

#[cfg(feature = "sleepy")]
pub(crate) const RATE: zigbee::stack::PollRate = zigbee::stack::PollRate { long_ms: 5_000, short_ms: 250 };

#[cfg(feature = "sleepy")]
pub(crate) fn sleeper() -> Rig<Switch> {
    let mut rig = end_device(true);
    rig.stack.set_poll(RATE);
    rig.run(2 * RATE.long_ms);
    let before = polls(&rig, 0).len();
    while polls(&rig, 0).len() == before {
        rig.run(1);
    }
    rig.run(20);
    rig
}

#[cfg(feature = "sleepy")]
#[test]
fn an_answer_ends_the_fast_polling_and_silence_ends_it_at_the_deadline() {
    const AWAIT_MS: u32 = 2_000;
    let mut rig = sleeper();
    let sent_at = rig.net.now();
    let handle = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], waiting(AWAIT_MS as u16)).expect("sent");
    rig.run(300);
    answered(&mut rig, ON_OFF, &[0x18, handle.seq(), 0x0B, TOGGLE, 0x00]);
    let until = rig.net.now() + 2 * RATE.short_ms;
    while rig.net.now() < until && !rig.stack.app().heard.iter().any(|h| matches!(h, Heard::DefaultResponse(..))) {
        rig.run(1);
    }
    assert_eq!(rig.stack.app().heard.last(), Some(&Heard::DefaultResponse(handle, TOGGLE, Status::SUCCESS)), "the answer, held by the parent, fetched by a fast poll");
    let fetched = *polls(&rig, sent_at).last().unwrap();
    assert!(fetched - sent_at <= 300 + RATE.short_ms, "fetched by a fast poll: {:?}", polls(&rig, sent_at));
    assert!(polls(&rig, sent_at).len() >= 2, "fast polls while waiting: {:?}", polls(&rig, sent_at));
    rig.run(fetched + RATE.long_ms + 10 - rig.net.now());
    assert_eq!(polls(&rig, fetched + 1), [fetched + RATE.long_ms], "no fast poll after the answer, the next one at the long period");
    rig.run(10);
    let first = polls(&rig, 0).len();
    let sent_at = rig.net.now();
    let silent = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], waiting(AWAIT_MS as u16)).expect("sent");
    rig.run(AWAIT_MS + RATE.long_ms - 100);
    let after: Vec<u32> = polls(&rig, sent_at);
    assert!(polls(&rig, 0).len() > first + 3, "polled fast: {after:?}");
    let last_fast = after.iter().copied().filter(|at| at - sent_at <= AWAIT_MS + RATE.short_ms).max().unwrap();
    assert!(last_fast - sent_at <= AWAIT_MS + RATE.short_ms, "the last fast poll no later than the wait and one short period");
    assert!(after.iter().all(|at| *at <= last_fast || *at - last_fast >= RATE.long_ms - 1), "then slow again: {after:?}");
    assert!(rig.stack.app().heard.contains(&Heard::Unanswered(silent)), "and the application told");
}

#[cfg(feature = "sleepy")]
#[test]
fn a_command_sent_without_waiting_costs_no_poll_at_all() {
    let mut rig = sleeper();
    let last = *polls(&rig, 0).last().unwrap();
    rig.run(1_000);
    let sent_at = rig.net.now();
    let handle = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], SendOptions { disable_default_response: true, ..SendOptions::default() }).expect("sent");
    rig.run(last + RATE.long_ms - 2 - sent_at);
    assert_eq!(polls(&rig, sent_at), Vec::<u32>::new(), "no Data Request until the next of the long period");
    assert_eq!(rig.stack.app().heard, [Heard::Sent(handle, Outcome::Delivered)]);
    rig.run(10);
    assert_eq!(polls(&rig, sent_at).len(), 1, "that one comes as before");
}

#[test]
fn a_transaction_is_a_deadline_of_the_stack_until_it_is_told() {
    const AWAIT_MS: u32 = 100;
    let mut rig = Rig::joined(Switch::default());
    rig.run(1_000);
    rig.stack.app_mut().heard.clear();
    let sent_at = rig.net.now();
    let handle = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], waiting(AWAIT_MS as u16)).expect("sent");
    assert_eq!(rig.stack.next_deadline(sent_at), Some(sent_at), "the send is told in the next step");
    rig.stack.step();
    assert!(matches!(rig.stack.app().heard.as_slice(), [Heard::Sent(h, _)] if *h == handle), "told it was sent, once");
    let at = rig.stack.next_deadline(sent_at);
    assert!(at.is_some_and(|at| at.wrapping_sub(sent_at) <= AWAIT_MS), "the end of the wait for the answer is a deadline: {at:?} from {sent_at}");
    rig.net.run(AWAIT_MS);
    rig.stack.step();
    assert_eq!(rig.stack.app().heard.last(), Some(&Heard::Unanswered(handle)), "told at the deadline, in the one step it brings");
}

#[cfg(feature = "router")]
#[test]
fn a_frame_held_for_a_route_is_not_told_with_the_outcome_of_the_frame_before() {
    let mut rig = Rig::joined(Switch::default());
    rig.run(1_000);
    let short = rig.short();
    assert_eq!(rig.zdo(0x0005, &short.to_le_bytes())[0], 0x00, "an Active_EP_rsp, a data frame of the stack's own, delivered");
    rig.stack.app_mut().heard.clear();
    let held = send(&mut rig, Dest::Node { short: 0x7777, ep: 1 }, ON_OFF, TOGGLE, &[], SendOptions::default()).expect("taken");
    rig.run(10);
    assert!(!rig.stack.app().heard.contains(&Heard::Sent(held, Outcome::Delivered)), "held for a route discovery, not delivered: {}", rig.stack.app().heard.len());
}

fn toggled_and_answered_in_one_step(await_ms: u16) -> Rig<Switch> {
    let mut rig = Rig::joined(Switch { toggles_on: Some((IDENTIFY, await_ms)), ..Switch::default() });
    let probe = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], SendOptions::default()).expect("sent");
    rig.run(100);
    rig.stack.app_mut().heard.clear();
    let next = probe.seq().wrapping_add(1);
    rig.send(EP, IDENTIFY, &[0x19], IDENTIFY_QUERY_RESPONSE, &[0x0A, 0x00]);
    from(&mut rig, 0x0000, false, ON_OFF, &[0x18, next, 0x0B, TOGGLE, 0x00]);
    rig.run(100);
    assert_eq!(rig.stack.app().toggled.map(Handle::seq), Some(next), "a toggle sent from the command, in the step that brings its answer");
    rig
}

#[test]
fn a_send_that_waits_for_nothing_takes_no_answer_even_in_the_step_it_is_made_in() {
    let rig = toggled_and_answered_in_one_step(0);
    assert!(!rig.stack.app().heard.iter().any(|h| matches!(h, Heard::DefaultResponse(..))), "it waits for no answer, so the Default Response is none of its");
}

#[test]
fn an_answer_in_the_step_of_its_send_is_told_after_the_sent() {
    let rig = toggled_and_answered_in_one_step(1_000);
    let h = rig.stack.app().toggled.unwrap();
    assert_eq!(rig.stack.app().heard, [Heard::Sent(h, Outcome::Delivered), Heard::DefaultResponse(h, TOGGLE, Status::SUCCESS)]);
}

#[cfg(feature = "sleepy")]
#[test]
fn the_answer_of_a_transaction_leaves_the_polls_fast_for_the_nwk_addr_rsp_still_awaited() {
    let mut rig = sleeper();
    for dst in [COORD_EXT, 0x00AB_CDEF_0000_0001] {
        let mut p = DEVICE_EXT.to_le_bytes().to_vec();
        p.push(EP);
        p.extend_from_slice(&ON_OFF.to_le_bytes());
        p.push(3);
        p.extend_from_slice(&dst.to_le_bytes());
        p.push(1);
        let short = rig.short();
        let seq = rig.net.coord.zdo(short, 0x0021, &p);
        let bound = |rig: &Rig<Switch>| rig.net.coord.last_zdo(short, 0x8021).is_some_and(|f| f.first() == Some(&seq));
        while !bound(&rig) && rig.net.now() < 60_000_000 {
            rig.run(1);
        }
        assert_eq!(rig.net.coord.last_zdo(short, 0x8021).unwrap()[1], 0x00, "bound to {dst:016X}");
    }
    while rig.stack.fast_poll_until(rig.net.now()).is_some() {
        rig.run(1);
    }
    rig.stack.app_mut().heard.clear();
    let sent_at = rig.net.now();
    let handle = send(&mut rig, Dest::Bindings, ON_OFF, TOGGLE, &[], waiting(2_000)).expect("sent");
    rig.run(300);
    answered(&mut rig, ON_OFF, &[0x18, handle.seq(), 0x0B, TOGGLE, 0x00]);
    while rig.net.now() < sent_at + 2_000 && !rig.stack.app().heard.iter().any(|h| matches!(h, Heard::DefaultResponse(..))) {
        rig.run(1);
    }
    assert!(rig.stack.app().heard.iter().any(|h| matches!(h, Heard::DefaultResponse(..))), "answered by the coordinator");
    assert_eq!(rig.stack.fast_poll_until(rig.net.now()), Some(sent_at + 10_000), "the NWK_addr_req of the other binding, sent with the toggle, is still awaited for its 10 s");
}

#[cfg(feature = "sleepy")]
#[test]
fn the_answer_of_one_transaction_leaves_the_polls_fast_for_another_still_open() {
    let mut rig = sleeper();
    let first = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], waiting(2_000)).expect("sent");
    let second_at = rig.net.now();
    send(&mut rig, COORDINATOR, ON_OFF, 0x01, &[], waiting(5_000)).expect("sent");
    rig.run(300);
    answered(&mut rig, ON_OFF, &[0x18, first.seq(), 0x0B, TOGGLE, 0x00]);
    while rig.net.now() < second_at + 2_000 && !rig.stack.app().heard.iter().any(|h| matches!(h, Heard::DefaultResponse(..))) {
        rig.run(1);
    }
    assert!(rig.stack.app().heard.contains(&Heard::DefaultResponse(first, TOGGLE, Status::SUCCESS)), "the first answered");
    assert_eq!(rig.stack.fast_poll_until(rig.net.now()), Some(second_at + 5_000), "the second still waits for its answer, polling fast");
}

#[cfg(feature = "sleepy")]
#[test]
fn a_send_that_waits_for_an_answer_polls_for_it_100_ms_later() {
    let mut rig = sleeper();
    let sent_at = rig.net.now();
    send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], waiting(2_000)).expect("sent");
    rig.run(RATE.short_ms + 10);
    assert_eq!(polls(&rig, sent_at).first(), Some(&(sent_at + 100)), "the first poll 100 ms after the request, then every short period from it");
}

#[cfg(feature = "router")]
#[test]
fn a_send_held_for_a_route_that_waits_for_an_answer_is_told_unanswered_at_its_time() {
    let mut rig = Rig::joined(Switch::default());
    rig.run(1_000);
    rig.stack.app_mut().heard.clear();
    let held = send(&mut rig, Dest::Node { short: 0x7777, ep: 1 }, ON_OFF, TOGGLE, &[], waiting(1_000)).expect("taken");
    rig.run(1_100);
    assert_eq!(rig.stack.app().heard.last(), Some(&Heard::Unanswered(held)), "kept while it waits, though nothing was sent yet");
}

#[test]
fn an_answer_to_a_send_to_a_group_or_to_several_bindings_may_come_from_any_node() {
    const OTHER: u64 = 0x00AB_CDEF_0000_4444;
    for case in ["a group", "two nodes"] {
        let mut rig = Rig::joined(Switch::default());
        if case == "a group" {
            assert_eq!(bind_group(&mut rig, ON_OFF, GROUP), 0x00);
        } else {
            assert_eq!(bind_node(&mut rig, ON_OFF, COORD_EXT), 0x00);
            let mut annce = 0x4444u16.to_le_bytes().to_vec();
            annce.extend_from_slice(&OTHER.to_le_bytes());
            annce.push(0x8E);
            rig.net.coord.zdo(0xFFFD, 0x0013, &annce);
            rig.run(100);
            assert_eq!(bind_node(&mut rig, ON_OFF, OTHER), 0x00);
        }
        rig.stack.app_mut().heard.clear();
        let handle = send(&mut rig, Dest::Bindings, ON_OFF, TOGGLE, &[], waiting(1_000)).expect("sent");
        rig.run(50);
        answered(&mut rig, ON_OFF, &[0x18, handle.seq(), 0x0B, TOGGLE, 0x00]);
        assert!(rig.stack.app().heard.contains(&Heard::DefaultResponse(handle, TOGGLE, Status::SUCCESS)), "bound to {case}: the coordinator's answer ends it");
    }
}

#[test]
fn a_frame_in_the_direction_of_the_send_is_no_answer_even_for_a_cluster_on_both_sides() {
    let mut rig = Rig::joined(Switch { identify_server: true, ..Switch::default() });
    let handle = send(&mut rig, COORDINATOR, IDENTIFY, IDENTIFY_QUERY, &[], waiting(1_000)).expect("sent");
    rig.run(50);
    from(&mut rig, 0x0000, false, IDENTIFY, &[0x01, handle.seq(), IDENTIFY_QUERY]);
    rig.run(100);
    assert!(!rig.stack.app().heard.iter().any(|h| matches!(h, Heard::Response(..) | Heard::DefaultResponse(..))), "an Identify Query to its own Identify server, with the number of its query, answers nothing");
    assert!(rig.stack.app().commands.is_empty(), "a command of the client side, to the server, which the core serves (ZCL-09)");
    assert_eq!(rig.net.coord.last_zcl(rig.short(), IDENTIFY, 0x0B).map(|f| f[3..].to_vec()), Some(vec![IDENTIFY_QUERY, 0x00]), "answered by the Default Response of a server not identifying");
}
