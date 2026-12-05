use crate::sim::*;
use zigbee::nwk;

const NWK_ADDR_REQ: u16 = 0x0000;
const NODE_DESC_REQ: u16 = 0x0002;
const POWER_DESC_REQ: u16 = 0x0003;
const SIMPLE_DESC_REQ: u16 = 0x0004;
const ACTIVE_EP_REQ: u16 = 0x0005;
const MATCH_DESC_REQ: u16 = 0x0006;
const BIND_REQ: u16 = 0x0021;
const UNBIND_REQ: u16 = 0x0022;
const MGMT_BIND_REQ: u16 = 0x0033;
const MGMT_LEAVE_REQ: u16 = 0x0034;
#[cfg(feature = "router")]
const MGMT_NWK_UPDATE_REQ: u16 = 0x0038;
const ON_OFF: u16 = 0x0006;
const LEVEL: u16 = 0x0008;

fn bulb() -> (Net, usize, u16) {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    (net, n, short)
}

fn ext_of(net: &Net, n: usize) -> u64 {
    net.air.borrow().ports[net.nodes[n].id].ext
}

fn ask(net: &mut Net, dst: u16, cluster: u16, payload: &[u8]) -> Option<Vec<u8>> {
    let src = if dst >= 0xFFF8 { net.nodes[0].short() } else { dst };
    net.coord.zdo_rx.clear();
    let seq = net.coord.zdo(dst, cluster, payload);
    net.run(300);
    let rsp = net.coord.last_zdo(src, cluster | 0x8000)?;
    assert_eq!(rsp[0], seq, "the response carries the request's sequence number");
    Some(rsp[1..].to_vec())
}

#[cfg(feature = "router")]
fn ask_a_sleeper(net: &mut Net, dst: u16, cluster: u16, payload: &[u8]) -> Option<Vec<u8>> {
    net.coord.zdo_rx.clear();
    let seq = net.coord.zdo(dst, cluster, payload);
    net.run_until(zigbee::stack::PollRate::DEFAULT.long_ms + 300, "an answer after the next poll", |net| net.coord.last_zdo(dst, cluster | 0x8000).is_some());
    let rsp = net.coord.last_zdo(dst, cluster | 0x8000)?;
    assert_eq!(rsp[0], seq, "the response carries the request's sequence number");
    Some(rsp[1..].to_vec())
}

fn bind_payload(src_ext: u64, src_ep: u8, cluster: u16, dst: &[u8]) -> Vec<u8> {
    let mut p = src_ext.to_le_bytes().to_vec();
    p.push(src_ep);
    p.extend_from_slice(&cluster.to_le_bytes());
    p.extend_from_slice(dst);
    p
}

fn unicast_dst(ext: u64, ep: u8) -> Vec<u8> {
    let mut d = vec![3];
    d.extend_from_slice(&ext.to_le_bytes());
    d.push(ep);
    d
}

#[test]
fn a_zdo_frame_without_a_sequence_number_is_dropped() {
    let (mut net, _, short) = bulb();
    for cluster in [NODE_DESC_REQ, 0x0013, 0x001F, 0x8000] {
        let aps = net.coord.aps_frame(0x00, 0, cluster, 0x0000, 0, &[]);
        net.coord.nwk_data(short, &aps);
    }
    net.run(300);
    assert!(net.coord.zdo_rx.iter().all(|(s, c, _)| *s != short || *c & 0x8000 == 0));
}

#[test]
fn descriptor_requests_about_another_device_are_device_not_found_and_only_unicast_ones_are_answered() {
    let (mut net, _, short) = bulb();
    let other = 0x1234u16.to_le_bytes();
    assert_eq!(ask(&mut net, short, NODE_DESC_REQ, &other), Some(vec![0x81, 0x34, 0x12]));
    assert_eq!(ask(&mut net, short, POWER_DESC_REQ, &other), Some(vec![0x81, 0x34, 0x12]));
    assert_eq!(ask(&mut net, short, ACTIVE_EP_REQ, &other), Some(vec![0x81, 0x34, 0x12, 0]));
    assert_eq!(ask(&mut net, short, SIMPLE_DESC_REQ, &[other[0], other[1], 1]), Some(vec![0x81, 0x34, 0x12, 0]));
    for cluster in [NODE_DESC_REQ, POWER_DESC_REQ, ACTIVE_EP_REQ] {
        assert_eq!(ask(&mut net, 0xFFFD, cluster, &other), None);
    }
}

#[test]
fn the_power_descriptor_is_mains_powered_always_on() {
    let (mut net, _, short) = bulb();
    let s = short.to_le_bytes();
    assert_eq!(ask(&mut net, short, POWER_DESC_REQ, &s), Some(vec![0x00, s[0], s[1], 0x10, 0xC1]));
}

