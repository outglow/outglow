use crate::sim::parent::PARENT_PAN;
use crate::sim::*;
use zigbee::mac::{self, Addr, Role, CAP_FFD};
use zigbee::stack::State;

const AWAKE: Role = Role::EndDevice { rx_on_when_idle: true };
const STATUS_UNSECURED_JOIN: u8 = 0x01;
const PAN_AT_CAPACITY: u8 = 0x01;

fn ext_of(net: &Net, n: usize) -> u64 {
    net.air.borrow().ports[net.nodes[n].id].ext
}

fn mac_commands(net: &Net, port: usize, since: u32, cmd: u8) -> Vec<(mac::Header, Vec<u8>)> {
    net.sent_by(port, since)
        .into_iter()
        .filter_map(|f| mac::Header::parse(&f).map(|(h, at)| (h, f[at..].to_vec())))
        .filter(|(h, p)| h.frame_type == mac::FRAME_CMD && p.first() == Some(&cmd))
        .collect()
}

fn associations_to(net: &Net, n: usize) -> Vec<Addr> {
    mac_commands(net, net.nodes[n].id, 0, mac::CMD_ASSOC_REQ).into_iter().map(|(h, _)| h.dst).collect()
}

fn end_device_heard_by_the_coordinator(net: &mut Net) -> usize {
    let n = net.add_end_device(AWAKE);
    let (id, coord) = (net.nodes[n].id, net.coord.id);
    net.link(id, coord, 255);
    let ext = ext_of(net, n);
    net.run_until(20_000, "end device joined the coordinator", |net| {
        net.nodes[n].stack.state() == State::Up && net.coord.devices.iter().any(|d| d.ext == ext && d.announced && d.verified)
    });
    n
}

fn joined_under(net: &mut Net, n: usize, parent: usize) {
    let ext = ext_of(net, n);
    net.run_until(30_000, "end device joined its parent", |net| {
        net.nodes[n].stack.state() == State::Up && net.parents[parent].child_by_ext(ext).is_some_and(|c| c.announced)
    });
}

#[test]
fn an_end_device_joins_through_the_coordinator() {
    let mut net = Net::new();
    let n = end_device_heard_by_the_coordinator(&mut net);
    let asked = mac_commands(&net, net.nodes[n].id, 0, mac::CMD_ASSOC_REQ);
    assert_eq!(asked.len(), 1);
    assert_eq!((asked[0].0.dst, asked[0].1.as_slice()), (Addr::Short(0x0000), &[mac::CMD_ASSOC_REQ, 0x8C][..]));
    let ext = ext_of(&net, n);
    let d = net.coord.devices.iter().find(|d| d.ext == ext).unwrap();
    assert_eq!(net.nodes[n].short(), d.short, "the address of the Association Response");
    assert_eq!(net.nodes[n].stack.state(), State::Up);
}

#[test]
fn an_end_device_joins_through_our_router() {
    let mut net = Net::new();
    let r = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let n = net.add_end_device(AWAKE);
    let (id, router) = (net.nodes[n].id, net.nodes[r].id);
    net.link(id, router, 255);
    let ext = ext_of(&net, n);
    net.run_until(30_000, "end device joined through the router", |net| {
        net.nodes[n].stack.state() == State::Up && net.coord.devices.iter().any(|d| d.ext == ext && d.announced)
    });
    let sr = net.nodes[r].short();
    assert_eq!(associations_to(&net, n), [Addr::Short(sr)]);
    assert_eq!(net.nodes[r].stack.child_count(), 1);
    let stored = net.air.borrow().ports[router].nv[&(zigbee::hal::NvItem::children(0) as u8)].clone();
    assert_eq!((stored.len(), u64::from_le_bytes(stored[1..9].try_into().unwrap())), (13, ext));
    assert_eq!(stored[11] & CAP_FFD, 0, "the router keeps it as an end device");
    assert!(net.coord.updates.contains(&(sr, ext, STATUS_UNSECURED_JOIN)), "{:?}", net.coord.updates);
    assert_eq!(net.coord.devices.iter().find(|d| d.ext == ext).unwrap().parent, Some(sr));
}

