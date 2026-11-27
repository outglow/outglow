#![cfg(feature = "zcl-client")]

use crate::application::{Rig, EXT};
use crate::sim::*;
use zigbee::hal::Hal;
use zigbee::nwk;
use zigbee::stack::client::{self, Direction};
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Dest, Endpoint, Event, Handle, Outcome, SendError, SendOptions, Status, ZclCommand};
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Heard {
    Sent(Handle, Outcome),
    DefaultResponse(Handle, u8, Status),
    Response(Handle, u16, u8, Vec<u8>),
    Unanswered(Handle),
    Bound(u8, u16),
}

#[derive(Default)]
pub(crate) struct Switch {
    pub(crate) heard: Vec<Heard>,
    pub(crate) commands: Vec<(u16, u8, bool, Vec<u8>)>,
}

impl Application for Switch {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, _ep: u8, _cluster: u16, _mfr: Option<u16>, _each: &mut dyn FnMut(u16, AttrInfo)) {}

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _out: &mut Long) {}

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        self.commands.push((c.cluster, c.id, c.to_client, c.payload.to_vec()));
        Some(Status::SUCCESS)
    }

    fn event<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, event: Event<'_>) {
        let heard = match event {
            Event::Sent { handle, outcome } => Heard::Sent(handle, outcome),
            Event::DefaultResponse { handle, command, status } => Heard::DefaultResponse(handle, command, status),
            Event::Response { handle, frame } => Heard::Response(handle, frame.cluster, frame.id, frame.payload.to_vec()),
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

fn bind_node(rig: &mut Rig<Switch>, cluster: u16, ext: u64) -> u8 {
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
        out.push(Aps { group: group.then(|| u16::from_le_bytes([p[1], p[2]])), dst: h.dst, cluster, zcl: p[at + 6..].to_vec() });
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