#[cfg(feature = "router")]
#[test]
fn the_node_descriptor_is_a_router_with_the_r22_stack_revision() {
    let (mut net, _, short) = bulb();
    let s = short.to_le_bytes();
    assert_eq!(
        ask(&mut net, short, NODE_DESC_REQ, &s),
        Some(vec![0x00, s[0], s[1], 0x01, 0x40, 0x8E, 0x41, 0x11, 82, 0xFA, 0x00, 0x00, 22 << 1, 0xFA, 0x00, 0x00])
    );
}

#[cfg(feature = "router")]
#[test]
fn the_node_descriptor_of_an_end_device_has_the_end_device_logical_type_and_the_capability_of_its_role() {
    use zigbee::mac::Role;
    let sleepy = Role::EndDevice { rx_on_when_idle: false };
    let awake = Role::EndDevice { rx_on_when_idle: true };
    for (role, mains_powered, logical_type, capability) in [
        (Role::Router, true, 0x01u8, 0x8Eu8),
        (Role::Router, false, 0x01, 0x8A),
        (awake, true, 0x02, 0x8C),
        (awake, false, 0x02, 0x88),
        (sleepy, true, 0x02, 0x84),
        (sleepy, false, 0x02, 0x80),
    ] {
        let mut net = Net::new();
        net.identity = zigbee_light::Identity { role, mains_powered, ..IDENTITY };
        net.coord.holds_for_sleepy = cfg!(feature = "sleepy");
        let n = net.join_node();
        let short = net.nodes[n].short();
        let s = short.to_le_bytes();
        assert_eq!(
            ask_a_sleeper(&mut net, short, NODE_DESC_REQ, &s),
            Some(vec![0x00, s[0], s[1], logical_type, 0x40, capability, 0x41, 0x11, 82, 0xFA, 0x00, 0x00, 22 << 1, 0xFA, 0x00, 0x00]),
            "{role:?} {mains_powered}"
        );
    }
}

#[test]
fn a_broadcast_simple_descriptor_request_for_a_missing_endpoint_is_not_answered_but_one_for_the_light_is() {
    let (mut net, _, short) = bulb();
    let s = short.to_le_bytes();
    assert_eq!(ask(&mut net, 0xFFFD, SIMPLE_DESC_REQ, &[s[0], s[1], 0]), None);
    assert_eq!(ask(&mut net, 0xFFFD, SIMPLE_DESC_REQ, &[s[0], s[1], 1]).unwrap()[..6], [0x00, s[0], s[1], 26 - 2 * [0x0B05, 0x0004, 0x1000, 0x0019].into_iter().filter(|c| !listed(*c)).count() as u8, 1, 0x04]);
}

#[test]
fn match_descriptor_lists_the_light_serving_the_clusters() {
    let (mut net, _, short) = bulb();
    let s = short.to_le_bytes();
    let req = |about: [u8; 2], profile: u16, clusters: &[u16]| {
        let mut p = about.to_vec();
        p.extend_from_slice(&profile.to_le_bytes());
        p.push(clusters.len() as u8);
        for c in clusters {
            p.extend_from_slice(&c.to_le_bytes());
        }
        p.push(0);
        p
    };
    assert_eq!(ask(&mut net, short, MATCH_DESC_REQ, &req(s, 0x0104, &[ON_OFF])), Some(vec![0x00, s[0], s[1], 1, 1]));
    assert_eq!(ask(&mut net, short, MATCH_DESC_REQ, &req(s, 0xFFFF, &[0x0010, LEVEL, 0x000D])), Some(vec![0x00, s[0], s[1], 1, 1]));
    assert_eq!(ask(&mut net, short, MATCH_DESC_REQ, &req([0xFD, 0xFF], 0x0104, &[LEVEL])), Some(vec![0x00, s[0], s[1], 1, 1]));
    assert_eq!(ask(&mut net, short, MATCH_DESC_REQ, &req(s, 0x0109, &[ON_OFF])), Some(vec![0x00, s[0], s[1], 0]));
    assert_eq!(ask(&mut net, short, MATCH_DESC_REQ, &req([0x34, 0x12], 0x0104, &[ON_OFF])), Some(vec![0x00, s[0], s[1], 0]));
    assert_eq!(ask(&mut net, short, MATCH_DESC_REQ, &req(s, 0x0104, &[0x0B04])), Some(vec![0x00, s[0], s[1], 0]));
    assert_eq!(ask(&mut net, 0xFFFD, MATCH_DESC_REQ, &req([0xFD, 0xFF], 0x0104, &[0x0B04])), None);
    assert_eq!(ask(&mut net, 0xFFFD, MATCH_DESC_REQ, &req([0xFD, 0xFF], 0x0104, &[ON_OFF])), Some(vec![0x00, s[0], s[1], 1, 1]));
    assert_eq!(ask(&mut net, short, MATCH_DESC_REQ, &[s[0], s[1], 0x04, 0x01, 2, 0x06, 0x00]), None);
}

