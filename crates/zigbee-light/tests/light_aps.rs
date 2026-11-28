use crate::sim::*;

const ON_OFF: u16 = 0x0006;
const LEVEL: u16 = 0x0008;
const ANALOG_INPUT: u16 = 0x000C;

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

#[test]
fn a_group_binding_reports_to_the_group() {
    let (mut net, n, short) = bulb();
    let me = net.air.borrow().ports[net.nodes[n].id].ext;
    let mut bind = me.to_le_bytes().to_vec();
    bind.push(1);
    bind.extend_from_slice(&LEVEL.to_le_bytes());
    bind.extend_from_slice(&[1, 0x34, 0x12]);
    net.coord.zdo(short, 0x0021, &bind);
    net.run(100);
    assert_eq!(net.coord.last_zdo(short, 0x8021).unwrap()[1], 0x00);
    let t = net.now();
    net.coord.zcl(short, LEVEL, 0x11, 0x04, &[90, 0, 0, 0, 0]);
    net.run(2_000);
    let groupcasts: Vec<Vec<u8>> = net
        .nwk_sent_by(net.nodes[n].id, t)
        .into_iter()
        .filter(|(_, h, p)| h.dst == 0xFFFD && p[0] == 0x0C)
        .map(|(_, _, p)| p)
        .collect();
    assert!(!groupcasts.is_empty());
    let g = &groupcasts[0];
    assert_eq!(g[..8], [0x0C, 0x34, 0x12, 0x08, 0x00, 0x04, 0x01, 1]);
    assert_eq!(g[9..11], [0x18, g[9 + 1]]);
    assert_eq!(g[11], 0x0A, "Report Attributes");
    assert_eq!(g[12..15], [0x00, 0x00, 0x20]);
}
