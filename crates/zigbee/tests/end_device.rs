use crate::sim::parent::PARENT_PAN;
use crate::sim::*;
use zigbee::mac::{self, Addr, Role};
use zigbee::hal::trace;
use zigbee::nwk;
use zigbee::stack::{CommissioningStatus, State};

const AWAKE: Role = Role::EndDevice { rx_on_when_idle: true };
#[cfg(feature = "parent")]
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

#[cfg(feature = "parent")]
fn end_device_behind_our_router(net: &mut Net) -> (usize, usize) {
    let r = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let n = net.add_end_device(AWAKE);
    let (id, router) = (net.nodes[n].id, net.nodes[r].id);
    net.link(id, router, 255);
    let ext = ext_of(net, n);
    net.run_until(30_000, "end device joined through the router and exchanged its link key", |net| {
        net.nodes[n].stack.state() == State::Up && net.coord.devices.iter().any(|d| d.ext == ext && d.announced && d.verified)
    });
    (r, n)
}

#[cfg(feature = "parent")]
#[test]
fn an_end_device_joins_through_our_router() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let router = net.nodes[r].id;
    let ext = ext_of(&net, n);
    net.run(30_000);
    assert_eq!(net.nodes[n].stack.commissioning_status(), CommissioningStatus::Success, "the link key exchanged through the router");
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    let sr = net.nodes[r].short();
    assert_eq!(associations_to(&net, n), [Addr::Short(sr)]);
    assert_eq!(net.nodes[r].stack.child_count(), 1);
    let stored = net.air.borrow().ports[router].nv[&(zigbee::hal::NvItem::children(0) as u8)].clone();
    assert_eq!((stored.len(), u64::from_le_bytes(stored[1..9].try_into().unwrap())), (13, ext));
    assert_eq!(stored[11] & mac::CAP_FFD, 0, "the router keeps it as an end device");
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

#[cfg(feature = "router")]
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

#[cfg(feature = "parent")]
fn stranger(net: &mut Net, ext: u64) -> usize {
    net.air.borrow_mut().add_port(ext)
}

#[cfg(feature = "parent")]
fn mac_command_from(net: &mut Net, from: usize, dst: Addr, dst_pan: u16, src: Addr, payload: &[u8]) {
    let mut f = zigbee::util::Buf::new();
    let ack_request = dst != Addr::Short(0xFFFF);
    mac::Header { frame_type: mac::FRAME_CMD, security: false, pending: false, ack_request, seq: 0x31, dst_pan, dst, src_pan: 0xFFFF, src }.write(&mut f);
    f.bytes(payload);
    net.air.borrow_mut().transmit(from, f.as_slice());
    net.run(50);
}

#[cfg(feature = "parent")]
fn beacons(net: &Net, port: usize, since: u32) -> usize {
    net.sent_by(port, since).iter().filter(|f| mac::Header::parse(f).is_some_and(|(h, _)| h.frame_type == mac::FRAME_BEACON)).count()
}

#[cfg(feature = "parent")]
fn link_status(net: &Net, port: usize, since: u32) -> usize {
    net.nwk_sent_by(port, since).iter().filter(|(_, h, p)| h.frame_type == zigbee::nwk::FRAME_CMD && p.first() == Some(&zigbee::nwk::CMD_LINK_STATUS)).count()
}

#[cfg(feature = "parent")]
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

#[cfg(feature = "parent")]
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

#[cfg(feature = "parent")]
fn children_record(ext: u64, short: u16) -> Vec<u8> {
    let mut blob = vec![1u8];
    blob.extend_from_slice(&ext.to_le_bytes());
    blob.extend_from_slice(&short.to_le_bytes());
    blob.extend_from_slice(&[0x80, 8]);
    blob
}

#[cfg(feature = "parent")]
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

#[cfg(feature = "parent")]
fn unicasts_by(net: &Net, port: usize, since: u32) -> Vec<(mac::Header, nwk::Header, Vec<u8>)> {
    net.nwk_sent_by(port, since).into_iter().filter(|(_, h, _)| !nwk::is_broadcast(h.dst)).collect()
}

#[cfg(feature = "parent")]
fn read_on_off_straight_from(net: &mut Net, src: u16, n: usize) {
    let se = net.nodes[n].short();
    let aps = net.coord.aps_frame(0x40, 1, 0x0006, 0x0104, 1, &[0x00, 0x55, 0x00, 0x00, 0x00]);
    let mut h = net.coord.header(nwk::FRAME_DATA, se, 30);
    h.src = src;
    net.coord.nwk_send(h, &aps, Some(se));
}

#[cfg(feature = "parent")]
fn hears_the_coordinator(net: &mut Net, n: usize) {
    let (id, coord) = (net.nodes[n].id, net.coord.id);
    net.link(id, coord, 255);
}

#[cfg(feature = "parent")]
#[test]
fn everything_an_end_device_sends_goes_to_its_parent() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let (ed, sr, se) = (net.nodes[n].id, net.nodes[r].short(), net.nodes[n].short());
    let joined = unicasts_by(&net, ed, 0);
    assert!(joined.iter().any(|(_, h, _)| h.dst == 0x0000), "the link key exchange");
    assert!(joined.iter().all(|(mh, ..)| mh.dst == Addr::Short(sr)), "{joined:?}");
    hears_the_coordinator(&mut net, n);
    let (t, acks) = (net.now(), net.coord.aps_acks);
    read_on_off_straight_from(&mut net, 0x0000, n);
    net.run(500);
    let sent = unicasts_by(&net, ed, t);
    let aps_ack = |p: &Vec<u8>| p.first().is_some_and(|fc| fc & 3 == 2);
    let response = |p: &Vec<u8>| p.first().is_some_and(|fc| fc & 3 == 0) && p.get(2..4) == Some(&[0x06, 0x00]) && p.get(10) == Some(&0x01);
    assert!(sent.iter().any(|(_, _, p)| aps_ack(p)) && sent.iter().any(|(_, _, p)| response(p)), "{sent:?}");
    for (mh, h, _) in &sent {
        assert_eq!((mh.dst, h.dst, h.src), (Addr::Short(sr), 0x0000, se), "to the parent though the coordinator is heard");
    }
    assert!(net.coord.last_zcl(se, 0x0006, 0x01).is_some() && net.coord.aps_acks > acks, "relayed by the parent");
}

#[cfg(feature = "parent")]
#[test]
fn an_end_device_never_asks_for_a_route() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let (ed, router, sr, se) = (net.nodes[n].id, net.nodes[r].id, net.nodes[r].short(), net.nodes[n].short());
    hears_the_coordinator(&mut net, n);
    let t = net.now();
    read_on_off_straight_from(&mut net, 0x6789, n);
    net.run(2_000);
    let route_requests = |port: usize, src: u16| {
        let asked = |(_, h, p): &(mac::Header, nwk::Header, Vec<u8>)| {
            h.src == src && h.frame_type == nwk::FRAME_CMD && p.first() == Some(&nwk::CMD_ROUTE_REQUEST) && p.get(3..5) == Some(&[0x89, 0x67])
        };
        net.nwk_sent_by(port, t).iter().filter(|f| asked(f)).count()
    };
    assert_eq!(route_requests(ed, se), 0);
    assert!(route_requests(router, sr) >= 1, "the parent asks for it");
    let sent = unicasts_by(&net, ed, t);
    assert!(!sent.is_empty() && sent.iter().all(|(mh, h, _)| mh.dst == Addr::Short(sr) && h.dst == 0x6789 && h.discover == 1), "{sent:?}");
}

#[cfg(feature = "parent")]
#[test]
fn a_frame_the_parent_does_not_acknowledge_is_counted() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let (ed, sr) = (net.nodes[n].id, net.nodes[r].short());
    hears_the_coordinator(&mut net, n);
    net.set_power(r, false);
    let (t, traced) = (net.now(), net.air.borrow().ports[ed].traces.len());
    read_on_off_straight_from(&mut net, 0x0000, n);
    net.run(10_000);
    let mut seqs: Vec<u8> = unicasts_by(&net, ed, t).iter().map(|(mh, h, _)| {
        assert_eq!(mh.dst, Addr::Short(sr));
        h.seq
    }).collect();
    seqs.dedup();
    let failed = net.air.borrow().ports[ed].traces[traced..].iter().filter(|e| (e.kind, e.detail, e.peer) == (trace::DROP, trace::DROP_PARENT_LINK, sr)).count();
    assert_eq!((seqs.len(), failed), (2, 2), "the APS acknowledgement and the response, each tried once and counted once");
    assert!(net.coord.last_zcl(net.nodes[n].short(), 0x0006, 0x01).is_none(), "not sent past the parent");
}

#[cfg(feature = "parent")]
fn rx_drops(net: &Net, port: usize, since: usize, why: u8) -> usize {
    net.air.borrow().ports[port].traces[since..].iter().filter(|e| (e.kind, e.detail) == (trace::RX_DROP, why)).count()
}

#[cfg(feature = "parent")]
fn traced(net: &Net, port: usize) -> usize {
    net.air.borrow().ports[port].traces.len()
}

#[cfg(feature = "parent")]
#[test]
fn an_end_device_does_not_relay() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let (ed, sr, se) = (net.nodes[n].id, net.nodes[r].short(), net.nodes[n].short());
    hears_the_coordinator(&mut net, n);
    let (t, since) = (net.now(), traced(&net, ed));
    let aps = net.coord.aps_frame(0x40, 1, 0x0006, 0x0104, 1, &[0x00, 0x56, 0x00, 0x00, 0x00]);
    let h = net.coord.header(nwk::FRAME_DATA, sr, 30);
    net.coord.nwk_send(h, &aps, Some(se));
    net.run(2_000);
    assert_eq!(unicasts_by(&net, ed, t), [], "nothing passed on");
    assert_eq!(rx_drops(&net, ed, since, trace::RX_FOR_ANOTHER), 1);
}

#[cfg(feature = "parent")]
#[test]
fn an_end_device_drops_frames_marked_as_sent_by_an_end_device() {
    let mut net = Net::new();
    let (_, n) = end_device_behind_our_router(&mut net);
    let (ed, se) = (net.nodes[n].id, net.nodes[n].short());
    hears_the_coordinator(&mut net, n);
    let (t, since) = (net.now(), traced(&net, ed));
    let aps = net.coord.aps_frame(0x40, 1, 0x0006, 0x0104, 1, &[0x00, 0x57, 0x00, 0x00, 0x00]);
    let mut h = net.coord.header(nwk::FRAME_DATA, se, 30);
    h.end_device_initiator = true;
    net.coord.nwk_send(h, &aps, Some(se));
    net.run(2_000);
    let sent = net.nwk_sent_by(ed, t);
    assert!(sent.iter().all(|(_, _, p)| p.first() != Some(&0x40) && p.first() != Some(&nwk::CMD_LEAVE)), "{sent:?}");
    assert!(net.coord.last_zcl(se, 0x0006, 0x01).is_none(), "not taken to its APS");
    assert_eq!(rx_drops(&net, ed, since, trace::RX_FROM_END_DEVICE), 1);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
}

#[cfg(feature = "parent")]
fn route_replies_about(net: &Net, port: usize, since: u32, about: u16) -> usize {
    let about = about.to_le_bytes();
    net.nwk_sent_by(port, since).iter().filter(|(_, h, p)| h.frame_type == nwk::FRAME_CMD && p.first() == Some(&nwk::CMD_ROUTE_REPLY) && p.get(5..7) == Some(&about[..])).count()
}

#[cfg(feature = "parent")]
#[test]
fn an_end_device_does_not_answer_route_requests_for_itself() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let (ed, router, se) = (net.nodes[n].id, net.nodes[r].id, net.nodes[n].short());
    hears_the_coordinator(&mut net, n);
    let t = net.now();
    let a = se.to_le_bytes();
    net.coord.nwk_command(0xFFFC, 30, &[nwk::CMD_ROUTE_REQUEST, 0x00, 0x77, a[0], a[1], 0]);
    net.run(2_000);
    assert_eq!(route_replies_about(&net, router, t, se), 1, "its parent answers for it");
    assert_eq!(route_replies_about(&net, ed, t, se), 0);
    net.coord.nwk_command(0xFFFC, 30, &[nwk::CMD_ROUTE_REQUEST, 0x00, 0x78, 0x89, 0x67, 0]);
    net.run(2_000);
    let passed_on = |port: usize| net.nwk_sent_by(port, t).iter().filter(|(_, h, p)| h.src == 0x0000 && p.first() == Some(&nwk::CMD_ROUTE_REQUEST)).count();
    assert!(passed_on(router) >= 1, "its parent passes on a request for another");
    assert_eq!(passed_on(ed), 0, "heard from the parent too");
    let commands = net.nwk_sent_by(ed, t).into_iter().filter(|(_, h, _)| h.frame_type == nwk::FRAME_CMD).count();
    assert_eq!(commands, 0);
}