#[test]
fn bind_requests_are_checked_against_the_spec_statuses() {
    let (mut net, n, short) = bulb();
    let me = ext_of(&net, n);
    let coord = unicast_dst(COORD_EXT, 1);
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, ON_OFF, &[2, 0x34, 0x12])), Some(vec![0x84]));
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me ^ 1, 1, ON_OFF, &coord)), Some(vec![0x84]));
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 9, ON_OFF, &coord)), Some(vec![0x82]));
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, 0x0005, &coord)), Some(vec![0x00]));
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, ON_OFF, &coord)), Some(vec![0x00]));
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, ON_OFF, &coord)), Some(vec![0x00]), "already bound");
    assert_eq!(ask(&mut net, short, MGMT_BIND_REQ, &[0]).unwrap()[..3], [0x00, 2, 0]);
    assert_eq!(ask(&mut net, 0xFFFD, BIND_REQ, &bind_payload(me, 1, LEVEL, &coord)), None);
    assert_eq!(ask(&mut net, short, MGMT_BIND_REQ, &[0]).unwrap()[..3], [0x00, 2, 0], "a broadcast bind does nothing");
    assert_eq!(ask(&mut net, short, UNBIND_REQ, &bind_payload(me, 1, ON_OFF, &coord)), Some(vec![0x00]));
    assert_eq!(ask(&mut net, short, UNBIND_REQ, &bind_payload(me, 1, ON_OFF, &coord)), Some(vec![0x88]));
    assert_eq!(ask(&mut net, short, MGMT_BIND_REQ, &[0]).unwrap()[..3], [0x00, 1, 0]);
}

#[test]
fn the_binding_table_holds_sixteen_entries_on_a_router_eight_otherwise_and_then_is_full() {
    const FULL: u16 = zigbee::stack::limits::BINDINGS as u16;
    assert_eq!(FULL, if zigbee::stack::limits::ROUTES != 0 { 16 } else { 8 });
    let (mut net, n, short) = bulb();
    let me = ext_of(&net, n);
    for i in 0..FULL {
        assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, 0x0100 + i, &unicast_dst(COORD_EXT, 1))), Some(vec![0x00]));
    }
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, 0x0200, &unicast_dst(COORD_EXT, 1))), Some(vec![0x8C]));
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, 0x0100 + FULL - 1, &unicast_dst(COORD_EXT, 1))), Some(vec![0x00]));
    assert_eq!(ask(&mut net, short, UNBIND_REQ, &bind_payload(me, 1, 0x0103, &unicast_dst(COORD_EXT, 1))), Some(vec![0x00]));
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, 0x0200, &unicast_dst(COORD_EXT, 1))), Some(vec![0x00]));
    let page = ask(&mut net, short, MGMT_BIND_REQ, &[FULL as u8 - 2]).unwrap();
    assert_eq!(page[..3], [0x00, FULL as u8, FULL as u8 - 2]);
    assert_eq!(page[3], 2);
    assert_eq!(page.len(), 4 + 2 * 21);
    assert_eq!(page[4 + 9..4 + 11], (0x0100 + FULL - 2).to_le_bytes());
    assert_eq!(page[4 + 21 + 9..4 + 21 + 11], (0x0100 + FULL - 1).to_le_bytes());
    let first = ask(&mut net, short, MGMT_BIND_REQ, &[0]).unwrap();
    assert_eq!(first[3], 3, "at most three entries per response");
    let middle = ask(&mut net, short, MGMT_BIND_REQ, &[3]).unwrap();
    assert_eq!(middle[4 + 9..4 + 11], 0x0200u16.to_le_bytes(), "the freed slot is reused");
}

#[test]
fn a_group_binding_is_listed_with_the_group_address_mode() {
    let (mut net, n, short) = bulb();
    let me = ext_of(&net, n);
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, ON_OFF, &[1, 0x34, 0x12])), Some(vec![0x00]));
    let mut entry = me.to_le_bytes().to_vec();
    entry.extend_from_slice(&[1, 0x06, 0x00, 1, 0x34, 0x12]);
    assert_eq!(ask(&mut net, short, MGMT_BIND_REQ, &[0]), Some([&[0x00, 1, 0, 1][..], &entry].concat()));
    assert_eq!(ask(&mut net, short, MGMT_BIND_REQ, &[1]), Some(vec![0x00, 1, 1, 0]));
}

