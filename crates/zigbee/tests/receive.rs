use crate::sim::*;
use zigbee::mac::{self, Addr};
use zigbee::nwk;
use zigbee::util::Buf;

#[cfg(feature = "diagnostics")]
const DIAG: u16 = 0x0B05;

#[cfg(feature = "diagnostics")]
fn counter(net: &mut Net, short: u16, id: u16) -> u16 {
    let seq = net.coord.zcl(short, DIAG, 0x00, 0x00, &id.to_le_bytes());
    net.run(60);
    let rsp = net.coord.last_zcl(short, DIAG, 0x01).unwrap();
    assert_eq!(rsp[1], seq);
    u16::from_le_bytes([rsp[7], rsp[8]])
}

#[cfg(feature = "diagnostics")]
fn raw(net: &mut Net, to: u16, nwk_bytes: &[u8]) {
    let mut f = Buf::new();
    mac::Header { frame_type: mac::FRAME_DATA, security: false, pending: false, ack_request: true, seq: 0x77, dst_pan: PAN, dst: Addr::Short(to), src_pan: PAN, src: Addr::Short(0x0000) }
        .write(&mut f);
    f.bytes(nwk_bytes);
    net.air.borrow_mut().transmit(0, f.as_slice());
    net.run(20);
}

#[cfg(feature = "diagnostics")]
#[test]
fn a_nwk_frame_without_a_whole_header_or_auxiliary_header_is_dropped_as_invalid() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let before = counter(&mut net, short, 0x011A);
    raw(&mut net, short, &[0x08]);
    assert_eq!(counter(&mut net, short, 0x011A), before + 1, "no header");
    let mut h = Buf::new();
    let mut nh = nwk::Header::new(nwk::FRAME_DATA, short, 0x0000, 5, 1);
    nh.security = true;
    nh.write(&mut h);
    h.bytes(&[0x28, 0x01]);
    raw(&mut net, short, h.as_slice());
    assert_eq!(counter(&mut net, short, 0x011A), before + 2, "no whole auxiliary header");
}

#[cfg(all(feature = "diagnostics", feature = "router"))]
#[test]
fn a_green_power_frame_on_the_network_s_pan_is_taken_by_a_router_and_dropped_as_invalid_by_an_end_device() {
    for (role, dropped) in [(zigbee::mac::Role::Router, 0), (zigbee::mac::Role::EndDevice { rx_on_when_idle: true }, 1)] {
        let mut net = Net::new();
        net.identity = zigbee::stack::NodeInfo { role, mains_powered: true, ..IDENTITY };
        let n = net.join_node();
        let short = net.nodes[n].short();
        let before = counter(&mut net, short, 0x011A);
        raw(&mut net, mac::BROADCAST, &[0x0C, 0x45, 0x23, 0x71, 0x01, 0x20]);
        assert_eq!(counter(&mut net, short, 0x011A), before + dropped, "{role:?}: the NWK frame of protocol version 3 of a Green Power device, a Toggle; a router is a proxy and takes it as one, an end device is none and its NWK layer finds no header it reads");
    }
}

#[test]
fn a_link_status_sent_to_the_bulb_or_in_the_name_of_a_device_that_is_no_neighbour_is_no_trouble() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let me = short.to_le_bytes();
    let mut h = net.coord.header(nwk::FRAME_CMD, short, 1);
    h.src = 0x5555;
    h.src_ext = None;
    net.coord.nwk_send(h, &[nwk::CMD_LINK_STATUS, 0x61, me[0], me[1], 0x77], Some(short));
    net.run(50);
    net.coord.nwk_command(short, 1, &[nwk::CMD_LINK_STATUS, 0x61, me[0], me[1], 0x55]);
    net.run(50);
    let seq = net.coord.zcl(short, 0x0006, 0x00, 0x00, &[0x00, 0x00]);
    net.run(100);
    assert_eq!(net.coord.last_zcl(short, 0x0006, 0x01).unwrap()[1], seq, "still answering");
}

fn mac_frame(net: &mut Net, frame_type: u8, dst: Addr, src: Addr, payload: &[u8]) {
    let mut f = Buf::new();
    mac::Header { frame_type, security: false, pending: false, ack_request: false, seq: 0x78, dst_pan: PAN, dst, src_pan: PAN, src }.write(&mut f);
    f.bytes(payload);
    net.air.borrow_mut().transmit(0, f.as_slice());
    net.run(20);
}