#[cfg(feature = "parent")]
#[test]
fn an_end_device_sends_no_route_record_to_a_concentrator() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let (ed, router, sr, se) = (net.nodes[n].id, net.nodes[r].id, net.nodes[r].short(), net.nodes[n].short());
    hears_the_coordinator(&mut net, n);
    let t = net.now();
    net.coord.many_to_one_route_request(false);
    net.run(1_000);
    net.coord.zcl(se, 0x0006, 0x00, 0x00, &[0x00, 0x00]);
    net.run(2_000);
    let records = |port: usize| {
        net.nwk_sent_by(port, t).into_iter().filter(|(_, h, p)| h.frame_type == nwk::FRAME_CMD && p.first() == Some(&nwk::CMD_ROUTE_RECORD)).map(|(_, h, _)| h.src).collect::<Vec<_>>()
    };
    assert_eq!(records(ed), [], "none of its own");
    assert!(records(router).contains(&se), "its parent sends one on its behalf");
    assert!(net.coord.route_records.iter().any(|(src, relays)| *src == se && relays.as_slice() == [sr]), "{:?}", net.coord.route_records);
    assert!(net.coord.last_zcl(se, 0x0006, 0x01).is_some());
}

#[cfg(feature = "router")]
#[test]
fn an_end_device_is_no_green_power_proxy() {
    let mut net = Net::new();
    let r = net.join_node();
    let n = end_device_heard_by_the_coordinator(&mut net);
    let (sr, se) = (net.nodes[r].short(), net.nodes[n].short());
    net.coord.gp_commissioning_mode(true, true);
    net.run(100);
    let mut gpd = Gpd::new(&net.air, 0x0171_2345, None);
    gpd.send(0xE0, &[0x02, 0x81, 0x00]);
    net.run(1_000);
    let tunnelled: Vec<u16> = net.coord.zcl_rx.iter().filter(|(_, c, f)| *c == 0x0021 && f[2] == 0x04).map(|(s, ..)| *s).collect();
    assert!(tunnelled.contains(&sr), "the router beside it tunnels the frame: {tunnelled:04X?}");
    assert!(!tunnelled.contains(&se), "{tunnelled:04X?}");
}

#[cfg(feature = "parent")]
fn broadcasts_by(net: &Net, port: usize, since: u32, src: u16) -> Vec<(mac::Header, nwk::Header, Vec<u8>)> {
    net.nwk_sent_by(port, since).into_iter().filter(|(_, h, _)| h.src == src && nwk::is_broadcast(h.dst)).collect()
}

#[cfg(feature = "parent")]
fn is_device_annce(p: &[u8]) -> bool {
    p.first().is_some_and(|fc| fc & 3 == 0) && p.get(2..4) == Some(&[0x13, 0x00])
}

#[cfg(feature = "parent")]
#[test]
fn an_end_device_hands_its_broadcasts_to_its_parent() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let (ed, router, sr, se) = (net.nodes[n].id, net.nodes[r].id, net.nodes[r].short(), net.nodes[n].short());
    let own = broadcasts_by(&net, ed, 0, se);
    assert!(own.iter().any(|(_, h, _)| h.dst == 0xFFFC), "the permit joining request after the join: {own:?}");
    for (mh, ..) in &own {
        assert_eq!((mh.dst, mh.ack_request), (Addr::Short(sr), true), "{own:?}");
    }
    let annces: Vec<_> = own.iter().filter(|(_, _, p)| is_device_annce(p)).collect();
    assert_eq!(annces.len(), 1, "one transmission of the Device_annce: {own:?}");
    assert_eq!(annces[0].1.dst, 0xFFFD);
    let seq = annces[0].1.seq;
    let passed_on: Vec<_> = broadcasts_by(&net, router, 0, se).into_iter().filter(|(_, h, _)| h.seq == seq).collect();
    assert!(!passed_on.is_empty() && passed_on.iter().all(|(mh, h, _)| mh.dst == Addr::Short(mac::BROADCAST) && h.dst == 0xFFFD), "{passed_on:?}");
    let ext = ext_of(&net, n);
    assert!(net.coord.devices.iter().any(|d| d.ext == ext && d.announced), "the coordinator heard it from the parent");
}

#[cfg(feature = "parent")]
#[test]
fn an_end_device_never_repeats_a_broadcast() {
    let mut net = Net::new();
    let (_, n) = end_device_behind_our_router(&mut net);
    let ed = net.nodes[n].id;
    hears_the_coordinator(&mut net, n);
    let t = net.now();
    for dst in [0xFFFF, 0xFFFD, 0xFFFC] {
        net.coord.zcl(dst, 0x0006, 0x01, 0x02, &[]);
        net.run(1_000);
    }
    let repeated = broadcasts_by(&net, ed, t, 0x0000);
    assert_eq!(repeated, [], "nothing of the coordinator's sent again");
}

#[cfg(feature = "parent")]
#[test]
fn an_end_device_that_listens_takes_broadcasts_for_listeners_but_not_for_routers() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let table: [(u16, [bool; 2]); 3] = [(0xFFFF, [true, true]), (0xFFFD, [true, true]), (0xFFFC, [true, false])];
    for (dst, takes) in table {
        let before = [r, n].map(|i| (net.nodes[i].on, net.nodes[i].commands.len()));
        net.coord.zcl(dst, 0x0006, 0x01, 0x02, &[]);
        net.run(1_000);
        let toggled = [(r, before[0]), (n, before[1])].map(|(i, (on, len))| net.nodes[i].on != on && net.nodes[i].commands.len() == len + 1);
        assert_eq!(toggled, takes, "{dst:04X}: the router, the end device");
    }
}

#[cfg(feature = "parent")]
#[test]
fn a_broadcast_heard_twice_is_delivered_once() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let (ed, router) = (net.nodes[n].id, net.nodes[r].id);
    hears_the_coordinator(&mut net, n);
    let (t, on, before) = (net.now(), net.nodes[n].on, net.nodes[n].commands.len());
    net.coord.zcl(0xFFFF, 0x0006, 0x01, 0x02, &[]);
    net.run(2_000);
    let by_parent = broadcasts_by(&net, router, t, 0x0000);
    assert!(!by_parent.is_empty(), "its parent sent it on, so it heard it twice");
    assert_eq!((net.nodes[n].on != on, net.nodes[n].commands.len() - before), (true, 1), "toggled once");
    assert_eq!(broadcasts_by(&net, ed, t, 0x0000), []);
}

#[cfg(feature = "parent")]
#[test]
fn the_echo_of_its_own_broadcast_is_not_an_address_conflict() {
    let mut net = Net::new();
    let r = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let n = net.add_end_device(AWAKE);
    net.run(10_000);
    let (ed, router) = (net.nodes[n].id, net.nodes[r].id);
    net.link(ed, router, 255);
    let ext = ext_of(&net, n);
    net.run_until(30_000, "end device joined through the router", |net| {
        net.nodes[n].stack.state() == State::Up && net.coord.devices.iter().any(|d| d.ext == ext && d.announced)
    });
    let se = net.nodes[n].short();
    net.run(2_000);
    let annce = broadcasts_by(&net, router, 0, se).into_iter().find(|(_, _, p)| is_device_annce(p));
    assert!(annce.is_some(), "its parent sent its Device_annce on, where it heard it");
    #[cfg(feature = "diagnostics")]
    assert_eq!((0..30).filter_map(|i| net.nodes[n].stack.event(i)).filter(|e| e.kind == zigbee::stack::ev::CONFLICT).count(), 0);
    let reported = net.nwk_sent_by(ed, 0).into_iter().filter(|(_, h, p)| h.frame_type == nwk::FRAME_CMD && p.first() == Some(&nwk::CMD_NETWORK_STATUS)).count();
    assert_eq!(reported, 0, "no conflict reported");
    assert_eq!(net.nodes[n].short(), se);
    assert_eq!(net.coord.devices.iter().find(|d| d.ext == ext).map(|d| d.short), Some(se));
}

#[cfg(feature = "parent")]
#[test]
fn a_broadcast_the_parent_does_not_acknowledge_is_sent_once_and_traced_as_a_parent_link_failure() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    net.run_until(5_000, "the network opened after the join", |net| net.nodes[n].stack.commissioning_status() == CommissioningStatus::Success);
    net.run(1);
    let (ed, sr, se) = (net.nodes[n].id, net.nodes[r].short(), net.nodes[n].short());
    net.set_power(r, false);
    let (t, since) = (net.now(), traced(&net, ed));
    net.nodes[n].stack.commission(zigbee::stack::Mode::Steering);
    net.run(3_000);
    let annces: Vec<_> = broadcasts_by(&net, ed, t, se).into_iter().filter(|(_, _, p)| p.len() > 4 && p[2..4] == [0x36, 0x00]).collect();
    assert_eq!(annces.len(), 1, "the Mgmt_Permit_Joining_req of steering on the network (BDB 8.1 step 3), not tried again: {annces:?}");
    assert_eq!(annces[0].0.dst, Addr::Short(sr));
    let seq = annces[0].1.seq;
    let failed = net.air.borrow().ports[ed].traces[since..].iter().filter(|e| (e.kind, e.detail, e.peer, e.seq) == (trace::DROP, trace::DROP_PARENT_LINK, sr, seq)).count();
    assert_eq!(failed, 1);
}

#[cfg(feature = "parent")]
fn timeout_requests_by(net: &Net, port: usize, since: u32) -> Vec<(mac::Header, nwk::Header, Vec<u8>)> {
    net.nwk_sent_by(port, since).into_iter().filter(|(_, h, p)| h.frame_type == nwk::FRAME_CMD && p.first() == Some(&nwk::CMD_TIMEOUT_REQUEST)).collect()
}

#[cfg(feature = "parent")]
#[test]
fn after_joining_an_end_device_asks_its_parent_for_a_timeout() {
    let mut net = Net::new();
    let r = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let n = net.add_end_device(AWAKE);
    net.nodes[n].stack.set_end_device_timeout(zigbee::stack::EndDeviceTimeout::Minutes32);
    let (ed, router) = (net.nodes[n].id, net.nodes[r].id);
    net.link(ed, router, 255);
    let ext = ext_of(&net, n);
    net.run_until(30_000, "end device joined through the router", |net| net.nodes[n].stack.state() == State::Up && net.coord.devices.iter().any(|d| d.ext == ext && d.announced));
    net.run(1_000);
    let asked = timeout_requests_by(&net, ed, 0);
    assert_eq!(asked.len(), 1, "{asked:?}");
    let (mh, h, p) = &asked[0];
    let sr = net.nodes[r].short();
    assert_eq!((mh.dst, mh.ack_request), (Addr::Short(sr), true));
    assert_eq!((h.dst, h.radius, h.src_ext, h.dst_ext, h.end_device_initiator), (sr, 1, Some(ext), Some(ext_of(&net, r)), false));
    assert_eq!(p.as_slice(), [nwk::CMD_TIMEOUT_REQUEST, 5, 0x00]);
    let stored = net.air.borrow().ports[router].nv[&(zigbee::hal::NvItem::children(0) as u8)].clone();
    assert_eq!((u64::from_le_bytes(stored[1..9].try_into().unwrap()), stored[12]), (ext, 5), "the router keeps the timeout asked for");
    assert_eq!(net.nodes[n].stack.end_device_timeout(), Some(zigbee::stack::EndDeviceTimeout::Minutes32));
    assert_eq!(net.nodes[n].stack.parent_information(), 0x01, "our router keeps it alive by its polls");
}

fn under_the_simulated_parent(info: Option<u8>, status: Option<u8>) -> (Net, usize, usize) {
    let mut net = Net::new();
    let p = net.add_parent(0x0000);
    net.parents[p].parent_info = info;
    net.parents[p].timeout_status = status;
    let n = net.add_end_device(AWAKE);
    let id = net.nodes[n].id;
    let pid = net.parents[p].id;
    net.link(id, pid, 255);
    joined_under(&mut net, n, p);
    net.run(1_000);
    (net, p, n)
}

fn initiator_bits(net: &Net, p: usize) -> Vec<(bool, bool)> {
    net.parents[p].rx.iter().map(|(_, h, pl)| (h.frame_type == nwk::FRAME_CMD && pl.first() == Some(&nwk::CMD_TIMEOUT_REQUEST), h.end_device_initiator)).collect()
}