#[cfg(feature = "router")]
#[test]
fn reports_to_a_binding_with_an_unknown_address_ask_for_it_and_follow_the_answer() {
    let (mut net, n, short) = bulb();
    let me = ext_of(&net, n);
    let far = 0x00124B00000000F0u64;
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, LEVEL, &unicast_dst(far, 3))), Some(vec![0x00]));
    let t = net.now();
    net.coord.zcl(short, LEVEL, 0x11, 0x04, &[90, 0, 0, 0, 0]);
    net.run(2_000);
    let asks: Vec<Vec<u8>> = net
        .nwk_sent_by(net.nodes[n].id, t)
        .into_iter()
        .filter(|(_, h, p)| h.dst == 0xFFFD && p.len() > 8 && p[2..4] == [0x00, 0x00] && p[4..6] == [0x00, 0x00])
        .map(|(_, h, p)| (h.seq, p[8..].to_vec()))
        .collect::<std::collections::BTreeMap<u8, Vec<u8>>>()
        .into_values()
        .collect();
    assert_eq!(asks.len(), 1, "one NWK_addr_req, not one per report");
    assert_eq!(asks[0][1..], [&far.to_le_bytes()[..], &[0, 0]].concat()[..]);
    let mut rsp = vec![0x77, 0x00];
    rsp.extend_from_slice(&far.to_le_bytes());
    rsp.extend_from_slice(&0x4321u16.to_le_bytes());
    let aps = net.coord.aps_frame(0x00, 0, NWK_ADDR_REQ | 0x8000, 0x0000, 0, &rsp);
    net.coord.nwk_data(short, &aps);
    net.run(200);
    let t = net.now();
    net.coord.zcl(short, LEVEL, 0x11, 0x04, &[10, 0, 0, 0, 0]);
    net.run(2_000);
    let sent = net.nwk_sent_by(net.nodes[n].id, t);
    assert!(sent.iter().any(|(_, h, p)| h.frame_type == nwk::FRAME_CMD && p[0] == nwk::CMD_ROUTE_REQUEST && p.get(3..5) == Some(&[0x21, 0x43][..])));
    assert!(!sent.iter().any(|(_, h, p)| h.dst == 0xFFFD && p.get(2..4) == Some(&[0x00, 0x00])), "no second NWK_addr_req");
    let other = 0x00124B00000000F3u64;
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, LEVEL, &unicast_dst(other, 3))), Some(vec![0x00]));
    net.run(10_000);
    let t = net.now();
    net.coord.zcl(short, LEVEL, 0x11, 0x04, &[50, 0, 0, 0, 0]);
    net.run(2_000);
    let asked: Vec<Vec<u8>> = net
        .nwk_sent_by(net.nodes[n].id, t)
        .into_iter()
        .filter(|(_, h, p)| h.dst == 0xFFFD && p.len() > 8 && p[2..6] == [0, 0, 0, 0])
        .map(|(_, _, p)| p[9..17].to_vec())
        .collect();
    assert!(asked.contains(&other.to_le_bytes().to_vec()), "the other binding's address is asked for, not taken from the one learned");
}

#[test]
fn a_failed_nwk_addr_response_teaches_nothing() {
    let (mut net, n, short) = bulb();
    let me = ext_of(&net, n);
    let far = 0x00124B00000000F1u64;
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, LEVEL, &unicast_dst(far, 3))), Some(vec![0x00]));
    let mut rsp = vec![0x77, 0x81];
    rsp.extend_from_slice(&far.to_le_bytes());
    rsp.extend_from_slice(&0x4321u16.to_le_bytes());
    let aps = net.coord.aps_frame(0x00, 0, NWK_ADDR_REQ | 0x8000, 0x0000, 0, &rsp);
    net.coord.nwk_data(short, &aps);
    net.run(200);
    let t = net.now();
    net.coord.zcl(short, LEVEL, 0x11, 0x04, &[10, 0, 0, 0, 0]);
    net.run(2_000);
    assert!(!net.nwk_sent_by(net.nodes[n].id, t).iter().any(|(_, h, p)| h.frame_type == nwk::FRAME_CMD && p.get(3..5) == Some(&[0x21, 0x43][..])));
}

#[cfg(feature = "router")]
#[test]
fn a_router_told_to_leave_by_mgmt_leave_req_leaves_half_a_second_later() {
    let (mut net, n, short) = bulb();
    let mut p = ext_of(&net, n).to_le_bytes().to_vec();
    p.push(0);
    let asked = net.now();
    net.coord.zdo(short, MGMT_LEAVE_REQ, &p);
    net.run_until(1_000, "the leave", |net| net.nodes[n].stack.state() != zigbee::stack::State::Up);
    assert_eq!(net.coord.last_zdo(short, MGMT_LEAVE_REQ | 0x8000).map(|r| r[1]), Some(0x00), "answered first");
    let left = net.now() - asked;
    assert!((500..600).contains(&left), "a router leaves 500 ms after the request, its response out: {left} ms");
}

