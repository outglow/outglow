use crate::sim::*;
use zigbee::hal::{AppItem, NvId, NvItem};
use zigbee::stack::State;
use zigbee_light::LightApp;

#[cfg(feature = "groups")]
const GROUPS: u16 = 0x0004;
#[cfg(feature = "groups")]
const SCENES: u16 = 0x0005;
#[cfg(feature = "groups")]
const SCENES_RECORD: NvId = LightApp::SCENES.id();

fn stored(net: &Net, n: usize, item: NvId) -> Vec<u8> {
    net.air.borrow().ports[net.nodes[n].id].nv[&item.get()].clone()
}

fn put(net: &mut Net, n: usize, item: NvId, data: Vec<u8>) {
    let id = net.nodes[n].id;
    net.air.borrow_mut().ports[id].nv.insert(item.get(), data);
}

fn reboot(net: &mut Net, n: usize) {
    net.power_cycle(n);
    net.run(500);
}

#[test]
fn a_network_record_of_another_version_or_with_an_impossible_channel_or_address_is_no_network() {
    for change in [(0usize, 2u8), (1, 10), (1, 27), (4, 0xFF)] {
        let mut net = Net::new();
        let n = net.join_node();
        let mut network = stored(&net, n, NvItem::Network.id());
        if change.0 == 4 {
            network[4] = 0xF8;
            network[5] = 0xFF;
        } else {
            network[change.0] = change.1;
        }
        net.coord.permit_join = false;
        put(&mut net, n, NvItem::Network.id(), network);
        reboot(&mut net, n);
        assert_ne!(net.nodes[n].stack.state(), State::Up, "{change:?}");
    }
    let mut net = Net::new();
    let n = net.join_node();
    let network = stored(&net, n, NvItem::Network.id());
    put(&mut net, n, NvItem::Network.id(), network[..network.len() - 1].to_vec());
    net.coord.permit_join = false;
    reboot(&mut net, n);
    assert_ne!(net.nodes[n].stack.state(), State::Up, "cut short");
}

#[cfg(feature = "groups")]
fn group_count(net: &mut Net, short: u16) -> u8 {
    let seq = net.coord.zcl(short, GROUPS, 0x01, 0x02, &[0]);
    net.run(50);
    let rsp = net.coord.last_zcl(short, GROUPS, 0x02).unwrap();
    assert_eq!(rsp[1], seq);
    rsp[4]
}

#[cfg(feature = "groups")]
#[test]
fn tables_of_another_version_or_cut_short_are_left_alone() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    net.coord.zcl(short, GROUPS, 0x01, 0x00, &[0x34, 0x12, 0]);
    net.run(11_000);
    let tables = stored(&net, n, NvItem::Tables.id());
    assert_eq!(tables[..3], [2, 0x34, 0x12]);
    let mut other = tables.clone();
    other[0] = 3;
    put(&mut net, n, NvItem::Tables.id(), other);
    reboot(&mut net, n);
    assert_eq!(group_count(&mut net, short), 0);
    put(&mut net, n, NvItem::Tables.id(), tables[..20].to_vec());
    reboot(&mut net, n);
    assert_eq!(group_count(&mut net, short), 0);
    put(&mut net, n, NvItem::Tables.id(), tables);
    reboot(&mut net, n);
    assert_eq!(group_count(&mut net, short), 1);
}

#[cfg(feature = "groups")]
fn scene_ids(net: &mut Net, short: u16) -> Vec<u8> {
    let seq = net.coord.zcl(short, SCENES, 0x01, 0x06, &[0x34, 0x12]);
    net.run(50);
    let rsp = net.coord.last_zcl(short, SCENES, 0x06).unwrap();
    assert_eq!(rsp[1], seq);
    rsp[8..].to_vec()
}