#[test]
fn a_successful_response_is_remembered_and_marks_later_frames() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), None);
    assert_eq!(net.nodes[n].stack.parent_information(), 0x01);
    let se = net.nodes[n].short();
    assert_eq!(net.parents[p].timeout_requests, [(se, 8, 0)], "the default timeout");
    net.parents[p].zcl(se, 0x0006, 0x00, 0x00, &[0x00, 0x00]);
    net.run(500);
    let bits = initiator_bits(&net, p);
    let asked = bits.iter().position(|b| b.0).unwrap();
    assert!(bits[..=asked].iter().all(|b| !b.1), "unmarked before the response: {bits:?}");
    assert!(bits.len() > asked + 1 && bits[asked + 1..].iter().all(|b| b.1), "marked after it: {bits:?}");
}

#[test]
fn a_refusal_leaves_the_parent_information_empty() {
    let (net, p, n) = under_the_simulated_parent(Some(0x03), Some(0x01));
    assert_eq!((net.nodes[n].stack.parent_information(), net.nodes[n].stack.end_device_timeout()), (0, None));
    assert!(initiator_bits(&net, p).iter().all(|b| !b.1));
}

#[test]
fn no_response_is_a_refusal() {
    let (mut net, p, n) = under_the_simulated_parent(None, None);
    net.run(30_000);
    assert_eq!((net.nodes[n].stack.parent_information(), net.nodes[n].stack.end_device_timeout()), (0, None));
    assert_eq!(net.parents[p].timeout_requests.len(), 1, "asked once, not again and again");
    assert!(initiator_bits(&net, p).iter().all(|b| !b.1));
}

#[test]
fn a_response_from_someone_else_is_ignored() {
    let mut net = Net::new();
    let (p, q) = (net.add_parent(0x0000), net.add_parent(0x4D2E));
    net.parents[p].parent_info = None;
    let n = net.add_end_device(AWAKE);
    let id = net.nodes[n].id;
    let (pid, qid) = (net.parents[p].id, net.parents[q].id);
    net.link(id, pid, 255);
    net.link(id, qid, 100);
    net.run_until(30_000, "the end device asked its parent", |net| !net.parents[p].timeout_requests.is_empty());
    let se = net.nodes[n].short();
    net.parents[q].nwk_command(se, &[nwk::CMD_TIMEOUT_RESPONSE, 0x00, 0x03]);
    net.run(2_000);
    assert_eq!(net.parents[p].child(se).map(|c| c.short), Some(se), "the child of the first");
    assert_eq!((net.nodes[n].stack.parent_information(), net.nodes[n].stack.end_device_timeout()), (0, None));
}

#[test]
fn the_request_is_sent_again_after_a_rejoin_to_the_same_parent_and_the_rejoin_request_is_unmarked() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x03), None);
    let se = net.nodes[n].short();
    assert_eq!(net.nodes[n].stack.parent_information(), 0x03);
    let heard = net.parents[p].rx.len();
    net.parents[p].nwk_command(se, &[nwk::CMD_LEAVE, 0x60]);
    net.run_until(30_000, "rejoined and asked again", |net| net.parents[p].timeout_requests.len() == 2 && net.parents[p].rejoins.len() == 1);
    net.run(1_000);
    assert!(net.parents[p].rejoins[0].2, "a secured rejoin");
    let rejoin = net.parents[p].rx[heard..].iter().find(|(_, h, pl)| h.frame_type == nwk::FRAME_CMD && pl.first() == Some(&nwk::CMD_REJOIN_REQUEST)).unwrap();
    assert!(!rejoin.1.end_device_initiator, "the parent information was forgotten before the rejoin");
    assert_eq!(net.parents[p].timeout_requests[1], (net.nodes[n].short(), 8, 0));
    assert_eq!(net.nodes[n].stack.parent_information(), 0x03);
}

#[cfg(feature = "parent")]
#[test]
fn our_router_does_not_tell_a_marked_child_to_rejoin() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let (ed, router, se) = (net.nodes[n].id, net.nodes[r].id, net.nodes[n].short());
    assert_eq!(net.nodes[n].stack.parent_information(), 0x01);
    let t = net.now();
    net.coord.zcl(se, 0x0006, 0x00, 0x00, &[0x00, 0x00]);
    net.run(1_000);
    assert!(unicasts_by(&net, ed, t).iter().all(|(_, h, _)| h.end_device_initiator));
    assert!(net.coord.last_zcl(se, 0x0006, 0x01).is_some(), "the parent passed the response on");
    let leaves = net.nwk_sent_by(router, t).into_iter().filter(|(_, h, p)| h.dst == se && p.first() == Some(&nwk::CMD_LEAVE)).count();
    assert_eq!(leaves, 0);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
}

const TEN_SECONDS: zigbee::stack::EndDeviceTimeout = zigbee::stack::EndDeviceTimeout::Seconds10;
const KEEPALIVE_MS: u32 = 10_000 / 3;

fn data_polls_by(net: &Net, port: usize, since: u32) -> Vec<(u32, mac::Header)> {
    let air = net.air.borrow();
    let polls = air.log.iter().filter(|e| e.1 == port && e.0 >= since).filter_map(|(at, _, f)| mac::Header::parse(f).map(|(h, off)| (*at, h, f.get(off).copied())));
    polls.filter(|(_, h, cmd)| h.frame_type == mac::FRAME_CMD && *cmd == Some(mac::CMD_DATA_REQ)).map(|(at, h, _)| (at, h)).collect()
}

fn every_keepalive_period(at: &[u32]) -> bool {
    at.windows(2).all(|w| (KEEPALIVE_MS - 1..=KEEPALIVE_MS + 1).contains(&(w[1] - w[0])))
}

fn with_a_timeout_of_ten_seconds_under_the_simulated_parent(info: Option<u8>) -> (Net, usize, usize) {
    with_a_timeout_of_ten_seconds_under(0x0000, info)
}

fn with_a_timeout_of_ten_seconds_under(short: u16, info: Option<u8>) -> (Net, usize, usize) {
    let mut net = Net::new();
    let p = net.add_parent(short);
    net.parents[p].parent_info = info;
    let n = net.add_end_device(AWAKE);
    net.nodes[n].stack.set_end_device_timeout(TEN_SECONDS);
    let (id, pid) = (net.nodes[n].id, net.parents[p].id);
    net.link(id, pid, 255);
    joined_under(&mut net, n, p);
    net.run_until(10_000, "the timeout agreed and the link key exchanged", |net| {
        net.nodes[n].stack.end_device_timeout() == Some(TEN_SECONDS) && net.nodes[n].stack.commissioning_status() == CommissioningStatus::Success
    });
    (net, p, n)
}

#[cfg(feature = "parent")]
#[test]
fn an_end_device_keeps_its_place_with_data_polls() {
    let mut net = Net::new();
    let r = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let n = net.add_end_device(AWAKE);
    net.nodes[n].stack.set_end_device_timeout(TEN_SECONDS);
    let (ed, router) = (net.nodes[n].id, net.nodes[r].id);
    net.link(ed, router, 255);
    let ext = ext_of(&net, n);
    net.run_until(30_000, "end device joined through the router", |net| net.nodes[n].stack.state() == State::Up && net.coord.devices.iter().any(|d| d.ext == ext && d.announced));
    net.run_until(1_000, "the timeout agreed", |net| net.nodes[n].stack.end_device_timeout() == Some(TEN_SECONDS));
    assert_eq!(net.nodes[n].stack.parent_information(), 0x01);
    let (t, se, sr) = (net.now(), net.nodes[n].short(), net.nodes[r].short());
    net.run(60_000);
    assert_eq!(net.nodes[r].stack.child_count(), 1, "the router still has its child after six of its timeouts");
    let polls = data_polls_by(&net, ed, t);
    let at: Vec<u32> = polls.iter().map(|p| p.0).collect();
    assert!((60_000 / KEEPALIVE_MS - 1..=60_000 / KEEPALIVE_MS).contains(&(at.len() as u32)), "{at:?}");
    assert!(at[0] - t <= KEEPALIVE_MS + 1 && every_keepalive_period(&at), "one every {KEEPALIVE_MS} ms: {at:?}");
    assert!(polls.iter().all(|p| (p.1.src, p.1.dst, p.1.ack_request) == (Addr::Short(se), Addr::Short(sr), true)), "from its short address to its parent");
    let leaves = net.nwk_sent_by(router, t).into_iter().filter(|(_, h, p)| h.dst == se && p.first() == Some(&nwk::CMD_LEAVE)).count();
    assert_eq!((leaves, net.nodes[n].stack.parent_link_failures(), net.nodes[n].stack.parent_may_have_forgotten()), (0, 0, false));
    assert_eq!(net.nodes[n].stack.state(), State::Up);
}

#[test]
fn without_keepalives_the_parent_forgets_the_child() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x01));
    let (ed, se, t) = (net.nodes[n].id, net.nodes[n].short(), net.now());
    net.run(60_000);
    assert!(net.parents[p].child(se).is_some() && net.parents[p].forgotten.is_empty(), "kept with Parent Information 0x01");
    assert!(every_keepalive_period(&data_polls_by(&net, ed, t).iter().map(|p| p.0).collect::<Vec<_>>()));

    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x00));
    let (ed, se, t) = (net.nodes[n].id, net.nodes[n].short(), net.now());
    net.run_until(60_000, "the parent forgot its child", |net| net.parents[p].child(se).is_none());
    let last = net.air.borrow().log.iter().filter(|e| e.1 == ed).map(|e| e.0).max().unwrap();
    assert_eq!(net.parents[p].forgotten.iter().map(|c| c.heard_at).collect::<Vec<_>>(), [last + 1], "its last frame, heard in the next millisecond");
    assert_eq!(net.now() - (last + 1), 10_001, "forgotten once more than its ten seconds passed since");
    assert!(data_polls_by(&net, ed, t).is_empty(), "no keepalive for a parent that takes none");
    assert!(net.nodes[n].stack.parent_may_have_forgotten(), "and it knows its timeout ran out");
}

#[test]
fn a_parent_that_only_takes_timeout_requests_gets_timeout_requests() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x02));
    let (ed, se, t) = (net.nodes[n].id, net.nodes[n].short(), net.now());
    net.run(30_000);
    assert!(data_polls_by(&net, ed, 0).iter().all(|p| p.1.src == Addr::Ext(ext_of(&net, n))), "no data poll but the association's");
    let asked: Vec<u32> = net.timed_nwk_sent_by(ed, t).into_iter().filter(|e| e.2.frame_type == nwk::FRAME_CMD && e.3.first() == Some(&nwk::CMD_TIMEOUT_REQUEST)).map(|e| e.0).collect();
    assert!((8..=9).contains(&asked.len()) && every_keepalive_period(&asked), "{asked:?}");
    assert!(net.parents[p].timeout_requests[1..].iter().all(|r| *r == (se, 0, 0)), "{:?}", net.parents[p].timeout_requests);
    assert!(net.parents[p].child(se).is_some());
    assert_eq!((net.nodes[n].stack.parent_link_failures(), net.nodes[n].stack.parent_information()), (0, 0x02));
}

#[test]
fn a_parent_that_takes_both_gets_data_polls() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x03));
    let (ed, se, t) = (net.nodes[n].id, net.nodes[n].short(), net.now());
    net.run(30_000);
    assert_eq!(net.parents[p].timeout_requests.len(), 1, "the one after joining");
    let polls = data_polls_by(&net, ed, t);
    assert!((8..=9).contains(&polls.len()) && polls.iter().all(|p| p.1.src == Addr::Short(se)), "{polls:?}");
    assert!(net.parents[p].child(se).is_some());
}

#[test]
fn a_timeout_request_keepalive_without_an_answer_is_a_parent_link_failure() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x02));
    let ed = net.nodes[n].id;
    net.parents[p].parent_info = None;
    let t = net.now();
    net.run_until(KEEPALIVE_MS + 2, "a keepalive", |net| net.parents[p].timeout_requests.len() == 2);
    let sent = net.timed_nwk_sent_by(ed, t).into_iter().find(|e| e.3.first() == Some(&nwk::CMD_TIMEOUT_REQUEST)).unwrap().0;
    let wait = 500;
    net.run(sent + wait - 1 - net.now());
    assert_eq!(net.nodes[n].stack.parent_link_failures(), 0, "not before macResponseWaitTime");
    net.run(1);
    assert_eq!(net.nodes[n].stack.parent_link_failures(), 1, "the parent is silent");
    net.run_until(KEEPALIVE_MS + 2, "the next keepalive", |net| net.parents[p].timeout_requests.len() == 3);
    net.run(wait + 1);
    assert_eq!(net.nodes[n].stack.parent_link_failures(), 2, "one more");
    assert_eq!((net.nodes[n].stack.parent_information(), net.nodes[n].stack.end_device_timeout()), (0x02, Some(TEN_SECONDS)), "it keeps trying the same way");
}