#[test]
fn mgmt_leave_for_a_device_that_is_not_a_child_is_unknown_device() {
    let (mut net, _, short) = bulb();
    let mut p = 0x00124B00000000F2u64.to_le_bytes().to_vec();
    p.push(0);
    assert_eq!(ask(&mut net, short, MGMT_LEAVE_REQ, &p), Some(vec![0xC8]));
    assert_eq!(ask(&mut net, 0xFFFD, MGMT_LEAVE_REQ, &[0; 9]), None);
    assert_eq!(net.nodes[0].stack.state(), zigbee::stack::State::Up, "a broadcast leave request is ignored");
}

#[cfg(feature = "router")]
#[test]
fn an_energy_scan_is_answered_only_when_unicast_and_other_durations_are_invalid() {
    let (mut net, _, short) = bulb();
    let scan = |duration: u8| {
        let mut p = 0x0000_1800u32.to_le_bytes().to_vec();
        p.push(duration);
        p
    };
    let rsp = ask(&mut net, short, MGMT_NWK_UPDATE_REQ, &scan(5)).unwrap();
    assert_eq!(rsp[..5], [0x00, 0x00, 0x18, 0x00, 0x00]);
    assert_eq!(rsp[9], 2);
    assert!(u16::from_le_bytes([rsp[5], rsp[6]]) > 0, "frames sent");
    assert_eq!(rsp[7..9], [0, 0], "none failed");
    assert_eq!(rsp.len(), 12);
    assert_eq!(ask(&mut net, 0xFFFD, MGMT_NWK_UPDATE_REQ, &scan(0)), None);
    for duration in [6, 0x80, 0xFD] {
        let rsp = ask(&mut net, short, MGMT_NWK_UPDATE_REQ, &scan(duration)).unwrap();
        assert_eq!(rsp[..5], [0x80, 0, 0, 0, 0], "invalid, nothing scanned");
        assert!(u16::from_le_bytes([rsp[5], rsp[6]]) > 0, "frames sent");
        assert_eq!(rsp[7..], [0, 0, 0], "none failed and no energy values, but every field of the notify (R22 Figure 2-105)");
        assert_eq!(ask(&mut net, 0xFFFD, MGMT_NWK_UPDATE_REQ, &scan(duration)), None);
    }
}

#[test]
fn an_unsupported_request_is_not_supported_when_unicast_and_ignored_when_broadcast() {
    let (mut net, _, short) = bulb();
    for cluster in [0x0010u16, 0x0030, 0x0035] {
        assert_eq!(ask(&mut net, short, cluster, &[0, 0]), Some(vec![0x84]));
        assert_eq!(ask(&mut net, 0xFFFD, cluster, &[0, 0]), None);
    }
}

fn zdo_from(net: &mut Net, short: u16, src: u16, cluster: u16, payload: &[u8]) {
    let aps = net.coord.aps_frame(0x00, 0, cluster, 0x0000, 0, payload);
    let mut h = net.coord.header(nwk::FRAME_DATA, short, 30);
    h.src = src;
    net.coord.nwk_send(h, &aps, None);
}

#[test]
fn a_device_announce_cut_short_teaches_nothing() {
    let (mut net, n, short) = bulb();
    zdo_from(&mut net, short, 0x0000, 0x0013, &[0x50, 0x21, 0x43]);
    net.run(200);
    assert_eq!(net.nodes[n].stack.state(), zigbee::stack::State::Up);
}

#[cfg(feature = "ota-client")]
#[test]
fn a_match_descriptor_response_without_a_match_finds_no_ota_server() {
    let mut net = Net::new();
    net.coord.ota_hidden = true;
    let n = net.join_node();
    net.run(31_000);
    let short = net.nodes[n].short();
    zdo_from(&mut net, short, 0x0000, 0x8006, &[0x40, 0x00, 0x00, 0x00, 0]);
    net.run(200);
    assert_eq!(net.coord.ota_queries, 0);
    zdo_from(&mut net, short, 0x0000, 0x8006, &[0x41, 0x80, 0x00, 0x00, 1, 1]);
    net.run(200);
    assert_eq!(net.coord.ota_queries, 0, "nor a failed one");
    zdo_from(&mut net, short, 0x0000, 0x8006, &[0x42, 0x00, 0x00, 0x00, 1, 1]);
    net.run(200);
    assert_eq!(net.coord.ota_queries, 1, "one with a match does");
}

#[test]
fn a_router_without_children_announces_none_after_a_restart() {
    let (mut net, n, short) = bulb();
    net.power_cycle(n);
    net.run(30_000);
    assert!(net.coord.zdo_rx.iter().all(|(s, c, _)| *s != short || *c != 0x001F));
}