#[cfg(feature = "groups")]
#[test]
fn scenes_of_the_older_format_are_read_too_and_a_record_cut_short_ends_them() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    net.coord.zcl(short, GROUPS, 0x01, 0x00, &[0x34, 0x12, 0]);
    net.run(11_000);
    let mut old = vec![2];
    for id in [5u8, 6] {
        old.extend_from_slice(&[0x34, 0x12, id, 0x01, 100, 0xFA, 0x00, 2, 0, 0]);
    }
    put(&mut net, n, SCENES_RECORD, old.clone());
    reboot(&mut net, n);
    assert_eq!(scene_ids(&mut net, short), vec![5, 6]);
    old.truncate(old.len() - 1);
    put(&mut net, n, SCENES_RECORD, old);
    reboot(&mut net, n);
    assert_eq!(scene_ids(&mut net, short), vec![5]);
    let mut new = vec![3, 0x34, 0x12, 7, 0x01, 100, 0xFA, 0x00, 2, 0, 0, 2, 0, 0, 0, 0, 0];
    put(&mut net, n, SCENES_RECORD, new.clone());
    reboot(&mut net, n);
    assert_eq!(scene_ids(&mut net, short), Vec::<u8>::new(), "a colour cut short");
    new.extend_from_slice(&[0]);
    put(&mut net, n, SCENES_RECORD, new);
    reboot(&mut net, n);
    assert_eq!(scene_ids(&mut net, short), vec![7]);
    put(&mut net, n, SCENES_RECORD, vec![4, 0x34, 0x12, 9, 0x01, 100, 0xFA, 0x00, 2, 0, 0]);
    reboot(&mut net, n);
    assert_eq!(scene_ids(&mut net, short), Vec::<u8>::new(), "an unknown version");
}

#[cfg(feature = "parent")]
#[test]
fn children_stored_in_another_version_are_not_restored() {
    let mut net = Net::new();
    let a = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let mut zed = Zed::new(&net.air, true);
    net.link(0, zed.id, 0);
    let sa = net.nodes[a].short();
    assert!(zed.join(&mut net, sa));
    net.run(2_000);
    assert_eq!(net.nodes[a].stack.child_count(), 1);
    let children = stored(&net, a, NvItem::children(0).id());
    reboot(&mut net, a);
    assert_eq!(net.nodes[a].stack.child_count(), 1, "restored");
    let mut other = children.clone();
    other[0] ^= 0xFF;
    put(&mut net, a, NvItem::children(0).id(), other);
    reboot(&mut net, a);
    assert_eq!(net.nodes[a].stack.child_count(), 0);
}

#[test]
fn a_bulb_restarted_with_its_new_trust_center_key_not_yet_verified_goes_on_with_it() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    net.run(5_000);
    let mut network = stored(&net, n, NvItem::Network.id());
    *network.last_mut().unwrap() = 1;
    put(&mut net, n, NvItem::Network.id(), network);
    reboot(&mut net, n);
    net.run(30_000);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    assert_ne!(stored(&net, n, NvItem::Network.id()).last(), Some(&1), "the key verified: the exchange went on");
    let _ = short;
}

#[test]
fn the_previous_key_flags_come_back_from_the_stored_network_as_they_were() {
    for alt in [0x01u8, 0x02] {
        let mut net = Net::new();
        let n = net.join_node();
        let short = net.nodes[n].short();
        let mut network = stored(&net, n, NvItem::Network.id());
        network[35] = alt;
        put(&mut net, n, NvItem::Network.id(), network);
        reboot(&mut net, n);
        let mut p = vec![zigbee::nwk::CMD_NETWORK_UPDATE, 0x01];
        p.extend_from_slice(&EXT_PAN.to_le_bytes());
        p.extend_from_slice(&[5, PAN as u8, (PAN >> 8) as u8]);
        net.coord.nwk_command(short, 1, &p);
        net.run(12_000);
        let network = stored(&net, n, NvItem::Network.id());
        assert_eq!((network[14], network[35]), (5, alt), "stored again with the update, {alt}");
    }
}

#[cfg(feature = "parent")]
#[test]
fn a_child_that_listens_comes_back_as_one_and_gets_its_frames_at_once() {
    let mut net = Net::new();
    let a = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let mut zed = Zed::new(&net.air, false);
    net.link(0, zed.id, 0);
    let sa = net.nodes[a].short();
    assert!(zed.join(&mut net, sa));
    net.run(2_000);
    reboot(&mut net, a);
    assert_eq!(net.nodes[a].stack.child_count(), 1);
    zed.rx.clear();
    net.coord.zcl(zed.short, 0x0006, 0x11, 0x01, &[]);
    net.run(300);
    zed.drain();
    let id = net.nodes[a].id;
    assert!(net.air.borrow().ports[id].pending.0.is_empty(), "not kept for a poll");
    assert!(zed.rx.iter().any(|(h, _)| h.dst == zed.short && h.src == 0x0000));
}