#[test]
fn when_the_local_timeout_runs_out_the_next_send_starts_with_a_rejoin() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x00));
    let (ed, se) = (net.nodes[n].id, net.nodes[n].short());
    net.run_until(10_002, "the local timeout ran out", |net| net.nodes[n].stack.parent_may_have_forgotten());
    assert_eq!(net.nodes[n].stack.parent_link_failures(), 0, "a parent that takes no keepalive gets none, so nothing failed: the local timeout alone");
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    let (t, rejoins) = (net.now(), net.parents[p].rejoins.len());
    net.parents[p].zcl(se, 0x0006, 0x00, 0x00, &[0x00, 0x00]);
    net.run(2_000);
    let first = net.nwk_sent_by(ed, t).into_iter().next().unwrap();
    assert_eq!((first.1.frame_type, first.1.security, first.2.first()), (nwk::FRAME_CMD, true, Some(&nwk::CMD_REJOIN_REQUEST)), "{first:?}");
    assert_eq!((first.0.dst, first.1.dst), (Addr::Short(0x0000), 0x0000), "to its parent, without a scan");
    assert!(mac_commands(&net, ed, t, mac::CMD_BEACON_REQ).is_empty());
    assert_eq!(net.parents[p].rejoins.len(), rejoins + 1);
    assert!(!net.nodes[n].stack.parent_may_have_forgotten() && net.nodes[n].stack.parent_link_failures() == 0);
    assert_eq!(net.nodes[n].stack.end_device_timeout(), Some(TEN_SECONDS), "asked again after the rejoin");
    assert!(net.parents[p].child(se).is_some());
}


#[test]
fn an_end_device_that_hears_nothing_for_minutes_does_not_search() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), None);
    let (ed, t) = (net.nodes[n].id, net.now());
    net.run(600_000);
    assert!(mac_commands(&net, ed, t, mac::CMD_BEACON_REQ).is_empty(), "no scan after 180 s heard of nobody");
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    assert!(net.parents[p].child(net.nodes[n].short()).is_some(), "its place kept for the 256 minutes agreed");
}

const REJOIN_WAIT_MS: u32 = 2_000;
const SCAN_MS: u32 = 140;
const REJOIN_INTERVAL_MS: u32 = 30_000;
#[cfg(feature = "parent")]
const SECURED_REJOIN: u8 = 0x00;

fn beacon_requests_at(net: &Net, port: usize, since: u32) -> Vec<u32> {
    let air = net.air.borrow();
    let sent = air.log.iter().filter(|e| e.1 == port && e.0 >= since).filter_map(|(at, _, f)| mac::Header::parse(f).map(|(h, off)| (*at, h, f.get(off).copied())));
    sent.filter(|(_, h, cmd)| h.frame_type == mac::FRAME_CMD && *cmd == Some(mac::CMD_BEACON_REQ)).map(|(at, ..)| at).collect()
}

fn rejoin_requests_by(net: &Net, port: usize, since: u32) -> Vec<(u32, mac::Header, nwk::Header, Vec<u8>)> {
    net.timed_nwk_sent_by(port, since).into_iter().filter(|e| e.2.frame_type == nwk::FRAME_CMD && e.3.first() == Some(&nwk::CMD_REJOIN_REQUEST)).collect()
}

fn rejoining(net: &Net, n: usize) -> bool {
    matches!(net.nodes[n].stack.state(), State::Rejoin | State::Scan)
}

fn keepalives_failing(net: &mut Net, p: usize, n: usize, failures: u8) -> u32 {
    let ed = net.nodes[n].id;
    net.set_parent_power(p, false);
    let t = net.now();
    net.run_until(failures as u32 * KEEPALIVE_MS + 2, "the polls not acknowledged", |net| data_polls_by(net, ed, t).len() == failures as usize);
    t
}

fn parent_lost(net: &mut Net, p: usize, n: usize) {
    keepalives_failing(net, p, n, 3);
    net.run_until(2, "the parent taken for lost", |net| rejoining(net, n));
}

fn up_again(net: &mut Net, n: usize, within: u32) {
    net.run_until(within, "a parent again", |net| net.nodes[n].stack.state() == State::Up);
}

#[test]
fn three_unanswered_polls_make_an_end_device_look_for_a_parent() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x01));
    let ed = net.nodes[n].id;
    let t = keepalives_failing(&mut net, p, n, 2);
    net.run_until(KEEPALIVE_MS, "just before the third poll", |net| data_polls_by(net, ed, t).last().is_some_and(|l| net.now() == l.0 + KEEPALIVE_MS - 1));
    assert_eq!(net.nodes[n].stack.parent_link_failures(), 2);
    assert!(beacon_requests_at(&net, ed, t).is_empty() && net.nodes[n].stack.state() == State::Up, "two failures are not enough");
    net.run_until(2, "the third poll", |net| data_polls_by(net, ed, t).len() == 3);
    let third = data_polls_by(&net, ed, t)[2].0;
    net.run(2);
    assert_eq!(beacon_requests_at(&net, ed, t).first(), Some(&(third + 1)), "a scan of its network in the step after the third failure, not a Rejoin Request to the parent that failed");
    assert!(rejoin_requests_by(&net, ed, t).is_empty());
    assert_eq!(net.nodes[n].stack.state(), State::Scan);
    assert_eq!(net.nodes[n].stack.with_app(|_, cx| cx.link()), zigbee::stack::Link::Searching);
}

#[test]
fn an_answered_poll_between_failures_starts_the_count_again() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x01));
    let ed = net.nodes[n].id;
    let t = keepalives_failing(&mut net, p, n, 2);
    net.set_parent_power(p, true);
    net.run_until(KEEPALIVE_MS + 2, "an answered poll", |net| data_polls_by(net, ed, t).len() == 3);
    net.run(1);
    assert_eq!(net.nodes[n].stack.parent_link_failures(), 0);
    let t2 = keepalives_failing(&mut net, p, n, 2);
    net.run(KEEPALIVE_MS - 10);
    assert!(beacon_requests_at(&net, ed, t).is_empty() && net.nodes[n].stack.state() == State::Up, "two in a row, not four");
    assert_eq!(net.nodes[n].stack.parent_link_failures(), 2);
    net.run_until(20, "the third in a row", |net| !beacon_requests_at(net, ed, t2).is_empty());
}

#[test]
fn a_busy_channel_is_not_a_lost_parent() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x01));
    let ed = net.nodes[n].id;
    let t = keepalives_failing(&mut net, p, n, 2);
    net.air.borrow_mut().ports[ed].busy = 1;
    net.run(KEEPALIVE_MS + 2);
    assert_eq!(net.air.borrow().ports[ed].busy, 0, "the third poll met a busy channel");
    assert_eq!(net.nodes[n].stack.parent_link_failures(), 2);
    assert!(beacon_requests_at(&net, ed, t).is_empty() && net.nodes[n].stack.state() == State::Up);
    net.run_until(KEEPALIVE_MS, "a poll not acknowledged", |net| !beacon_requests_at(net, ed, t).is_empty());
    assert_eq!(data_polls_by(&net, ed, t).len(), 3, "the busy one was never sent");
}

#[cfg(feature = "parent")]
fn end_device_with_a_short_timeout_behind_our_router(net: &mut Net) -> (usize, usize) {
    let r = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let n = net.add_end_device(AWAKE);
    net.nodes[n].stack.set_end_device_timeout(TEN_SECONDS);
    let (id, router) = (net.nodes[n].id, net.nodes[r].id);
    net.link(id, router, 255);
    let ext = ext_of(net, n);
    net.run_until(30_000, "end device joined through the router and exchanged its link key", |net| {
        net.nodes[n].stack.state() == State::Up
            && net.coord.devices.iter().any(|d| d.ext == ext && d.announced && d.verified)
            && net.nodes[n].stack.end_device_timeout() == Some(TEN_SECONDS)
    });
    (r, n)
}

#[cfg(feature = "parent")]
fn second_router_in_reach(net: &mut Net) -> usize {
    net.coord.permit(120);
    let r2 = net.join_node();
    net.run(1_000);
    r2
}

#[cfg(feature = "parent")]
#[test]
fn an_end_device_moves_to_another_router_when_its_parent_is_gone() {
    let mut net = Net::new();
    let (r, n) = end_device_with_a_short_timeout_behind_our_router(&mut net);
    let r2 = second_router_in_reach(&mut net);
    let (ed, se, ext) = (net.nodes[n].id, net.nodes[n].short(), ext_of(&net, n));
    let (sr, sr2, ext2) = (net.nodes[r].short(), net.nodes[r2].short(), ext_of(&net, r2));
    assert_eq!(net.nodes[n].stack.parent_address(), sr);
    net.set_power(r, false);
    let t = net.now();
    net.run_until(30_000, "a parent again", |net| net.nodes[n].stack.state() == State::Up && net.nodes[n].stack.parent_address() == sr2);
    let asked = rejoin_requests_by(&net, ed, t);
    assert_eq!(asked.len(), 1, "{asked:?}");
    let (_, mh, h, p) = &asked[0];
    assert_eq!((mh.dst, h.dst, h.src, h.security, h.radius), (Addr::Short(sr2), sr2, se, true, 1), "secured, from the address it had");
    assert_eq!(p.as_slice(), [nwk::CMD_REJOIN_REQUEST, 0x0C], "an end device on mains that listens, without the allocate address bit");
    assert_eq!((h.src_ext, h.dst_ext, h.end_device_initiator), (Some(ext), Some(ext2), false), "both IEEE addresses: it heard the second router before");
    assert!(!beacon_requests_at(&net, ed, t).is_empty());
    net.run(2_000);
    assert_eq!((net.nodes[n].short(), net.nodes[n].stack.parent_address(), net.nodes[n].stack.state()), (se, sr2, State::Up), "its address kept");
    assert!(net.coord.updates.contains(&(sr2, ext, SECURED_REJOIN)), "{:?}", net.coord.updates);
    assert_eq!(net.nodes[r2].stack.child_count(), 1);
    assert_eq!(net.nodes[n].stack.end_device_timeout(), Some(TEN_SECONDS), "asked its new parent for its timeout");
    assert_eq!(net.nodes[n].stack.parent_link_failures(), 0);
    let t = net.now();
    net.coord.zcl(se, 0x0006, 0x00, 0x00, &[0x00, 0x00]);
    net.run(2_000);
    let sent = unicasts_by(&net, ed, t);
    assert!(!sent.is_empty() && sent.iter().all(|(mh, _, _)| mh.dst == Addr::Short(sr2)), "everything through the new parent: {sent:?}");
    assert!(net.coord.last_zcl(se, 0x0006, 0x01).is_some(), "the coordinator reaches it through the new parent and has its answer");
}

#[cfg(feature = "parent")]
#[test]
fn the_old_parent_gives_the_child_up_when_it_announces_itself_elsewhere() {
    let mut net = Net::new();
    let (r, n) = end_device_with_a_short_timeout_behind_our_router(&mut net);
    let r2 = second_router_in_reach(&mut net);
    assert_eq!(net.nodes[r].stack.child_count(), 1);
    net.set_power(r, false);
    net.run_until(30_000, "the Rejoin Request taken by the second router", |net| net.nodes[r2].stack.child_count() == 1);
    net.set_power(r, true);
    assert_eq!(net.nodes[r].stack.child_count(), 1, "the old parent heard nothing of it");
    net.run(2_000);
    assert_eq!((net.nodes[r].stack.child_count(), net.nodes[r2].stack.child_count()), (0, 1), "its Device_annce through the new parent");
    assert_eq!(net.nodes[n].stack.parent_address(), net.nodes[r2].short());
}

fn orphan_among(parents: &[(u16, u8)]) -> (Net, usize, Vec<usize>, usize) {
    let (mut net, old, n) = with_a_timeout_of_ten_seconds_under(0x1111, Some(0x01));
    let id = net.nodes[n].id;
    let others: Vec<usize> = parents.iter().map(|&(short, lqi)| {
        let q = net.add_parent(short);
        let qid = net.parents[q].id;
        net.link(id, qid, lqi);
        q
    }).collect();
    (net, old, others, n)
}