#[test]
fn a_parent_announce_cut_short_or_naming_strangers_is_not_answered() {
    let (mut net, _, short) = bulb();
    let stranger = 0x00124B00000000E1u64.to_le_bytes();
    zdo_from(&mut net, short, 0x0000, 0x001F, &[0x52, 2, 1, 2, 3, 4, 5, 6, 7, 8]);
    zdo_from(&mut net, short, 0x0000, 0x001F, &[[0x53, 1].as_slice(), &stranger].concat());
    net.run(500);
    assert!(net.coord.zdo_rx.iter().all(|(s, c, _)| *s != short || *c != 0x801F));
}

#[cfg(feature = "router")]
#[test]
fn reports_to_a_neighbouring_router_go_straight_to_its_address() {
    let mut net = Net::new();
    let a = net.join_node();
    let b = net.join_node();
    net.run(40_000);
    let (sa, sb) = (net.nodes[a].short(), net.nodes[b].short());
    let me = ext_of(&net, a);
    let eb = ext_of(&net, b);
    assert_eq!(ask(&mut net, sa, BIND_REQ, &bind_payload(me, 1, LEVEL, &unicast_dst(eb, 1))), Some(vec![0x00]));
    let t = net.now();
    net.coord.zcl(sa, LEVEL, 0x11, 0x04, &[77, 0, 0, 0, 0]);
    net.run(2_000);
    let sent = net.nwk_sent_by(net.nodes[a].id, t);
    assert!(sent.iter().any(|(_, h, p)| h.dst == sb && p.get(2..4) == Some(&LEVEL.to_le_bytes()[..])));
    assert!(!sent.iter().any(|(_, h, p)| h.dst == 0xFFFD && p.get(2..4) == Some(&[0, 0][..])), "no address asked for");
}

#[cfg(feature = "parent")]
#[test]
fn a_router_whose_children_were_all_heard_since_the_restart_announces_none() {
    let mut net = Net::new();
    let a = net.join_node();
    let sa = net.nodes[a].short();
    net.coord.permit(120);
    net.run(600);
    let mut zed = Zed::new(&net.air, true);
    net.link(0, zed.id, 0);
    assert!(zed.join(&mut net, sa));
    net.run(200);
    net.power_cycle(a);
    net.run(500);
    zed.poll(&mut net, 20);
    net.run(25_000);
    assert!(net.coord.zdo_rx.iter().all(|(s, c, _)| *s != sa || *c != 0x001F));
    assert_eq!(net.nodes[a].stack.child_count(), 1);
}

#[test]
fn an_aps_unicast_in_a_nwk_broadcast_counts_as_a_broadcast() {
    let (mut net, _, short) = bulb();
    let aps = net.coord.aps_frame(0x00, 0, NODE_DESC_REQ, 0x0000, 0, &[0x61, 0x34, 0x12]);
    net.coord.zdo_rx.clear();
    net.coord.nwk_data(0xFFFD, &aps);
    net.run(300);
    assert!(net.coord.zdo_rx.iter().all(|(s, c, _)| *s != short || *c != 0x8002), "about another device: no answer to a broadcast");
}

#[cfg(feature = "router")]
#[test]
fn mgmt_rtg_counts_and_lists_the_routes_in_use_with_their_flags() {
    let (mut net, _, short) = bulb();
    net.coord.many_to_one_route_request(false);
    net.run(2_000);
    let rsp = ask(&mut net, short, 0x0032, &[0]).unwrap();
    assert_eq!(rsp[..4], [0x00, 1, 0, 1]);
    assert_eq!(rsp[4..9], [0x00, 0x00, 1 << 4 | 1 << 5, 0x00, 0x00], "to the concentrator: active, many-to-one, a route record due, straight there");
    assert_eq!(ask(&mut net, short, 0x0032, &[1]).unwrap(), vec![0x00, 1, 1, 0]);
}

#[test]
fn the_zdo_requests_of_the_bulb_number_themselves() {
    let (mut net, n, short) = bulb();
    let me = ext_of(&net, n);
    for k in 0..2u64 {
        assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, LEVEL, &unicast_dst(0x00124B0000000100 + k, 3))), Some(vec![0x00]));
    }
    let t = net.now();
    net.coord.zcl(short, LEVEL, 0x11, 0x04, &[50, 0, 0, 0, 0]);
    net.run(12_000);
    net.coord.zcl(short, LEVEL, 0x11, 0x04, &[60, 0, 0, 0, 0]);
    net.run(2_000);
    let seqs: std::collections::BTreeSet<u8> = net
        .nwk_sent_by(net.nodes[n].id, t)
        .into_iter()
        .filter(|(_, h, p)| h.dst == 0xFFFD && p.len() > 8 && p[2..6] == [0, 0, 0, 0])
        .map(|(_, _, p)| p[8])
        .collect();
    assert!(seqs.len() >= 2, "a sequence number of its own each: {seqs:?}");
}

