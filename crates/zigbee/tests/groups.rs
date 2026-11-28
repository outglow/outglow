use crate::application::Rig;
use zigbee::hal::Hal;
use zigbee::mac::Role;
use zigbee::stack::groups::{self, Removed};
use zigbee::stack::zcl_codes::{self, status, ty};
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, NodeInfo, Status, ZclCommand};
use zigbee::util::Long;

const EP: u8 = 5;
const IDENTIFY: u16 = 0x0003;
const GROUPS: u16 = groups::CLUSTER;
const CLIENT_CLUSTER: u16 = 0xFC01;
const CODE: u16 = 0x1234;
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: 0x0104, device_id: 0x0051, device_version: 1, in_clusters: &[IDENTIFY, GROUPS], out_clusters: &[CLIENT_CLUSTER] }];

const A: u16 = 0x0101;
const B: u16 = 0x0202;
const C: u16 = 0x0303;

#[derive(Default)]
struct Socket {
    removed: Vec<Removed>,
}

impl Application for Socket {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if (ep, cluster, mfr) == (EP, GROUPS, None) {
            groups::attributes(each);
        }
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        assert_eq!(groups::read(at.id, out), Status::SUCCESS);
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn commands(&self, _ep: u8, cluster: u16, generated: bool) -> &[u8] {
        match cluster {
            GROUPS => groups::commands(generated),
            _ => &[],
        }
    }

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, rsp: &mut Long) -> Option<Status> {
        match (c.cluster, c.to_client) {
            (GROUPS, false) => {
                let removed = &mut self.removed;
                groups::command(cx, c, rsp, |gone| removed.push(gone))
            }
            _ => {
                c.respond(rsp, c.id);
                Some(Status::SUCCESS)
            }
        }
    }

    fn manufacturer(&self, ep: u8, cluster: u16, code: u16) -> bool {
        (ep, cluster, code) == (EP, GROUPS, CODE)
    }
}

fn ask(rig: &mut Rig<Socket>, cmd: u8, payload: &[u8]) -> Vec<Vec<u8>> {
    rig.asked(EP, GROUPS, 0x01, cmd, payload).into_iter().map(|(_, f)| f).collect()
}

fn le(g: u16) -> [u8; 2] {
    g.to_le_bytes()
}

fn answers_to_the_coordinator(rig: &Rig<Socket>) -> usize {
    let short = rig.short();
    rig.net.coord.zcl_rx.iter().filter(|(src, cluster, _)| *src == short && *cluster == GROUPS).count()
}

fn groupcast(rig: &mut Rig<Socket>, group: u16, cmd: u8, payload: &[u8]) -> usize {
    let before = answers_to_the_coordinator(rig);
    rig.net.coord.zcl_group(group, GROUPS, cmd, payload);
    rig.run(100);
    answers_to_the_coordinator(rig) - before
}

