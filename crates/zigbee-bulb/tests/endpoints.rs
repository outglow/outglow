use crate::sim::*;
use crate::Net;

const ON_OFF: u16 = 0x0006;
const LEVEL: u16 = 0x0008;
const ANALOG_INPUT: u16 = 0x000C;
const MATCH_DESC_REQ: u16 = 0x0006;
const BIND_REQ: u16 = 0x0021;
const UNBIND_REQ: u16 = 0x0022;
const MGMT_BIND_REQ: u16 = 0x0033;

fn bulb() -> (Net, usize, u16) {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    (net, n, short)
}

fn read_on_off(net: &mut Net, short: u16, aps_fc: u8, dst_ep: u8) -> u8 {
    let seq = 0x40 ^ aps_fc ^ dst_ep;
    let aps = net.coord.aps_frame(aps_fc, dst_ep, ON_OFF, 0x0104, 1, &[0x00, seq, 0x00, 0x00, 0x00]);
    net.coord.zcl_rx.clear();
    net.coord.nwk_data(short, &aps);
    net.run(100);
    seq
}

#[test]
fn the_broadcast_endpoint_reaches_every_endpoint_with_the_cluster_and_the_light_otherwise() {
    let (mut net, _, short) = bulb();
    net.coord.zcl_rx_ep.clear();
    read_on_off(&mut net, short, 0x00, 0xFF);
    assert_eq!(net.coord.zcl_rx_ep, vec![1]);
    net.coord.zcl_rx.clear();
    net.coord.zcl_rx_ep.clear();
    let aps = net.coord.aps_frame(0x00, 0xFF, ANALOG_INPUT, 0x0104, 1, &[0x00, 0x43, 0x00, 0x55, 0x00]);
    net.coord.nwk_data(short, &aps);
    net.run(300);
    let mut eps = net.coord.zcl_rx_ep.clone();
    eps.sort();
    assert_eq!(eps, vec![2, 3, 4, 5, 6]);
    assert!(net.coord.zcl_rx.iter().all(|(_, c, f)| *c == ANALOG_INPUT && f[..3] == [0x18, 0x43, 0x01]));
    net.coord.zcl_rx.clear();
    net.coord.zcl_rx_ep.clear();
    let aps = net.coord.aps_frame(0x00, 0xFF, 0x0B04, 0x0104, 1, &[0x00, 0x44, 0x00, 0x00, 0x00]);
    net.coord.nwk_data(short, &aps);
    net.run(300);
    assert_eq!(net.coord.zcl_rx_ep, vec![1], "a cluster nobody serves is answered by the light");
    assert_eq!(net.coord.zcl_rx[0].1, 0x0B04);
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
fn match_descriptor_lists_the_light_and_the_objects_serving_the_clusters() {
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
    assert_eq!(ask(&mut net, short, MATCH_DESC_REQ, &req(s, 0x0104, &[0x000C])), Some(vec![0x00, s[0], s[1], 5, 2, 3, 4, 5, 6]));
    assert_eq!(
        ask(&mut net, short, MATCH_DESC_REQ, &req(s, 0xFFFF, &[0x0011, LEVEL, 0x000E, 0x0014, 0x000F])),
        Some(vec![0x00, s[0], s[1], 5, 1, 7, 8, 9, 10])
    );
    assert_eq!(ask(&mut net, short, MATCH_DESC_REQ, &req([0xFD, 0xFF], 0x0104, &[0x000E])), Some(vec![0x00, s[0], s[1], 1, 8]));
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
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 11, ON_OFF, &coord)), Some(vec![0x82]));
    assert_eq!(ask(&mut net, short, BIND_REQ, &bind_payload(me, 7, 0x0011, &coord)), Some(vec![0x00]));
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
fn the_active_endpoints_are_the_light_the_objects_and_green_power() {
    let (mut net, _, short) = bulb();
    let s = short.to_le_bytes();
    let seq = net.coord.zdo(short, 0x0005, &s);
    net.run(50);
    assert_eq!(net.coord.last_zdo(short, 0x8005).unwrap(), vec![seq, 0x00, s[0], s[1], 11, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 242]);
    for (ep, device, cluster) in [(2u8, 0x000Cu16, 0x000Cu16), (7, 0x0005, 0x0011), (8, 0x0005, 0x000E), (9, 0x0005, 0x0014), (10, 0x000C, 0x000F)] {
        let seq = net.coord.zdo(short, 0x0004, &[s[0], s[1], ep]);
        net.run(50);
        let d = device.to_le_bytes();
        let c = cluster.to_le_bytes();
        assert_eq!(
            net.coord.last_zdo(short, 0x8004).unwrap(),
            vec![seq, 0x00, s[0], s[1], 10, ep, 0x04, 0x01, d[0], d[1], 1, 1, c[0], c[1], 0]
        );
    }
}