#[cfg(feature = "parent")]
#[test]
fn a_parent_announce_response_naming_a_child_heard_lately_keeps_it() {
    let mut net = Net::new();
    let a = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let mut zed = Zed::new(&net.air, true);
    net.link(0, zed.id, 0);
    let sa = net.nodes[a].short();
    assert!(zed.join(&mut net, sa));
    net.run(200);
    zed.poll(&mut net, 20);
    let mut p = vec![0x00, 2];
    p.extend_from_slice(&zed.ext.to_le_bytes());
    p.extend_from_slice(&0x00124B00_0000_9999u64.to_le_bytes());
    net.coord.zdo(sa, 0x801F, &p);
    net.run(200);
    assert_eq!(net.nodes[a].stack.child_count(), 1);
}

#[test]
fn a_node_descriptor_request_that_fails_does_not_finish_the_key_exchange() {
    let mut net = Net::new();
    net.coord.node_desc_status = 0x80;
    let n = net.add_node();
    net.run_until(20_000, "up", |net| net.nodes[n].stack.state() == zigbee::stack::State::Up);
    net.run(5_000);
    let item = zigbee::hal::NvItem::Network as u8;
    let id = net.nodes[n].id;
    assert_ne!(net.air.borrow().ports[id].nv[&item].last(), Some(&3), "not done while the descriptor fails");
}

#[test]
fn bindings_come_back_after_a_power_cycle_as_they_were() {
    let (mut net, n, short) = bulb();
    let me = ext_of(&net, n);
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, ON_OFF, &[1, 0x34, 0x12])), Some(vec![0x00]));
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, LEVEL, &unicast_dst(0x00124B00_0000_0001, 1))), Some(vec![0x00]));
    let before = ask(&mut net, short, MGMT_BIND_REQ, &[0]).unwrap();
    assert_eq!(before[..4], [0x00, 2, 0, 2]);
    net.run(11_000);
    net.power_cycle(n);
    net.run(500);
    assert_eq!(ask(&mut net, short, MGMT_BIND_REQ, &[0]).unwrap(), before);
}

#[test]
fn a_second_binding_of_unknown_address_is_asked_for_while_the_first_stays_unanswered() {
    let (mut net, n, short) = bulb();
    let me = ext_of(&net, n);
    let gone = 0x00124B00000000E1u64;
    let other = 0x00124B00000000E2u64;
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, LEVEL, &unicast_dst(gone, 3))), Some(vec![0x00]));
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, LEVEL, &unicast_dst(other, 3))), Some(vec![0x00]));
    let t = net.now();
    for level in [10u8, 60, 110, 160, 210, 20] {
        net.coord.zcl(short, LEVEL, 0x11, 0x04, &[level, 0, 0, 0, 0]);
        net.run(12_000);
    }
    let asked: Vec<Vec<u8>> = net
        .nwk_sent_by(net.nodes[n].id, t)
        .into_iter()
        .filter(|(_, h, p)| h.dst == 0xFFFD && p.len() > 16 && p[2..6] == [0, 0, 0, 0])
        .map(|(_, _, p)| p[9..17].to_vec())
        .collect();
    assert!(asked.contains(&gone.to_le_bytes().to_vec()), "{asked:02x?}");
    assert!(asked.contains(&other.to_le_bytes().to_vec()), "the second binding is never asked for: {asked:02x?}");
}

#[test]
fn unknown_bindings_of_two_clusters_are_both_asked_for() {
    let (mut net, n, short) = bulb();
    let me = ext_of(&net, n);
    let gone = 0x00124B00000000E1u64;
    let other = 0x00124B00000000E2u64;
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, ON_OFF, &unicast_dst(gone, 3))), Some(vec![0x00]));
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 1, LEVEL, &unicast_dst(other, 3))), Some(vec![0x00]));
    let t = net.now();
    net.coord.zcl(short, ON_OFF, 0x10, 0x06, &[0x00, 0x00, 0x00, 0x10, 1, 0, 11, 0]);
    net.run(100);
    net.coord.zcl(short, LEVEL, 0x10, 0x06, &[0x00, 0x00, 0x00, 0x20, 1, 0, 11, 0, 1]);
    net.run(120_000);
    let asked: Vec<Vec<u8>> = net
        .nwk_sent_by(net.nodes[n].id, t)
        .into_iter()
        .filter(|(_, h, p)| h.dst == 0xFFFD && p.len() > 16 && p[2..6] == [0, 0, 0, 0])
        .map(|(_, _, p)| p[9..17].to_vec())
        .collect();
    assert!(asked.contains(&gone.to_le_bytes().to_vec()), "{asked:02x?}");
    assert!(asked.contains(&other.to_le_bytes().to_vec()), "the level binding is never asked for: {asked:02x?}");
}