#[test]
fn the_six_commands_answer_as_zcl8_3_6_2_says_and_the_hook_hears_each_removal() {
    let mut rig = Rig::joined(Socket::default());
    let free = groups_free(&mut rig);
    assert_eq!(ask(&mut rig, groups::ADD_GROUP, &[le(A)[0], le(A)[1], 0]), [vec![0x19, 0x00, status::SUCCESS, le(A)[0], le(A)[1]]]);
    assert_eq!(ask(&mut rig, groups::ADD_GROUP, &[le(A)[0], le(A)[1], 0]), [vec![0x19, 0x00, status::SUCCESS, le(A)[0], le(A)[1]]], "again: SUCCESS");
    assert_eq!(ask(&mut rig, groups::ADD_GROUP, &[0x00, 0x00, 0]), [vec![0x19, 0x00, status::INVALID_VALUE, 0, 0]], "group 0");
    assert_eq!(ask(&mut rig, groups::ADD_GROUP, &[0xF8, 0xFF, 0]), [vec![0x19, 0x00, status::INVALID_VALUE, 0xF8, 0xFF]], "above 0xFFF7");
    assert_eq!(ask(&mut rig, groups::ADD_GROUP, &[le(B)[0], le(B)[1], 0]), [vec![0x19, 0x00, status::SUCCESS, le(B)[0], le(B)[1]]]);
    assert_eq!(ask(&mut rig, groups::VIEW_GROUP, &le(A)), [vec![0x19, 0x01, status::SUCCESS, le(A)[0], le(A)[1], 0]]);
    assert_eq!(ask(&mut rig, groups::VIEW_GROUP, &le(C)), [vec![0x19, 0x01, status::NOT_FOUND, le(C)[0], le(C)[1], 0]]);
    let all = [&[0x19, 0x02, free - 2, 2][..], &le(A), &le(B)].concat();
    assert_eq!(ask(&mut rig, groups::GET_GROUP_MEMBERSHIP, &[0]), [all]);
    let some = [&[0x19, 0x02, free - 2, 3][..], &le(B), &le(A), &le(B)].concat();
    assert_eq!(ask(&mut rig, groups::GET_GROUP_MEMBERSHIP, &[4, le(B)[0], le(B)[1], le(C)[0], le(C)[1], le(A)[0], le(A)[1], le(B)[0], le(B)[1]]), [some], "in the request's order");
    assert_eq!(ask(&mut rig, groups::GET_GROUP_MEMBERSHIP, &[1, le(C)[0], le(C)[1]]), [vec![0x19, 0x02, free - 2, 0]], "none of them, to a unicast");
    assert_eq!(ask(&mut rig, groups::REMOVE_GROUP, &le(C)), [vec![0x19, 0x03, status::NOT_FOUND, le(C)[0], le(C)[1]]]);
    assert!(rig.stack.app().removed.is_empty(), "nothing removed, no hook");
    assert_eq!(ask(&mut rig, groups::REMOVE_GROUP, &le(A)), [vec![0x19, 0x03, status::SUCCESS, le(A)[0], le(A)[1]]]);
    assert_eq!(rig.stack.app().removed, [Removed::Group(A)]);
    assert!(!rig.stack.with_app(|_, cx| cx.in_group(A)));
    assert_eq!(ask(&mut rig, groups::REMOVE_ALL_GROUPS, &[]), [vec![0x18, 0x0B, 0x04, status::SUCCESS]]);
    assert_eq!(rig.stack.app().removed, [Removed::Group(A), Removed::All]);
    assert_eq!(ask(&mut rig, groups::REMOVE_ALL_GROUPS, &[]), [vec![0x18, 0x0B, 0x04, status::SUCCESS]], "an empty table");
    assert_eq!(rig.stack.app().removed.len(), 3, "the hook again");
    assert!(rig.stack.with_app(|_, cx| cx.groups().next().is_none()));
}

fn groups_free(rig: &mut Rig<Socket>) -> u8 {
    ask(rig, groups::GET_GROUP_MEMBERSHIP, &[0])[0][2]
}

#[test]
fn a_full_table_a_short_payload_and_an_unknown_command() {
    let mut rig = Rig::joined(Socket::default());
    let free = groups_free(&mut rig) as u16;
    for g in 1..=free {
        assert_eq!(ask(&mut rig, groups::ADD_GROUP, &[le(g)[0], le(g)[1], 0])[0][2], status::SUCCESS);
    }
    assert_eq!(ask(&mut rig, groups::ADD_GROUP, &[le(C)[0], le(C)[1], 0]), [vec![0x19, 0x00, status::INSUFFICIENT_SPACE, le(C)[0], le(C)[1]]]);
    assert_eq!(ask(&mut rig, groups::GET_GROUP_MEMBERSHIP, &[0])[0][2], 0, "no capacity left");
    for (cmd, payload) in [(groups::ADD_GROUP, &[0x01][..]), (groups::VIEW_GROUP, &[]), (groups::GET_GROUP_MEMBERSHIP, &[]), (groups::GET_GROUP_MEMBERSHIP, &[2, 0x01, 0x00]), (groups::REMOVE_GROUP, &[0x01]), (groups::ADD_GROUP_IF_IDENTIFYING, &[])] {
        assert_eq!(ask(&mut rig, cmd, payload), [vec![0x18, 0x0B, cmd, status::MALFORMED_COMMAND]], "{cmd:#04x} {payload:?}");
    }
    assert_eq!(ask(&mut rig, 0x06, &[]), [vec![0x18, 0x0B, 0x06, status::UNSUP_COMMAND]]);
}

#[test]
fn add_group_if_identifying_adds_only_while_the_endpoint_identifies() {
    let mut rig = Rig::joined(Socket::default());
    assert_eq!(ask(&mut rig, groups::ADD_GROUP_IF_IDENTIFYING, &[le(A)[0], le(A)[1], 0]), [vec![0x18, 0x0B, 0x05, status::SUCCESS]]);
    assert!(!rig.stack.with_app(|_, cx| cx.in_group(A)));
    rig.stack.with_app(|_, cx| cx.identify(EP, 10));
    assert_eq!(ask(&mut rig, groups::ADD_GROUP_IF_IDENTIFYING, &[le(A)[0], le(A)[1], 0]), [vec![0x18, 0x0B, 0x05, status::SUCCESS]]);
    assert!(rig.stack.with_app(|_, cx| cx.in_group(A)));
    assert_eq!(ask(&mut rig, groups::ADD_GROUP_IF_IDENTIFYING, &[0, 0, 0]), [vec![0x18, 0x0B, 0x05, status::INVALID_VALUE]], "the status of the add");
}