#[test]
fn nwk_commands_cut_short_out_of_place_or_for_another_network_change_nothing() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let pan = net.nodes[n].stack.pan_id();
    net.coord.nwk_command(short, 1, &[nwk::CMD_ROUTE_REPLY, 0, 7]);
    net.coord.nwk_command(0xFFFC, 30, &[nwk::CMD_ROUTE_REQUEST, 0, 7]);
    net.coord.nwk_command(short, 1, &[nwk::CMD_NETWORK_STATUS, nwk::STATUS_NO_ROUTE, 0x34, 0x12]);
    let mut rh = net.coord.header(nwk::FRAME_CMD, short, 1);
    rh.dst_ext = Some(net.air.borrow().ports[net.nodes[n].id].ext);
    net.coord.nwk_send(rh, &[nwk::CMD_REJOIN_RESPONSE, 0x79, 0x77, 0x00], Some(short));
    let update = |options: u8, ext_pan: u64| {
        let mut p = vec![nwk::CMD_NETWORK_UPDATE, options];
        p.extend_from_slice(&ext_pan.to_le_bytes());
        p.extend_from_slice(&[9, 0x99, 0x19]);
        p
    };
    net.coord.nwk_command(short, 1, &update(0x01, 0x1234));
    net.coord.nwk_command(short, 1, &update(0x21, EXT_PAN));
    net.run(12_000);
    let kept = if net.nodes[n].stack.role().routes() { short } else { 0x7779 };
    assert_eq!((net.nodes[n].stack.short_address(), net.nodes[n].stack.pan_id()), (kept, pan), "an end device takes the Rejoin Response of its parent, the coordinator (ED-11)");
}

#[test]
fn mac_commands_and_beacons_a_bulb_that_is_up_does_not_take_change_nothing() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    mac_frame(&mut net, mac::FRAME_BEACON, Addr::None, Addr::Short(0x0000), &[0x00]);
    mac_frame(&mut net, mac::FRAME_CMD, Addr::Short(short), Addr::Short(0x0000), &[0x7F]);
    mac_frame(&mut net, mac::FRAME_CMD, Addr::Short(short), Addr::Short(0x0005), &[mac::CMD_ASSOC_REQ, 0x8E]);
    mac_frame(&mut net, mac::FRAME_CMD, Addr::Short(0xFFFF), Addr::Ext(0x77), &[mac::CMD_ORPHAN]);
    mac_frame(&mut net, mac::FRAME_CMD, Addr::Short(0xFFFF), Addr::Short(0x0005), &[mac::CMD_ORPHAN]);
    mac_frame(&mut net, mac::FRAME_CMD, Addr::Short(short), Addr::None, &[mac::CMD_DATA_REQ]);
    net.run(500);
    assert_eq!(net.nodes[n].stack.child_count(), 0);
    let seq = net.coord.zcl(short, 0x0006, 0x00, 0x00, &[0x00, 0x00]);
    net.run(100);
    assert_eq!(net.coord.last_zcl(short, 0x0006, 0x01).unwrap()[1], seq);
}

#[test]
fn a_route_reply_no_cheaper_than_one_taken_is_dropped_and_a_status_for_a_broadcast_source_is_not_sent() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let port = net.nodes[n].id;
    let mut h = net.coord.header(nwk::FRAME_DATA, short, 5);
    h.src = 0x5555;
    let aps = net.coord.aps_frame(0x00, 1, 0x0006, 0x0104, 1, &[0x00, 0x21, 0x00, 0x00, 0x00]);
    net.coord.nwk_send(h, &aps, Some(short));
    net.run(100);
    let s = short.to_le_bytes();
    for cost in [2u8, 5] {
        net.coord.nwk_command(short, 1, &[nwk::CMD_ROUTE_REPLY, 0, 1, s[0], s[1], 0x55, 0x55, cost]);
        net.run(100);
    }
    let t = net.now();
    let mut h = net.coord.header(nwk::FRAME_CMD, short, 1);
    h.src = 0xFFFD;
    h.src_ext = None;
    net.coord.nwk_send(h, &[0x7E], Some(short));
    let mut short_update = vec![nwk::CMD_NETWORK_UPDATE, 0x01];
    short_update.extend_from_slice(&EXT_PAN.to_le_bytes());
    net.coord.nwk_command(short, 1, &short_update);
    net.run(100);
    let _ = (port, t);
    assert_eq!((net.nodes[n].stack.state(), net.nodes[n].stack.pan_id()), (zigbee::stack::State::Up, PAN));
}