mod client_side {
    use crate::application::Rig;
use crate::sim::rig::EXT;
    use crate::sim::COORD_EXT;
    use zigbee::hal::Hal;
    use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, Event, Status, ZclCommand};
    use zigbee::util::Long;

    const EP: u8 = 3;
    const ON_OFF: u16 = 0x0006;
    const LEVEL: u16 = 0x0008;
    const BASIC: u16 = 0x0000;
    const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: 0x0104, device_id: 0x0001, device_version: 1, in_clusters: &[BASIC], out_clusters: &[ON_OFF, LEVEL] }];

    #[derive(Default)]
    struct Dimmer {
        bound: Vec<(u8, u16, bool)>,
    }

    impl Application for Dimmer {
        fn endpoint(&self, index: usize) -> Option<Endpoint> {
            ENDPOINTS.get(index).copied()
        }

        fn attributes(&self, _ep: u8, _cluster: u16, _mfr: Option<u16>, _each: &mut dyn FnMut(u16, AttrInfo)) {}

        fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _out: &mut Long) {}

        fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

        fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
            Some(Status::SUCCESS)
        }

        fn event<H: Hal>(&mut self, cx: &mut Cx<'_, H>, event: Event<'_>) {
            if let Event::Bound { ep, cluster } = event {
                self.bound.push((ep, cluster, cx.has_binding(ep, cluster)));
            }
        }
    }

    fn binding(ep: u8, cluster: u16, dst: Option<u64>) -> Vec<u8> {
        let mut p = EXT.to_le_bytes().to_vec();
        p.push(ep);
        p.extend_from_slice(&cluster.to_le_bytes());
        match dst {
            Some(ext) => {
                p.push(3);
                p.extend_from_slice(&ext.to_le_bytes());
                p.push(1);
            }
            None => p.extend_from_slice(&[1, 0x34, 0x12]),
        }
        p
    }

    #[test]
    fn output_clusters_are_listed_and_matched() {
        let mut rig = Rig::joined(Dimmer::default());
        let me = rig.short().to_le_bytes();
        let simple = [me[0], me[1], EP];
        assert_eq!(
            rig.zdo(0x0004, &simple),
            [0x00, me[0], me[1], 14, EP, 0x04, 0x01, 0x01, 0x00, 1, 1, 0x00, 0x00, 2, 0x06, 0x00, 0x08, 0x00],
            "Simple_Desc_rsp: Basic in, On/Off and Level out (R22 2.3.2.5)"
        );
        let match_desc = |ins: &[u16], outs: &[u16]| {
            let mut p = vec![me[0], me[1], 0x04, 0x01, ins.len() as u8];
            ins.iter().for_each(|c| p.extend_from_slice(&c.to_le_bytes()));
            p.push(outs.len() as u8);
            outs.iter().for_each(|c| p.extend_from_slice(&c.to_le_bytes()));
            p
        };
        let found = [0x00, me[0], me[1], 1, EP];
        let none = [0x00, me[0], me[1], 0];
        assert_eq!(rig.zdo(0x0006, &match_desc(&[], &[ON_OFF])), found, "by the client of On/Off");
        assert_eq!(rig.zdo(0x0006, &match_desc(&[], &[LEVEL, 0x0300])), found, "by the client of Level among others");
        assert_eq!(rig.zdo(0x0006, &match_desc(&[ON_OFF], &[])), none, "not by the server of On/Off");
        assert_eq!(rig.zdo(0x0006, &match_desc(&[BASIC], &[])), found, "by the server of Basic");
        assert_eq!(rig.zdo(0x0006, &match_desc(&[], &[BASIC])), none, "not by the client of Basic");
    }

    #[test]
    fn the_application_hears_of_a_binding_made_and_removed() {
        let mut rig = Rig::joined(Dimmer::default());
        assert_eq!(rig.zdo(0x0021, &binding(EP, ON_OFF, Some(COORD_EXT)))[0], 0x00);
        assert_eq!(rig.stack.app().bound, [(EP, ON_OFF, true)], "made");
        assert_eq!(rig.zdo(0x0021, &binding(EP, ON_OFF, Some(COORD_EXT)))[0], 0x00);
        assert_eq!(rig.stack.app().bound.len(), 1, "the same binding again changes nothing");
        assert_eq!(rig.zdo(0x0021, &binding(EP, LEVEL, None))[0], 0x00);
        assert_eq!(rig.zdo(0x0021, &binding(9, LEVEL, None))[0], 0x82, "an endpoint it does not have");
        assert_eq!(rig.zdo(0x0022, &binding(EP, ON_OFF, None))[0], 0x88, "no such binding");
        assert_eq!(rig.zdo(0x0022, &binding(EP, ON_OFF, Some(COORD_EXT)))[0], 0x00);
        assert_eq!(rig.stack.app().bound, [(EP, ON_OFF, true), (EP, LEVEL, true), (EP, ON_OFF, false)], "removed, and the refusals told nothing");
    }
}