#[test]
fn to_a_groupcast_only_get_group_membership_answers_and_only_with_a_group_of_the_node() {
    let mut rig = Rig::joined(Socket::default());
    ask(&mut rig, groups::ADD_GROUP, &[le(A)[0], le(A)[1], 0]);
    assert_eq!(groupcast(&mut rig, A, groups::ADD_GROUP, &[le(B)[0], le(B)[1], 0]), 0);
    assert!(rig.stack.with_app(|_, cx| cx.in_group(B)), "carried out, not answered");
    assert_eq!(groupcast(&mut rig, A, groups::VIEW_GROUP, &le(B)), 0);
    assert_eq!(groupcast(&mut rig, A, groups::GET_GROUP_MEMBERSHIP, &[1, le(C)[0], le(C)[1]]), 0, "none of the node's groups");
    assert_eq!(groupcast(&mut rig, A, groups::GET_GROUP_MEMBERSHIP, &[1, le(B)[0], le(B)[1]]), 1);
    assert_eq!(groupcast(&mut rig, A, groups::GET_GROUP_MEMBERSHIP, &[0]), 1);
    assert_eq!(groupcast(&mut rig, A, groups::REMOVE_GROUP, &le(B)), 0);
    assert!(!rig.stack.with_app(|_, cx| cx.in_group(B)));
    assert_eq!(rig.stack.app().removed, [Removed::Group(B)]);
}

#[test]
fn the_attributes_and_commands_are_those_of_the_cluster() {
    let mut rig = Rig::joined(Socket::default());
    assert_eq!(rig.asked(EP, GROUPS, 0x00, 0x00, &[0x00, 0x00, 0xFD, 0xFF]), [(EP, vec![0x18, 0x01, 0x00, 0x00, 0x00, ty::MAP8, 0x00, 0xFD, 0xFF, 0x00, ty::UINT16, 0x03, 0x00])]);
    assert_eq!(rig.asked(EP, GROUPS, 0x00, 0x02, &[0x00, 0x00, ty::MAP8, 0x80]), [(EP, vec![0x18, 0x04, status::READ_ONLY, 0x00, 0x00])]);
    assert_eq!(rig.asked(EP, GROUPS, 0x00, 0x11, &[0x00, 10]), [(EP, vec![0x18, 0x12, 0x01, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05])]);
    assert_eq!(rig.asked(EP, GROUPS, 0x00, 0x13, &[0x00, 10]), [(EP, vec![0x18, 0x14, 0x01, 0x00, 0x01, 0x02, 0x03])]);
    let mut out = Long::new();
    assert_eq!(groups::read(0x0001, &mut out), Status::UNSUPPORTED_ATTRIBUTE);
    assert!(out.is_empty());
    assert_eq!(groups::REVISION, 3);
}

#[test]
fn a_response_carries_the_manufacturer_code_and_the_direction_of_its_command() {
    let mut rig = Rig::joined(Socket::default());
    let seq = rig.send(EP, GROUPS, &[0x05, 0x34, 0x12], groups::VIEW_GROUP, &le(A));
    rig.run(100);
    assert_eq!(rig.answers(GROUPS, 3, seq), [(EP, vec![0x1D, 0x34, 0x12, seq, 0x01, status::NOT_FOUND, le(A)[0], le(A)[1], 0])]);
    let seq = rig.send(EP, CLIENT_CLUSTER, &[0x09], 0x07, &[]);
    rig.run(100);
    assert_eq!(rig.answers(CLIENT_CLUSTER, 1, seq), [(EP, vec![0x11, seq, 0x07])], "to a server: toward the server");
    assert_eq!(zcl_codes::FC_CLUSTER_RSP, 0x19);
}

#[test]
fn a_node_info_of_names_and_role_has_nothing_of_a_product() {
    const NODE: NodeInfo = NodeInfo::new("Maker", "thing", Role::EndDevice { rx_on_when_idle: false });
    assert_eq!((NODE.manufacturer, NODE.model, NODE.sw_build), ("Maker", "thing", ""));
    assert_eq!((NODE.manufacturer_code, NODE.app_version, NODE.hw_version, NODE.image_type, NODE.file_version), (0, 0, 0, 0, 0));
    assert_eq!((NODE.touchlink_master_key, NODE.install_code, NODE.mains_powered), (None, None, false));
    assert!(!NodeInfo::new("M", "m", Role::EndDevice { rx_on_when_idle: true }).mains_powered, "an end device sets mains itself");
    if let Some(router) = Role::ROUTER {
        assert!(NodeInfo::new("M", "m", router).mains_powered);
    }
}