fn rejoins_asked(net: &Net, n: usize, since: u32) -> Vec<u16> {
    rejoin_requests_by(net, net.nodes[n].id, since).into_iter().map(|e| e.2.dst).collect()
}

#[test]
fn a_router_without_room_for_end_devices_is_not_asked_to_take_one_back() {
    let (mut net, old, q, n) = orphan_among(&[(0x0000, 255), (0x4D2E, 100)]);
    net.parents[q[0]].end_device_capacity = false;
    let t = net.now();
    parent_lost(&mut net, old, n);
    up_again(&mut net, n, 10_000);
    assert_eq!(rejoins_asked(&net, n, t), [0x4D2E], "the coordinator, nearer and shallower, has room for routers only");
    assert!(net.parents[q[0]].rejoins.is_empty());
    assert_eq!(net.nodes[n].stack.parent_address(), 0x4D2E);
}

#[test]
fn the_shallowest_suitable_parent_is_asked_first() {
    let (mut net, old, q, n) = orphan_among(&[(0x4D2E, 255), (0x0000, 100), (0x5E3F, 60)]);
    net.parents[q[1]].refuse_rejoin = true;
    let t = net.now();
    parent_lost(&mut net, old, n);
    up_again(&mut net, n, 10_000);
    assert_eq!(rejoins_asked(&net, n, t), [0x0000, 0x4D2E], "depth 0 first, though heard worse; then depth 1; never the one at cost 5");
    assert_eq!(net.nodes[n].stack.parent_address(), 0x4D2E);
}

#[test]
fn a_refused_rejoin_goes_on_to_the_next_candidate() {
    let (mut net, old, q, n) = orphan_among(&[(0x4D2E, 255), (0x5E3F, 200)]);
    net.parents[q[0]].refuse_rejoin = true;
    let se = net.nodes[n].short();
    let t = net.now();
    parent_lost(&mut net, old, n);
    up_again(&mut net, n, 10_000);
    assert_eq!(rejoins_asked(&net, n, t), [0x4D2E, 0x5E3F]);
    let asked = rejoin_requests_by(&net, net.nodes[n].id, t);
    assert!(asked[1].0 - asked[0].0 < REJOIN_WAIT_MS, "at the refusal, not after the wait: {} {}", asked[0].0, asked[1].0);
    assert_eq!((net.nodes[n].stack.parent_address(), net.nodes[n].short()), (0x5E3F, se));
    assert!(net.parents[q[1]].child(se).is_some() && net.parents[q[0]].child(se).is_none());
}

#[test]
fn a_rejoin_response_from_the_wrong_device_is_ignored() {
    let (mut net, p, q, n) = orphan_among(&[(0x4D2E, 0)]);
    let (ed, se, ext, ext_p, ext_q) = (net.nodes[n].id, net.nodes[n].short(), ext_of(&net, n), net.parents[p].ext, net.parents[q[0]].ext);
    net.parents[p].ignore_rejoin = true;
    net.parents[q[0]].ignore_rejoin = true;
    let t = net.now();
    net.parents[p].nwk_command(se, &[nwk::CMD_LEAVE, 0x60]);
    net.run_until(5_000, "the Rejoin Request", |net| net.parents[p].rejoins.len() == 1);
    assert!(!beacon_requests_at(&net, ed, t).is_empty(), "a Leave with rejoin from its parent starts with a scan");
    assert_eq!(rejoin_requests_by(&net, ed, t)[0].2.dst_ext, Some(ext_p), "the IEEE address of its parent, known from the association");
    let qid = net.parents[q[0]].id;
    net.link(ed, qid, 255);
    net.parents[p].rejoin_response(se, 0x7777, 0x0012_4B00_DEAD_BEEF, ext);
    net.run(10);
    assert_eq!((net.nodes[n].short(), net.nodes[n].stack.state()), (se, State::Rejoin), "not from another source IEEE address than its parent's");
    net.parents[q[0]].rejoin_response(se, 0x7777, ext_q, ext);
    net.run(10);
    assert_eq!((net.nodes[n].short(), net.nodes[n].stack.state()), (se, State::Rejoin), "nor from another MAC source than the candidate");
    net.parents[p].rejoin_response(se, 0x7777, ext_p, 0x0012_4B00_DEAD_BEEF);
    net.run(10);
    assert_eq!((net.nodes[n].short(), net.nodes[n].stack.state()), (se, State::Rejoin), "nor to another destination IEEE address, which while it rejoins is no address conflict either (ED-11)");
    let trust_center_stage = 4 * REJOIN_WAIT_MS + 16 * SCAN_MS;
    net.run_until(REJOIN_WAIT_MS + trust_center_stage + REJOIN_INTERVAL_MS + 100, "the Rejoin Request of the next session", |net| net.parents[p].rejoins.iter().filter(|r| r.2).count() == 2);
    assert!(!net.parents[p].rejoins[1].2, "after the secured stage the Trust Center rejoin of the same session (SEC-05)");
    let at = net.nodes[n].short();
    net.parents[p].rejoin_response(at, 0x7777, ext_p, ext);
    net.run(10);
    assert_eq!((net.nodes[n].short(), net.nodes[n].stack.state(), net.nodes[n].stack.parent_address()), (0x7777, State::Up, 0x1111), "the right one, with a new address");
}

fn network_record(net: &Net, n: usize) -> Vec<u8> {
    net.air.borrow().ports[net.nodes[n].id].nv[&(zigbee::hal::NvItem::Network as u8)].clone()
}

#[test]
fn with_nobody_to_rejoin_the_tries_get_rarer_and_the_network_is_kept() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x01));
    let (ed, se) = (net.nodes[n].id, net.nodes[n].short());
    let stored = network_record(&net, n);
    let t = net.now();
    parent_lost(&mut net, p, n);
    net.run(3_200_000);
    let asked: Vec<u32> = rejoin_requests_by(&net, ed, t).iter().map(|e| e.0).collect();
    let scans = beacon_requests_at(&net, ed, t);
    let mut waits = vec![];
    for at in &asked {
        let ended = scans.iter().filter(|b| *b < at).max().unwrap() + SCAN_MS;
        waits.push(at - ended);
    }
    assert_eq!(waits, [30_000, 60_000, 120_000, 240_000, 480_000, 900_000, 900_000], "each session after a wait twice as long as the last, up to 15 minutes");
    for w in asked.windows(2) {
        assert_eq!(scans.iter().filter(|b| (w[0]..w[1]).contains(b)).min(), Some(&(w[0] + REJOIN_WAIT_MS)), "its parent first, the scan when it does not answer");
    }
    let between: Vec<Vec<u8>> = net.sent_by(ed, scans[0]).into_iter().filter(|f| mac::Header::parse(f).is_some_and(|(h, off)| !(h.frame_type == mac::FRAME_CMD && f.get(off) == Some(&mac::CMD_BEACON_REQ)))).collect();
    assert_eq!(between.len(), asked.len(), "nothing but its Rejoin Requests and scans: no poll, no keep-alive: {between:02x?}");
    assert_eq!(network_record(&net, n), stored, "the network kept as it was");
    assert!(net.nodes[n].stack.is_on_a_network() && rejoining(&net, n));
    net.set_parent_power(p, true);
    up_again(&mut net, n, 900_000 + 10_000);
    assert_eq!((net.nodes[n].short(), net.nodes[n].stack.parent_address()), (se, 0x0000));
    assert!(net.parents[p].child(se).is_some());
}

fn send_a_report(net: &mut Net, n: usize) {
    net.nodes[n].stack.with_app(|_, cx| cx.aps_data(0x0000, 1, 0x0006, 0x0104, 1, &[0x18, 9, 0x0A, 0x00, 0x00, 0x10, 0x01]));
}

#[test]
fn data_to_send_brings_the_next_try_forward() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x01));
    let ed = net.nodes[n].id;
    let t = net.now();
    parent_lost(&mut net, p, n);
    net.run_until(REJOIN_INTERVAL_MS + 10_000, "the second session", |net| rejoin_requests_by(net, ed, t).len() == 1);
    net.run_until(10_000, "the second session over", |net| net.nodes[n].stack.state() == State::Rejoin && beacon_requests_at(net, ed, t).last().is_some_and(|b| net.now() == b + SCAN_MS));
    let ended = net.now();
    net.run(REJOIN_INTERVAL_MS - 2);
    let traced = net.air.borrow().ports[ed].traces.len();
    send_a_report(&mut net, n);
    net.run(5);
    assert!(net.sent_by(ed, ended).is_empty(), "too soon after the last session: dropped, and nothing brought forward");
    net.run(10);
    send_a_report(&mut net, n);
    let sent_at = net.now();
    net.run(2);
    assert_eq!(rejoin_requests_by(&net, ed, ended).iter().map(|e| e.0).collect::<Vec<_>>(), [sent_at + 1], "the next session in the next step, 30 s before its time");
    let dropped = net.air.borrow().ports[ed].traces[traced..].iter().filter(|e| (e.kind, e.detail) == (trace::DROP, trace::DROP_NO_PARENT)).count();
    assert_eq!(dropped, 2, "both reports dropped, not queued");
    net.run(5_000);
    assert!(net.nwk_sent_by(ed, ended).iter().all(|e| e.1.frame_type == nwk::FRAME_CMD), "nothing of the reports ever sent");
}

#[test]
fn a_parent_that_may_have_forgotten_it_and_does_not_answer_is_followed_by_a_scan() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x00));
    let ed = net.nodes[n].id;
    net.run_until(10_002, "the local timeout ran out", |net| net.nodes[n].stack.parent_may_have_forgotten());
    net.set_parent_power(p, false);
    let t = net.now();
    send_a_report(&mut net, n);
    net.run(REJOIN_WAIT_MS + 5);
    let asked = rejoin_requests_by(&net, ed, t);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, t + 1, "its parent asked in the next step");
    assert_eq!(beacon_requests_at(&net, ed, t).first(), Some(&(asked[0].0 + REJOIN_WAIT_MS)), "the scan when it goes unanswered");
    net.set_parent_power(p, true);
    up_again(&mut net, n, REJOIN_INTERVAL_MS + 10_000);
}

const LEAVE_REQUEST: u8 = 0x40;
const LEAVE_REJOIN: u8 = 0x20;
#[cfg(feature = "parent")]
const DEVICE_LEFT: u8 = 0x02;

fn leaves_by(net: &Net, port: usize, since: u32) -> Vec<(u32, mac::Header, nwk::Header, Vec<u8>)> {
    net.timed_nwk_sent_by(port, since).into_iter().filter(|e| e.2.frame_type == nwk::FRAME_CMD && e.3.first() == Some(&nwk::CMD_LEAVE)).collect()
}

fn traced_rx(net: &Net, n: usize, why: u8) -> usize {
    net.air.borrow().ports[net.nodes[n].id].traces.iter().filter(|e| (e.kind, e.detail) == (trace::RX_DROP, why)).count()
}

fn left_to_the_parent(net: &Net, n: usize, since: u32, parent: u16, options: u8) {
    let left = leaves_by(net, net.nodes[n].id, since);
    assert_eq!(left.len(), 1, "{left:?}");
    let (_, mh, h, p) = &left[0];
    assert_eq!((mh.dst, mh.ack_request), (Addr::Short(parent), true), "a MAC unicast to its parent, acknowledged");
    assert_eq!((h.dst, h.radius, h.src_ext, h.dst_ext), (0xFFFD, 1, Some(ext_of(net, n)), None));
    assert_eq!(p.as_slice(), [nwk::CMD_LEAVE, options], "request and remove children 0");
    assert_eq!(h.end_device_initiator, options == 0x00, "unmarked when it leaves to rejoin: its parent information is gone");
}