fn two_parents(net: &mut Net, n: usize) -> (usize, usize) {
    let (near, far) = (net.add_parent(0x0000), net.add_parent(0x4D2E));
    let id = net.nodes[n].id;
    let (near_id, far_id) = (net.parents[near].id, net.parents[far].id);
    net.link(id, near_id, 250);
    net.link(id, far_id, 200);
    (near, far)
}

#[test]
fn a_parent_without_room_for_end_devices_is_not_asked() {
    let mut net = Net::new();
    let n = net.add_end_device(AWAKE);
    let (near, far) = two_parents(&mut net, n);
    net.parents[near].end_device_capacity = false;
    joined_under(&mut net, n, far);
    assert_eq!(associations_to(&net, n), [Addr::Short(0x4D2E)], "the one heard better has room for routers only");
    assert!(net.parents[near].children.is_empty());

    let mut net = Net::new();
    let n = net.add_node();
    let id = net.nodes[n].id;
    net.link(id, net.coord.id, 0);
    let (near, _) = two_parents(&mut net, n);
    net.parents[near].end_device_capacity = false;
    net.run_until(30_000, "router asked a parent", |net| !associations_to(net, n).is_empty());
    assert_eq!(associations_to(&net, n), [Addr::Short(0x0000)], "a router asks the one with room for routers");
}

#[test]
fn a_parent_without_room_for_routers_is_asked_by_an_end_device() {
    let mut net = Net::new();
    let n = net.add_end_device(AWAKE);
    let (near, _) = two_parents(&mut net, n);
    net.parents[near].router_capacity = false;
    joined_under(&mut net, n, near);
    assert_eq!(associations_to(&net, n), [Addr::Short(0x0000)]);
}

#[test]
fn a_refused_association_moves_on_to_the_next_parent() {
    let mut net = Net::new();
    let n = net.add_end_device(AWAKE);
    let (near, far) = two_parents(&mut net, n);
    net.parents[near].association_status = PAN_AT_CAPACITY;
    joined_under(&mut net, n, far);
    assert_eq!(associations_to(&net, n), [Addr::Short(0x0000), Addr::Short(0x4D2E)]);
    assert!(net.parents[near].children.is_empty());
    let c = net.parents[far].child_by_ext(ext_of(&net, n)).cloned().unwrap();
    assert_eq!((net.nodes[n].short(), net.nodes[n].stack.pan_id()), (c.short, PARENT_PAN));
}

fn stranger(net: &mut Net, ext: u64) -> usize {
    net.air.borrow_mut().add_port(ext)
}

fn mac_command_from(net: &mut Net, from: usize, dst: Addr, dst_pan: u16, src: Addr, payload: &[u8]) {
    let mut f = zigbee::util::Buf::new();
    let ack_request = dst != Addr::Short(0xFFFF);
    mac::Header { frame_type: mac::FRAME_CMD, security: false, pending: false, ack_request, seq: 0x31, dst_pan, dst, src_pan: 0xFFFF, src }.write(&mut f);
    f.bytes(payload);
    net.air.borrow_mut().transmit(from, f.as_slice());
    net.run(50);
}

fn beacons(net: &Net, port: usize, since: u32) -> usize {
    net.sent_by(port, since).iter().filter(|f| mac::Header::parse(f).is_some_and(|(h, _)| h.frame_type == mac::FRAME_BEACON)).count()
}

fn link_status(net: &Net, port: usize, since: u32) -> usize {
    net.nwk_sent_by(port, since).iter().filter(|(_, h, p)| h.frame_type == zigbee::nwk::FRAME_CMD && p.first() == Some(&zigbee::nwk::CMD_LINK_STATUS)).count()
}