#[cfg(feature = "parent")]
#[test]
fn a_child_comes_back_with_its_timeout_counted_from_the_restart() {
    let mut net = Net::new();
    let a = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let mut zed = Zed::new(&net.air, true);
    net.link(0, zed.id, 0);
    let sa = net.nodes[a].short();
    assert!(zed.join(&mut net, sa));
    let mut h = zed.header(zigbee::nwk::FRAME_CMD, sa);
    h.radius = 1;
    zed.nwk_send(h, &[zigbee::nwk::CMD_TIMEOUT_REQUEST, 1, 0]);
    net.run(100);
    zed.poll(&mut net, 20);
    net.run(30_000);
    zed.poll(&mut net, 20);
    reboot(&mut net, a);
    net.run(110_000);
    assert_eq!(net.nodes[a].stack.child_count(), 1, "heard at the restart: two minutes from then");
    net.run(30_000);
    assert_eq!(net.nodes[a].stack.child_count(), 0, "gone after its two minutes");
}

#[test]
fn every_identifier_is_the_cores_or_the_applications() {
    for id in 0..=255u8 {
        let core = NvItem::of(id);
        assert!(core.is_none_or(|item| item.id().get() == id && NvId::from(item) == item.id()), "{id}: {core:?}");
        let app = std::panic::catch_unwind(|| AppItem::new(id)).ok();
        assert_eq!(app.map(|a| (a.get(), NvId::from(a).get(), a.id().get())), (core.is_none() && !matches!(id, 0 | 0xFF)).then_some((id, id, id)), "{id}");
    }
    assert_eq!((0..=255).filter_map(NvItem::of).count(), 18, "the records of the core");
    assert_eq!(NvItem::of(NvItem::MAX_ID), Some(NvItem::Reports1));
    assert!((NvItem::MAX_ID + 1..=255).all(|id| NvItem::of(id).is_none()), "the highest of the core");
    assert_eq!(LightApp::SCENES.get(), 5, "the lamp's record keeps its number");
    assert_eq!(LightApp::NV_LAST, LightApp::TRANSITIONS.get(), "the lamp's record of the transitions, above the core's records of a router");
    assert_eq!(LightApp::TRANSITIONS.get(), NvItem::MAX_ID + 1);
}

#[cfg(feature = "router")]
#[test]
fn a_router_neither_writes_nor_reads_the_record_of_an_end_device() {
    let mut net = Net::new();
    let n = net.join_node();
    net.run(60_000);
    let id = net.nodes[n].id;
    let end_device = NvItem::EndDevice as u8;
    assert!(!net.air.borrow().ports[id].nv_written.contains(&end_device), "never written");
    net.air.borrow_mut().ports[id].nv.insert(end_device, vec![1, 0x00, 0x00, 1, 2, 3, 4, 5, 6, 7, 8, 0x03, 8, 8]);
    reboot(&mut net, n);
    let s = &net.nodes[n].stack;
    assert_eq!((s.state(), s.parent_information(), s.heard_routers()), (State::Up, 0, 0), "nor taken from NV");
}

#[cfg(feature = "router")]
#[test]
fn a_network_record_the_nv_refuses_is_stored_once_it_takes_writes_again() {
    let mut net = Net::new();
    let n = net.join_node();
    net.run(1_000);
    let port = net.nodes[n].id;
    let network = NvItem::Network as u8;
    let written = |net: &Net| net.air.borrow().ports[port].nv_written.iter().filter(|&&i| i == network).count();
    {
        let mut air = net.air.borrow_mut();
        air.ports[port].nv_log = NvCounters::battery(4096);
        air.ports[port].nv_log.ready = false;
    }
    let (before, old) = (written(&net), net.nodes[n].short());
    let o = old.to_le_bytes();
    net.coord.nwk_command(0xFFFD, 30, &[0x03, 0x0D, o[0], o[1]]);
    net.run(1_000);
    assert_ne!(net.nodes[n].short(), old, "a new address after the conflict");
    assert_eq!(written(&net), before, "not stored while the supply is too low");
    net.air.borrow_mut().ports[port].nv_log.supply_back();
    net.run(10);
    assert_eq!(written(&net), before + 1, "owed, and stored once the NV takes writes");
}