#[cfg(feature = "parent")]
#[test]
fn a_parent_that_forgot_its_child_gets_it_back() {
    let mut net = Net::new();
    let (r, n) = end_device_with_a_short_timeout_behind_our_router(&mut net);
    let (ed, router, sr, se, ext) = (net.nodes[n].id, net.nodes[r].id, net.nodes[r].short(), net.nodes[n].short(), ext_of(&net, n));
    net.run(5_000);
    for k in 0..3 {
        net.air.borrow_mut().ports[router].nv.remove(&(zigbee::hal::NvItem::children(k) as u8));
    }
    net.power_cycle(r);
    assert_eq!(net.nodes[r].stack.child_count(), 0, "the router lost its child");
    net.coord.updates.clear();
    let t = net.now();
    net.run_until(KEEPALIVE_MS * 3, "the child back in the table of its parent", |net| net.nodes[r].stack.child_count() == 1 && net.nodes[n].stack.state() == State::Up);
    let told: Vec<_> = net.nwk_sent_by(router, t).into_iter().filter(|(_, h, p)| h.dst == se && p.first() == Some(&nwk::CMD_LEAVE)).collect();
    assert_eq!(told.iter().map(|e| (e.1.dst_ext, e.2.clone())).collect::<Vec<_>>(), [(None, vec![nwk::CMD_LEAVE, 0x60])], "a Leave with request and rejoin at its poll");
    left_to_the_parent(&net, n, t, sr, LEAVE_REJOIN);
    let left_at = leaves_by(&net, ed, t)[0].0;
    let asked = rejoin_requests_by(&net, ed, t);
    assert_eq!(asked.len(), 1);
    assert!(asked[0].0 > left_at && asked[0].1.dst == Addr::Short(sr) && asked[0].2.security, "then a secured Rejoin Request: {asked:?}");
    net.run(2_000);
    let after = timeout_requests_by(&net, ed, asked[0].0);
    assert_eq!(after.len(), 1, "and its End Device Timeout Request");
    assert_eq!((net.nodes[n].short(), net.nodes[n].stack.parent_address()), (se, sr));
    assert!(!net.coord.updates.iter().any(|u| u.1 == ext && u.2 == DEVICE_LEFT), "it means to come back, so no device left: {:?}", net.coord.updates);
}

#[test]
fn a_leave_request_from_anyone_but_the_parent_is_ignored() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), None);
    let q = net.add_parent(0x4D2E);
    let (ed, qid, se) = (net.nodes[n].id, net.parents[q].id, net.nodes[n].short());
    net.link(ed, qid, 200);
    let t = net.now();
    net.parents[q].nwk_command(se, &[nwk::CMD_LEAVE, LEAVE_REQUEST]);
    net.run(500);
    net.parents[q].nwk_command_as(0x0000, se, &[nwk::CMD_LEAVE, LEAVE_REQUEST | LEAVE_REJOIN]);
    net.run(500);
    assert_eq!(traced_rx(&net, n, trace::RX_NOT_FROM_PARENT), 2, "its own Leave and its parent's, sent on by a neighbour");
    assert!(leaves_by(&net, ed, t).is_empty() && rejoin_requests_by(&net, ed, t).is_empty());
    assert_eq!((net.nodes[n].stack.state(), net.nodes[n].stack.parent_address()), (State::Up, 0x0000));
    net.parents[p].nwk_command(se, &[nwk::CMD_LEAVE, LEAVE_REQUEST]);
    net.run(10);
    left_to_the_parent(&net, n, t, 0x0000, 0x00);
    assert_eq!(net.nodes[n].stack.state(), State::Down, "its parent's own is taken");
}

#[cfg(feature = "parent")]
#[test]
fn a_leave_request_of_the_coordinator_sent_straight_is_ignored() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let (ed, coord, se) = (net.nodes[n].id, net.coord.id, net.nodes[n].short());
    net.link(ed, coord, 200);
    let t = net.now();
    let h = net.coord.header(nwk::FRAME_CMD, se, 1);
    net.coord.nwk_send(h, &[nwk::CMD_LEAVE, LEAVE_REQUEST], Some(se));
    net.run(1_000);
    assert_eq!(traced_rx(&net, n, trace::RX_NOT_FROM_PARENT), 1);
    assert!(leaves_by(&net, ed, t).is_empty());
    assert_eq!((net.nodes[n].stack.state(), net.nodes[n].stack.parent_address()), (State::Up, net.nodes[r].short()));
}

#[test]
fn a_leave_request_sent_as_a_broadcast_is_ignored() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), None);
    let ed = net.nodes[n].id;
    let t = net.now();
    for dst in [0xFFFF, 0xFFFD] {
        net.parents[p].broadcast_command_as(0x0000, dst, &[nwk::CMD_LEAVE, LEAVE_REQUEST]);
        net.run(500);
    }
    assert!(leaves_by(&net, ed, t).is_empty());
    assert_eq!(net.nodes[n].stack.state(), State::Up);
}

#[test]
fn a_leave_request_without_rejoin_makes_the_end_device_forget_the_network() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x01));
    let (ed, se) = (net.nodes[n].id, net.nodes[n].short());
    keepalives_failing(&mut net, p, n, 2);
    net.set_parent_power(p, true);
    assert_eq!(net.nodes[n].stack.parent_link_failures(), 2);
    let t = net.now();
    net.parents[p].nwk_command(se, &[nwk::CMD_LEAVE, LEAVE_REQUEST]);
    net.run(2);
    left_to_the_parent(&net, n, t, 0x0000, 0x00);
    assert_eq!(net.nodes[n].stack.state(), State::Down);
    assert!(!net.air.borrow().ports[ed].nv.contains_key(&(zigbee::hal::NvItem::Network as u8)), "the network forgotten");
    assert!(!net.nodes[n].stack.is_on_a_network());
    assert_eq!((net.nodes[n].stack.parent_information(), net.nodes[n].stack.end_device_timeout()), (0, None));
    assert_eq!((net.nodes[n].stack.parent_link_failures(), net.nodes[n].stack.parent_may_have_forgotten()), (0, false), "nothing left of its parent");
    net.run(30_000);
    assert!(rejoin_requests_by(&net, ed, t).is_empty(), "no rejoin: it may only join again, by association");
}

#[test]
fn leaving_for_good_forgets_that_the_parent_may_have_forgotten_it() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x00));
    let se = net.nodes[n].short();
    net.run_until(10_002, "the local timeout ran out", |net| net.nodes[n].stack.parent_may_have_forgotten());
    net.parents[p].nwk_command(se, &[nwk::CMD_LEAVE, LEAVE_REQUEST]);
    net.run(2);
    assert_eq!((net.nodes[n].stack.state(), net.nodes[n].stack.parent_may_have_forgotten()), (State::Down, false));
}

#[test]
fn mgmt_leave_req_from_the_parent_with_rejoin_ends_in_a_rejoin() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x01));
    net.parents[p].leave = LeaveForm::Mgmt;
    let (ed, se) = (net.nodes[n].id, net.nodes[n].short());
    net.parents[p].children.clear();
    let t = net.now();
    net.run_until(KEEPALIVE_MS * 3, "the child back", |net| net.parents[p].child(se).is_some() && net.parents[p].timeout_requests.len() == 2);
    assert_eq!(net.parents[p].leaves, [(se, LeaveForm::Mgmt)], "told at its poll by a Mgmt_Leave_req with rejoin");
    left_to_the_parent(&net, n, t, 0x0000, LEAVE_REJOIN);
    assert_eq!(net.parents[p].rejoins.len(), 1);
    assert_eq!(rejoin_requests_by(&net, ed, t).len(), 1);
    assert_eq!((net.nodes[n].stack.state(), net.nodes[n].short()), (State::Up, se));
}

#[cfg(feature = "parent")]
#[test]
fn mgmt_leave_req_of_the_coordinator_relayed_by_the_parent_is_obeyed() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let (ed, sr, se) = (net.nodes[n].id, net.nodes[r].short(), net.nodes[n].short());
    let t = net.now();
    let seq = net.coord.zdo(se, 0x0034, &[0, 0, 0, 0, 0, 0, 0, 0, 0x00]);
    net.run(1_000);
    assert_eq!(net.coord.last_zdo(se, 0x8034), Some(vec![seq, 0x00]), "SUCCESS first");
    left_to_the_parent(&net, n, t, sr, 0x00);
    assert_eq!(net.nodes[n].stack.state(), State::Down);
    assert!(!net.air.borrow().ports[ed].nv.contains_key(&(zigbee::hal::NvItem::Network as u8)));
}

#[cfg(feature = "parent")]
#[test]
fn mgmt_leave_req_sent_straight_by_a_stranger_is_ignored() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let (ed, coord, se) = (net.nodes[n].id, net.coord.id, net.nodes[n].short());
    net.link(ed, coord, 200);
    let t = net.now();
    let aps = net.coord.aps_frame(0x00, 0, 0x0034, 0x0000, 0, &[0x77, 0, 0, 0, 0, 0, 0, 0, 0, 0x00]);
    let h = net.coord.header(nwk::FRAME_DATA, se, 30);
    net.coord.nwk_send(h, &aps, Some(se));
    net.run(1_000);
    assert_eq!(net.coord.last_zdo(se, 0x8034), Some(vec![0x77, 0x8D]), "NOT_AUTHORIZED");
    assert!(leaves_by(&net, ed, t).is_empty());
    assert_eq!((net.nodes[n].stack.state(), net.nodes[n].stack.parent_address()), (State::Up, net.nodes[r].short()));
}

#[cfg(feature = "parent")]
#[test]
fn a_parent_that_leaves_is_a_lost_parent() {
    let mut net = Net::new();
    let (r, n) = end_device_with_a_short_timeout_behind_our_router(&mut net);
    let r2 = second_router_in_reach(&mut net);
    let (ed, se, sr, sr2) = (net.nodes[n].id, net.nodes[n].short(), net.nodes[r].short(), net.nodes[r2].short());
    let t = net.now();
    net.nodes[r].stack.leave();
    net.run_until(10_000, "a parent again", |net| net.nodes[n].stack.state() == State::Up && net.nodes[n].stack.parent_address() == sr2);
    let gone = leaves_by(&net, net.nodes[r].id, t)[0].0;
    assert!(beacon_requests_at(&net, ed, t).first().is_some_and(|b| b - gone <= 1), "a scan at once, not three failed keep-alives later");
    assert_eq!(rejoin_requests_by(&net, ed, t).iter().map(|e| e.2.dst).collect::<Vec<_>>(), [sr2]);
    assert!(leaves_by(&net, ed, t).is_empty(), "it did not leave itself");
    assert_eq!(net.nodes[n].short(), se);
    assert_ne!(sr, sr2);
}

#[test]
fn a_neighbour_that_leaves_is_not_its_parent() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), None);
    let q = net.add_parent(0x4D2E);
    let (ed, qid) = (net.nodes[n].id, net.parents[q].id);
    net.link(ed, qid, 200);
    let t = net.now();
    net.parents[q].broadcast_command_as(0x4D2E, 0xFFFD, &[nwk::CMD_LEAVE, 0x00]);
    net.run(500);
    net.parents[q].broadcast_command_as(0x0000, 0xFFFD, &[nwk::CMD_LEAVE, 0x00]);
    net.run(500);
    assert!(beacon_requests_at(&net, ed, t).is_empty() && rejoin_requests_by(&net, ed, t).is_empty());
    assert_eq!((net.nodes[n].stack.state(), net.nodes[n].stack.parent_address()), (State::Up, 0x0000));
    let t = net.now();
    net.parents[p].broadcast_command_as(0x0000, 0xFFFD, &[nwk::CMD_LEAVE, 0x00]);
    net.run(2);
    assert!(!beacon_requests_at(&net, ed, t).is_empty(), "but its parent's is");
}

#[cfg(feature = "parent")]
#[test]
fn the_application_leaving_tells_the_parent_only() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let (ed, sr, ext) = (net.nodes[n].id, net.nodes[r].short(), ext_of(&net, n));
    net.run(5_000);
    let t = net.now();
    net.nodes[n].stack.leave();
    net.run(2);
    assert_eq!(net.nwk_sent_by(ed, t).len(), 1, "one frame");
    left_to_the_parent(&net, n, t, sr, 0x00);
    assert_eq!(net.nodes[n].stack.state(), State::Down);
    assert!(!net.air.borrow().ports[ed].nv.contains_key(&(zigbee::hal::NvItem::Network as u8)));
    net.run(1_000);
    assert_eq!(net.nodes[r].stack.child_count(), 0);
    assert!(net.coord.updates.contains(&(sr, ext, DEVICE_LEFT)), "its parent tells the Trust Center: {:?}", net.coord.updates);
}

const FOREIGN_EXT: u64 = 0x0012_4B00_DEAD_BEEF;

fn annce_of(p: &[u8]) -> Option<(u16, u64, u8)> {
    let annce = p.first().is_some_and(|fc| fc & 3 == 0) && p.get(2..4) == Some(&[0x13, 0x00]) && p.len() >= 20;
    annce.then(|| (u16::from_le_bytes([p[9], p[10]]), u64::from_le_bytes(p[11..19].try_into().unwrap()), p[19]))
}

fn annces_by(net: &Net, port: usize, since: u32) -> Vec<(u32, mac::Header, nwk::Header, (u16, u64, u8))> {
    net.timed_nwk_sent_by(port, since).into_iter().filter_map(|(at, mh, h, p)| annce_of(&p).map(|a| (at, mh, h, a))).collect()
}