#[test]
fn an_end_device_never_sends_link_status_or_beacons() {
    let mut net = Net::new();
    let r = net.join_node();
    let n = end_device_heard_by_the_coordinator(&mut net);
    let (ed, router) = (net.nodes[n].id, net.nodes[r].id);
    let t = net.now();
    net.run(30_000);
    let s = stranger(&mut net, 0x00124B00_0000_5555);
    mac_command_from(&mut net, s, Addr::Short(0xFFFF), 0xFFFF, Addr::None, &[mac::CMD_BEACON_REQ]);
    net.run(30_000);
    assert_eq!((beacons(&net, ed, t), link_status(&net, ed, t)), (0, 0));
    assert!(beacons(&net, router, t) >= 1 && link_status(&net, router, t) >= 3, "the router beside it does both");
    assert_eq!(net.air.borrow().ports[ed].poll_children, None, "no children handed to the radio");
    assert!(net.air.borrow().ports[router].poll_children.is_some());
    let now = net.now();
    let next = net.nodes[n].stack.next_deadline(now).unwrap();
    assert!(next.wrapping_sub(now) > 0, "no Link Status or ageing long due keeps it awake");
}

#[test]
fn an_end_device_ignores_association_and_data_requests() {
    let mut net = Net::new();
    let r = net.join_node();
    let n = end_device_heard_by_the_coordinator(&mut net);
    let stranger_ext = 0x00124B00_0000_5555;
    let s = stranger(&mut net, stranger_ext);
    for (node, answers) in [(n, false), (r, true)] {
        let (id, short) = (net.nodes[node].id, net.nodes[node].short());
        let t = net.now();
        mac_command_from(&mut net, s, Addr::Short(short), PAN, Addr::Ext(stranger_ext), &[mac::CMD_ASSOC_REQ, 0x80]);
        mac_command_from(&mut net, s, Addr::Short(short), PAN, Addr::Ext(stranger_ext), &[mac::CMD_DATA_REQ]);
        mac_command_from(&mut net, s, Addr::Short(short), PAN, Addr::Short(0x5555), &[mac::CMD_DATA_REQ]);
        let assoc = mac_commands(&net, id, t, mac::CMD_ASSOC_RSP).len();
        let leaves = net.nwk_sent_by(id, t).iter().filter(|(_, h, p)| h.dst == 0x5555 && p.first() == Some(&zigbee::nwk::CMD_LEAVE)).count();
        assert_eq!((assoc, leaves), (answers as usize, answers as usize), "{:?}", net.nodes[node].stack.role());
    }
    assert_eq!(net.nodes[n].stack.child_count(), 0);
    assert_eq!(net.air.borrow().ports[net.nodes[n].id].pending, (vec![], vec![]));
}

fn children_record(ext: u64, short: u16) -> Vec<u8> {
    let mut blob = vec![1u8];
    blob.extend_from_slice(&ext.to_le_bytes());
    blob.extend_from_slice(&short.to_le_bytes());
    blob.extend_from_slice(&[0x80, 8]);
    blob
}

#[test]
fn an_end_device_started_with_children_in_its_table_neither_announces_them_nor_realigns_them() {
    let child = 0x00124B00_0000_6666;
    let mut net = Net::new();
    let r = net.join_node();
    let n = end_device_heard_by_the_coordinator(&mut net);
    let s = stranger(&mut net, child);
    let ed_identity = zigbee::stack::Identity { role: AWAKE, ..net.identity };
    for (node, identity, answers) in [(n, ed_identity, false), (r, net.identity, true)] {
        let id = net.nodes[node].id;
        net.air.borrow_mut().ports[id].nv.insert(zigbee::hal::NvItem::children(0) as u8, children_record(child, 0x3333));
        net.power_cycle_as(node, identity);
        assert_eq!(net.nodes[node].stack.role(), identity.role);
        let t = net.now();
        net.run(25_000);
        let short = net.nodes[node].short();
        let annce = net.coord.zdo_rx.iter().filter(|(src, cluster, _)| *src == short && *cluster == 0x001F).count();
        mac_command_from(&mut net, s, Addr::Short(0xFFFF), 0xFFFF, Addr::Ext(child), &[mac::CMD_ORPHAN]);
        let realigned = mac_commands(&net, id, t, mac::CMD_REALIGNMENT).len();
        assert_eq!((annce > 0, realigned), (answers, answers as usize), "{:?}", identity.role);
        net.coord.zdo_rx.clear();
    }
}