fn statuses_by(net: &Net, port: usize, since: u32) -> Vec<(u32, mac::Header, nwk::Header, Vec<u8>)> {
    net.timed_nwk_sent_by(port, since).into_iter().filter(|e| e.2.frame_type == nwk::FRAME_CMD && e.3.first() == Some(&nwk::CMD_NETWORK_STATUS)).collect()
}

fn stored_short(net: &Net, n: usize) -> u16 {
    let record = network_record(net, n);
    u16::from_le_bytes([record[4], record[5]])
}

fn filtered_on(net: &Net, n: usize) -> u16 {
    net.air.borrow().ports[net.nodes[n].id].short
}

fn readdressed_by_its_rejoin(net: &mut Net, p: usize, n: usize, conflict_at: u32) {
    let (ed, se, ext) = (net.nodes[n].id, net.nodes[n].short(), ext_of(net, n));
    net.run(100);
    let reported = statuses_by(net, ed, conflict_at);
    assert_eq!(reported.len(), 1, "one report of the conflict: {reported:?}");
    let (at, mh, h, payload) = &reported[0];
    let o = se.to_le_bytes();
    assert_eq!((mh.dst, h.dst, payload.as_slice()), (Addr::Short(0x0000), 0xFFFD, &[nwk::CMD_NETWORK_STATUS, 0x0D, o[0], o[1]][..]), "a Network Status with its address, through its parent");
    assert_eq!((net.nodes[n].short(), stored_short(net, n), net.nodes[n].stack.state()), (se, se, State::Rejoin), "no address of its own choosing");
    net.run_until(REJOIN_WAIT_MS + 5_000, "the Rejoin Request", |net| net.parents[p].rejoins.len() == 1);
    let asked = rejoin_requests_by(net, ed, conflict_at);
    assert_eq!(asked.len(), 1);
    assert_eq!((asked[0].2.src, asked[0].2.security, asked[0].1.dst), (se, true, Addr::Short(0x0000)), "secured, from the address it had");
    assert!(asked[0].0 - at >= REJOIN_WAIT_MS, "after waiting for its parent to give it one: {} {at}", asked[0].0);
    net.run_until(1_000, "a parent again", |net| net.nodes[n].stack.state() == State::Up);
    net.run(500);
    assert_eq!((net.nodes[n].short(), stored_short(net, n), filtered_on(net, n)), (0x7777, 0x7777, 0x7777), "the address of the Rejoin Response");
    let annces = annces_by(net, ed, asked[0].0);
    assert_eq!(annces.iter().map(|a| a.3).collect::<Vec<_>>(), [(0x7777, ext, 0x8C)]);
    let asked_timeout: Vec<u32> = net.timed_nwk_sent_by(ed, asked[0].0).into_iter().filter(|e| e.2.frame_type == nwk::FRAME_CMD && e.3.first() == Some(&nwk::CMD_TIMEOUT_REQUEST)).map(|e| e.0).collect();
    assert!(asked_timeout.len() == 1 && annces[0].0 <= asked_timeout[0], "its Device_annce before its End Device Timeout Request: {annces:?} {asked_timeout:?}");
    assert_eq!(net.parents[p].child_by_ext(ext).map(|c| c.short), Some(0x7777));
}

#[cfg(feature = "parent")]
#[test]
fn after_joining_an_end_device_announces_itself_with_its_own_capability() {
    let mut net = Net::new();
    let (r, n) = end_device_behind_our_router(&mut net);
    let (ed, sr, se, ext) = (net.nodes[n].id, net.nodes[r].short(), net.nodes[n].short(), ext_of(&net, n));
    let annces = annces_by(&net, ed, 0);
    assert_eq!(annces.len(), 1, "{annces:?}");
    let (_, mh, h, annce) = &annces[0];
    assert_eq!((mh.dst, mh.ack_request, h.dst, h.src), (Addr::Short(sr), true, 0xFFFD, se));
    assert_eq!(*annce, (se, ext, 0x8C), "an end device on mains that listens, not a router");
    assert!(net.coord.devices.iter().any(|d| d.ext == ext && d.short == se && d.announced));
}

#[test]
fn an_end_device_whose_address_is_claimed_rejoins_instead_of_choosing() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x01));
    let (se, ext_p) = (net.nodes[n].short(), net.parents[p].ext);
    net.parents[p].rejoin_address = Some(0x7777);
    let t = net.now();
    net.parents[p].rejoin_response(se, 0x1234, ext_p, FOREIGN_EXT);
    readdressed_by_its_rejoin(&mut net, p, n, t);
}

#[test]
fn a_broadcast_from_its_own_address_after_the_delivery_time_is_a_conflict() {
    let (mut net, p, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x01));
    let q = net.add_parent(0x4D2E);
    let (ed, qid, se) = (net.nodes[n].id, net.parents[q].id, net.nodes[n].short());
    net.link(ed, qid, 200);
    net.parents[p].rejoin_address = Some(0x7777);
    net.run(10_000);
    let t = net.now();
    net.parents[q].broadcast_command_as(se, 0xFFFD, &[nwk::CMD_LINK_STATUS, 0x40]);
    readdressed_by_its_rejoin(&mut net, p, n, t);
}

#[cfg(feature = "parent")]
#[test]
fn an_unsolicited_rejoin_response_from_the_parent_changes_the_address() {
    let mut net = Net::new();
    let (r, n) = end_device_with_a_short_timeout_behind_our_router(&mut net);
    let (ed, sr, se, ext) = (net.nodes[n].id, net.nodes[r].short(), net.nodes[n].short(), ext_of(&net, n));
    net.run(2_000);
    let t = net.now();
    let o = se.to_le_bytes();
    net.coord.nwk_command(0xFFFD, 30, &[nwk::CMD_NETWORK_STATUS, 0x0D, o[0], o[1]]);
    net.run(1_000);
    let new = net.nodes[n].short();
    assert!(new != se && new < 0xFFF8, "{new:04X}");
    assert_eq!((stored_short(&net, n), filtered_on(&net, n), net.nodes[n].stack.state(), net.nodes[n].stack.parent_address()), (new, new, State::Up, sr));
    assert!(rejoin_requests_by(&net, ed, t).is_empty(), "given by its parent, not asked for");
    assert!(statuses_by(&net, ed, t).is_empty(), "it learned of the conflict from a Network Status, so it reports none");
    assert_eq!(annces_by(&net, ed, t).iter().map(|a| (a.1.dst, a.3)).collect::<Vec<_>>(), [(Addr::Short(sr), (new, ext, 0x8C))]);
    assert_eq!(net.coord.devices.iter().find(|d| d.ext == ext).map(|d| d.short), Some(new), "the coordinator knows it by its new address");
    assert_eq!(net.nodes[r].stack.child_count(), 1);
    let t = net.now();
    send_a_report(&mut net, n);
    net.run(2_000);
    let sent = unicasts_by(&net, ed, t);
    assert!(!sent.is_empty() && sent.iter().all(|(_, h, _)| h.src == new), "{sent:?}");
    assert!(net.coord.last_zcl(new, 0x0006, 0x0A).is_some(), "its report reaches the coordinator from the new address");
    net.run(KEEPALIVE_MS * 4);
    assert_eq!((net.nodes[n].short(), net.nodes[n].stack.state(), net.nodes[r].stack.child_count()), (new, State::Up, 1), "its keep-alives from its new address keep it");
}

#[test]
fn an_unsolicited_rejoin_response_is_taken_only_from_the_parent() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), None);
    let q = net.add_parent(0x4D2E);
    let (ed, qid, se, ext) = (net.nodes[n].id, net.parents[q].id, net.nodes[n].short(), ext_of(&net, n));
    let (ext_p, ext_q) = (net.parents[p].ext, net.parents[q].ext);
    net.link(ed, qid, 200);
    let t = net.now();
    net.parents[q].rejoin_response(se, 0x7777, ext_q, ext);
    net.run(10);
    let not_taken = [
        (Some(ext_q), 0x7777, 0x00, true, "another source IEEE address than its parent's"),
        (None, 0x7777, 0x00, true, "no source IEEE address"),
        (Some(ext_p), 0x7777, 0x00, false, "not secured"),
        (Some(ext_p), 0x7777, 0x01, true, "a refusal"),
        (Some(ext_p), 0xFFF8, 0x00, true, "no address to take"),
    ];
    for (src_ext, short, status, secured, why) in not_taken {
        net.parents[p].rejoin_response_with(se, short, src_ext, ext, status, secured);
        net.run(10);
        assert_eq!((net.nodes[n].short(), net.nodes[n].stack.state()), (se, State::Up), "{why}");
    }
    assert_eq!((net.nodes[n].short(), stored_short(&net, n)), (se, se), "nor from another MAC source than its parent");
    net.parents[p].rejoin_response(se, 0x7777, ext_p, ext);
    net.run(500);
    assert_eq!((net.nodes[n].short(), stored_short(&net, n), filtered_on(&net, n), net.nodes[n].stack.state()), (0x7777, 0x7777, 0x7777, State::Up), "its parent's");
    assert_eq!(annces_by(&net, ed, t).iter().map(|a| a.3).collect::<Vec<_>>(), [(0x7777, ext, 0x8C)], "announced once, with the new address");
    assert!(rejoin_requests_by(&net, ed, t).is_empty() && statuses_by(&net, ed, t).is_empty());
}

const END_DEVICE_RECORD: u8 = zigbee::hal::NvItem::EndDevice as u8;
const NETWORK_RECORD: u8 = zigbee::hal::NvItem::Network as u8;
const ROUTERS_AROUND: u16 = 5;
const LINK_STATUS_MS: u32 = 15_000;
const HOUR_MS: u32 = 3_600_000;

fn routers_around(net: &mut Net, p: usize, n: usize, count: u16) -> Vec<Zed> {
    let (ed, me, pan) = (net.nodes[n].id, net.nodes[n].short(), net.nodes[n].stack.pan_id());
    (0..count)
        .map(|i| {
            let mut z = Zed::router(&net.air, 0x2B00 + i, me);
            (z.pan, z.key, z.key_seq) = (pan, Some(net.parents[p].key), net.parents[p].key_seq);
            net.air.borrow_mut().ports[z.id].pan = pan;
            net.link(ed, z.id, 150);
            z
        })
        .collect()
}

fn last_sent(net: &Net, port: usize) -> Vec<u8> {
    net.sent_by(port, 0).pop().expect("a frame sent")
}

fn secured_to(net: &Net, port: usize, dst: u16) -> Vec<u8> {
    let secured = |f: &Vec<u8>| {
        mac::Header::parse(f).is_some_and(|(mh, off)| mh.frame_type == mac::FRAME_DATA && mh.dst == Addr::Short(dst) && nwk::Header::parse(&f[off..]).is_some_and(|(h, _)| h.security))
    };
    net.sent_by(port, 0).into_iter().rfind(secured).expect("a secured frame")
}

fn counter_of(mpdu: &[u8]) -> u32 {
    let (_, off) = mac::Header::parse(mpdu).unwrap();
    let (_, hl) = nwk::Header::parse(&mpdu[off..]).unwrap();
    nwk::parse_aux(&mpdu[off..], hl).unwrap().counter
}

fn with_counter(mpdu: &[u8], key: &[u8; 16], counter: u32) -> Vec<u8> {
    let (mh, off) = mac::Header::parse(mpdu).unwrap();
    let (h, hl) = nwk::Header::parse(&mpdu[off..]).unwrap();
    let aux = nwk::parse_aux(&mpdu[off..], hl).unwrap();
    let mut plain = mpdu[off..].to_vec();
    let aes = zigbee::aes::Aes128::new(key);
    let len = nwk::unsecure(&aes, &aux, &mut plain, hl).unwrap();
    let mut f = zigbee::util::Buf::new();
    mh.write(&mut f);
    let at = f.len();
    h.write(&mut f);
    nwk::secure(&aes, aux.key_seq, aux.ext, counter, &mut f, at, &plain[hl + nwk::AUX_LEN..hl + nwk::AUX_LEN + len]);
    f.as_slice().to_vec()
}

fn heard_again(net: &mut Net, n: usize, mpdu: Vec<u8>) {
    let id = net.nodes[n].id;
    net.air.borrow_mut().ports[id].queue.push_back((mpdu, 200));
    net.run(1);
}

fn replays(net: &Net, n: usize) -> (u32, usize) {
    let traced = net.air.borrow().ports[net.nodes[n].id].traces.iter().filter(|t| (t.kind, t.detail) == (trace::RX_DROP, trace::RX_REPLAY)).count();
    (net.nodes[n].stack.stats.replays, traced)
}

fn restart_awake(net: &mut Net, n: usize) {
    let identity = zigbee::stack::Identity { role: AWAKE, mains_powered: true, ..net.identity };
    net.power_cycle_as(n, identity);
}

fn record_of(net: &Net, n: usize, id: u8) -> Option<Vec<u8>> {
    net.air.borrow().ports[net.nodes[n].id].nv.get(&id).cloned()
}

#[test]
fn an_end_device_knows_one_neighbor_its_parent() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), None);
    let mut routers = routers_around(&mut net, p, n, ROUTERS_AROUND);
    leap::under(leap::Polling::Leaping, || {
        for _ in 0..HOUR_MS / LINK_STATUS_MS {
            for z in routers.iter_mut() {
                z.link_status(&[]);
            }
            net.run(LINK_STATUS_MS);
        }
    });
    let s = &net.nodes[n].stack;
    let kept = zigbee::stack::limits::HEARD.min(ROUTERS_AROUND as usize);
    assert_eq!(s.state(), State::Up);
    assert_eq!(s.parent_ieee(), Some(net.parents[p].ext), "its parent");
    assert_eq!(s.heard_routers(), kept, "and the routers it hears, as many as it keeps");
    assert_eq!(s.neighbor_counts().routers as usize, 1 + kept);
    assert_eq!(s.stats.replays, 0);
}

#[test]
fn a_replayed_frame_from_the_parent_is_refused() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), None);
    let se = net.nodes[n].short();
    net.parents[p].zcl(se, 0x0006, 0x00, 0x00, &[0x00, 0x00]);
    net.run(500);
    let last = secured_to(&net, net.parents[p].id, se);
    let (key, c) = (net.parents[p].key, counter_of(&last));
    let answers = |net: &Net| net.parents[p].rx.len();
    let (before, heard) = (replays(&net, n), answers(&net));
    heard_again(&mut net, n, last.clone());
    net.run(100);
    assert_eq!(replays(&net, n), (before.0 + 1, before.1 + 1), "the same frame again is a replay, traced");
    assert_eq!(answers(&net), heard, "and nothing comes of it");
    heard_again(&mut net, n, with_counter(&last, &key, c.wrapping_sub(1)));
    assert_eq!(replays(&net, n), (before.0 + 2, before.1 + 2), "a counter below the last one too");
    heard_again(&mut net, n, with_counter(&last, &key, c + 1));
    assert_eq!(replays(&net, n), (before.0 + 2, before.1 + 2), "one above the last is taken");
    heard_again(&mut net, n, with_counter(&last, &key, c + 1));
    assert_eq!(replays(&net, n), (before.0 + 3, before.1 + 3), "and is the last one after that");
}

#[test]
fn a_listening_end_device_keeps_a_counter_for_each_router_it_hears() {
    let heard_kept = const {
        assert!(zigbee::stack::limits::HEARD >= 2, "two routers kept at least");
        zigbee::stack::limits::HEARD
    };
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), None);
    let mut routers = routers_around(&mut net, p, n, heard_kept as u16 + 1);
    let mut first = vec![];
    for z in routers.iter_mut().take(2) {
        z.link_status(&[]);
        net.run(1);
        first.push(last_sent(&net, z.id));
    }
    let before = net.nodes[n].stack.stats.replays;
    for (k, f) in first.iter().enumerate() {
        heard_again(&mut net, n, f.clone());
        assert_eq!(net.nodes[n].stack.stats.replays, before + 1 + k as u32, "router {k}: each its own counter");
    }
    for z in routers.iter_mut().take(heard_kept).skip(2) {
        z.link_status(&[]);
        net.run(1);
    }
    routers[0].link_status(&[]);
    net.run(1);
    assert_eq!(net.nodes[n].stack.heard_routers(), heard_kept, "all it keeps");
    routers[heard_kept].link_status(&[]);
    net.run(1);
    assert_eq!(net.nodes[n].stack.heard_routers(), heard_kept, "one more takes a place");
    let replayed = net.nodes[n].stack.stats.replays;
    heard_again(&mut net, n, first[1].clone());
    assert_eq!(net.nodes[n].stack.stats.replays, replayed, "the one heard longest ago gave its place, and its counter with it");
    heard_again(&mut net, n, first[0].clone());
    assert_eq!(net.nodes[n].stack.stats.replays, replayed + 1, "the one heard again kept its counter");
}

#[test]
fn the_parent_is_never_aged_out() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), None);
    let pid = net.parents[p].id;
    let t = net.now();
    leap::under(leap::Polling::Leaping, || net.run(2 * HOUR_MS));
    let frames = net.sent_by(pid, t).into_iter().filter(|f| mac::Header::parse(f).is_some_and(|(h, _)| h.frame_type == mac::FRAME_DATA)).count();
    assert_eq!(frames, 0, "two hours without a frame of the parent");
    let s = &net.nodes[n].stack;
    assert_eq!((s.state(), s.parent_address(), s.parent_ieee()), (State::Up, net.parents[p].short, Some(net.parents[p].ext)));
    assert_eq!(s.neighbor_counts().routers, 1);
}

#[test]
fn the_parent_and_what_it_offers_survive_a_restart() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x03), None);
    net.run(1_000);
    let (ed, ext_p, short_p) = (net.nodes[n].id, net.parents[p].ext, net.parents[p].short);
    let before = {
        let s = &net.nodes[n].stack;
        (s.parent_address(), s.parent_ieee(), s.parent_information(), s.end_device_timeout())
    };
    assert_eq!(before, (short_p, Some(ext_p), 0x03, Some(zigbee::stack::EndDeviceTimeout::DEFAULT)));
    assert_eq!(record_of(&net, n, END_DEVICE_RECORD).map(|r| r[0]), Some(1), "the record, in its version");
    let written = |net: &Net| net.air.borrow().ports[ed].nv_written.iter().filter(|&&id| id == END_DEVICE_RECORD).count();
    let (t, writes) = (net.now(), written(&net));
    restart_awake(&mut net, n);
    let s = &net.nodes[n].stack;
    assert_eq!((s.parent_address(), s.parent_ieee(), s.parent_information(), s.end_device_timeout()), before, "taken back from NV");
    net.run_until(10_000, "the rejoin after the cold start", |net| !rejoin_requests_by(net, ed, t).is_empty());
    let (_, mh, h, _) = rejoin_requests_by(&net, ed, t).remove(0);
    assert_eq!((mh.dst, h.dst, h.dst_ext), (Addr::Short(short_p), short_p, Some(ext_p)), "the first command to the parent names it by its IEEE address");
    up_again(&mut net, n, 10_000);
    net.run(1_000);
    assert_eq!((net.nodes[n].stack.parent_information(), net.nodes[n].stack.parent_ieee()), (0x03, Some(ext_p)));
    assert_eq!(written(&net), writes, "the same parent offering the same: nothing written again");
}

#[test]
fn a_record_of_another_parent_is_not_read() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x03), None);
    net.run(1_000);
    let ed = net.nodes[n].id;
    let mut record = record_of(&net, n, END_DEVICE_RECORD).expect("the record");
    record[1] ^= 0x01;
    net.air.borrow_mut().ports[ed].nv.insert(END_DEVICE_RECORD, record);
    restart_awake(&mut net, n);
    let s = &net.nodes[n].stack;
    assert_eq!((s.parent_address(), s.parent_information(), s.parent_ieee(), s.end_device_timeout()), (net.parents[p].short, 0, None, None));
}

#[test]
fn a_record_of_another_version_is_not_read_and_the_network_stays() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x03), None);
    net.run(1_000);
    let ed = net.nodes[n].id;
    let mut record = record_of(&net, n, END_DEVICE_RECORD).expect("the record");
    record[0] = 2;
    net.air.borrow_mut().ports[ed].nv.insert(END_DEVICE_RECORD, record);
    let t = net.now();
    restart_awake(&mut net, n);
    let s = &net.nodes[n].stack;
    assert_eq!((s.parent_information(), s.parent_ieee(), s.end_device_timeout()), (0, None, None), "nothing taken from it");
    assert_eq!(s.parent_address(), net.parents[p].short, "the network's record still read");
    net.run_until(10_000, "the rejoin after the cold start", |net| !rejoin_requests_by(net, ed, t).is_empty());
    assert_eq!(rejoin_requests_by(&net, ed, t)[0].2.dst_ext, None, "the parent's IEEE address not known");
    up_again(&mut net, n, 10_000);
    net.run(1_000);
    assert_eq!((net.nodes[n].stack.parent_information(), net.nodes[n].stack.parent_ieee()), (0x03, Some(net.parents[p].ext)), "learnt again");
    assert_eq!(record_of(&net, n, END_DEVICE_RECORD).map(|r| r[0]), Some(1), "and stored in its version");
}

#[test]
fn leaving_clears_what_an_end_device_kept() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x03), None);
    for mut z in routers_around(&mut net, p, n, 1) {
        z.link_status(&[]);
    }
    net.run(1_000);
    assert_eq!(net.nodes[n].stack.heard_routers(), 1);
    assert!(record_of(&net, n, END_DEVICE_RECORD).is_some() && record_of(&net, n, NETWORK_RECORD).is_some());
    let se = net.nodes[n].short();
    net.parents[p].nwk_command(se, &[nwk::CMD_LEAVE, 0x40]);
    net.run_until(1_000, "left", |net| net.nodes[n].stack.state() != State::Up);
    let s = &net.nodes[n].stack;
    assert_eq!((s.parent_ieee(), s.heard_routers(), s.neighbor_counts().routers, s.parent_information()), (None, 0, 0, 0));
    assert_eq!((record_of(&net, n, END_DEVICE_RECORD), record_of(&net, n, NETWORK_RECORD)), (None, None), "neither the end device's record nor the network's");
    net.run_until(60_000, "joined again", |net| net.nodes[n].stack.state() == State::Up && net.nodes[n].stack.parent_information() == 0x03);
    net.run(100);
    assert_eq!(record_of(&net, n, END_DEVICE_RECORD).map(|r| r[11]), Some(0x03), "the record written again for the parent found again");
}

#[test]
fn a_new_parent_takes_the_place_of_the_old_one_with_what_was_heard_of_it() {
    let (mut net, old, q, n) = orphan_among(&[(0x4D2E, 255)]);
    parent_lost(&mut net, old, n);
    up_again(&mut net, n, 10_000);
    net.run(1_000);
    let s = &net.nodes[n].stack;
    assert_eq!((s.parent_address(), s.parent_ieee()), (0x4D2E, Some(net.parents[q[0]].ext)));
    assert_eq!((s.heard_routers(), s.neighbor_counts().routers), (0, 1), "one entry, the new parent's");
}

#[test]
fn the_end_devices_record_is_written_when_it_changes_and_waits_while_the_supply_is_low() {
    let (mut net, _, n) = with_a_timeout_of_ten_seconds_under_the_simulated_parent(Some(0x02));
    let ed = net.nodes[n].id;
    let writes = |net: &Net| net.air.borrow().ports[ed].nv_written.iter().filter(|&&id| id == END_DEVICE_RECORD).count();
    let stored = record_of(&net, n, END_DEVICE_RECORD).expect("the record");
    assert_eq!((stored[11], stored[12], stored[13]), (0x02, 0, 0), "the parent information, the timeout asked for and the one agreed");
    let once = writes(&net);
    net.run(20_000);
    assert_eq!(writes(&net), once, "keep-alives answered alike write nothing");
    net.air.borrow_mut().ports[ed].nv_log = NvCounters::battery(4096);
    net.air.borrow_mut().ports[ed].nv_log.ready = false;
    net.nodes[n].stack.set_end_device_timeout(zigbee::stack::EndDeviceTimeout::Minutes2);
    net.run_until(5_000, "the new timeout agreed", |net| net.nodes[n].stack.end_device_timeout() == Some(zigbee::stack::EndDeviceTimeout::Minutes2));
    net.run(10);
    assert_eq!((writes(&net), record_of(&net, n, END_DEVICE_RECORD)), (once, Some(stored)), "not written while the supply is low");
    net.air.borrow_mut().ports[ed].nv_log.supply_back();
    net.run(10);
    assert_eq!(writes(&net), once + 1, "written when it is back");
    assert_eq!(record_of(&net, n, END_DEVICE_RECORD).map(|r| (r[12], r[13])), Some((1, 1)));
    net.run(50_000);
    assert_eq!(writes(&net), once + 1, "and not again");
}
