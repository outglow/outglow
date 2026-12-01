use crate::sim::*;
use zigbee::stack::State;

#[cfg(feature = "diagnostics")]
const DIAG: u16 = 0x0B05;

#[cfg(feature = "diagnostics")]
fn counter(net: &mut Net, short: u16, id: u16) -> u32 {
    let seq = net.coord.zcl(short, DIAG, 0x00, 0x00, &id.to_le_bytes());
    net.run(60);
    let rsp = net.coord.last_zcl(short, DIAG, 0x01).unwrap();
    assert_eq!(rsp[..6], [0x18, seq, 0x01, id as u8, (id >> 8) as u8, 0x00]);
    match rsp[6] {
        0x21 => u16::from_le_bytes([rsp[7], rsp[8]]) as u32,
        _ => u32::from_le_bytes([rsp[7], rsp[8], rsp[9], rsp[10]]),
    }
}

fn inject(net: &mut Net, n: usize, mpdu: &[u8]) {
    let id = net.nodes[n].id;
    net.air.borrow_mut().ports[id].queue.push_back((mpdu.to_vec(), 255));
    net.run(20);
}

#[cfg(feature = "diagnostics")]
#[test]
fn a_frame_whose_mac_header_does_not_parse_is_a_validation_drop() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let drops = counter(&mut net, short, 0x011A);
    inject(&mut net, n, &[0x41]);
    inject(&mut net, n, &[0x41, 0x88, 0x01, 0x62]);
    assert_eq!(counter(&mut net, short, 0x011A), drops + 2);
}

#[test]
fn mac_secured_frames_acknowledgements_and_reserved_frame_types_are_ignored() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let s = short.to_le_bytes();
    for fcf in [0x8849u16, 0x8802, 0x8844, 0x8845, 0x8846, 0x8847] {
        let f = fcf.to_le_bytes();
        inject(&mut net, n, &[f[0], f[1], 0x07, 0x62, 0x1A, s[0], s[1], 0x00, 0x00, 0x08, 0x02, s[0], s[1], 0, 0, 1, 1]);
    }
    net.run(200);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
}

#[cfg(feature = "diagnostics")]
#[test]
fn data_frames_for_another_pan_or_from_an_extended_address_are_not_taken() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let rx = counter(&mut net, short, 0x0102);
    let s = short.to_le_bytes();
    inject(&mut net, n, &[0x41, 0x88, 0x07, 0x63, 0x1A, s[0], s[1], 0x00, 0x00, 0x08, 0x00, s[0], s[1], 0, 0, 1, 1]);
    inject(&mut net, n, &[0x41, 0xC8, 0x07, 0x62, 0x1A, s[0], s[1], 1, 2, 3, 4, 5, 6, 7, 8, 0x08, 0x00, s[0], s[1], 0, 0, 1, 1]);
    assert_eq!(counter(&mut net, short, 0x0102), rx + 3, "counted as received (and the reads themselves), nothing more");
    assert_eq!(net.nodes[n].stack.state(), State::Up);
}

#[cfg(feature = "router")]
#[test]
fn a_data_request_without_a_source_address_is_answered_by_nothing() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let s = short.to_le_bytes();
    let t = net.now();
    inject(&mut net, n, &[0x03, 0x08, 0x07, 0x62, 0x1A, s[0], s[1], 0x04]);
    net.run(100);
    let sent = net.sent_by(net.nodes[n].id, t);
    assert!(sent.iter().all(|f| f[0] & 7 != 1 || f[5..7] == [0xFF, 0xFF]), "no frame for anyone in particular: {sent:02x?}");
}

#[cfg(feature = "router")]
fn beacons_from(net: &Net, n: usize, since: u32) -> usize {
    net.sent_by(net.nodes[n].id, since).iter().filter(|f| f[0] & 7 == 0).count()
}

#[cfg(feature = "router")]
#[test]
fn two_beacon_requests_close_together_get_one_beacon() {
    let mut net = Net::new();
    let n = net.join_node();
    net.run(1_000);
    let t = net.now();
    inject(&mut net, n, &[0x03, 0x08, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0x07]);
    let id = net.nodes[n].id;
    net.air.borrow_mut().ports[id].queue.push_back((vec![0x03, 0x08, 0x02, 0xFF, 0xFF, 0xFF, 0xFF, 0x07], 255));
    net.run(100);
    assert_eq!(beacons_from(&net, n, t), 1);
}

#[test]
fn an_orphan_notification_from_a_stranger_and_an_association_request_for_another_pan_get_nothing() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let s = short.to_le_bytes();
    net.run(1_000);
    let t = net.now();
    let mut orphan = vec![0x03, 0xC8, 0x03, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];
    orphan.extend_from_slice(&0x00124B00000000D1u64.to_le_bytes());
    orphan.push(0x06);
    inject(&mut net, n, &orphan);
    let mut assoc = vec![0x23, 0xC8, 0x04, 0x63, 0x1A, s[0], s[1], 0xFF, 0xFF];
    assoc.extend_from_slice(&0x00124B00000000D2u64.to_le_bytes());
    assoc.extend_from_slice(&[0x01, 0x8E]);
    inject(&mut net, n, &assoc);
    net.run(1_000);
    let sent = net.sent_by(net.nodes[n].id, t);
    assert!(sent.iter().all(|f| f[0] & 7 != 3), "no MAC command in answer: {sent:02x?}");
}

#[test]
fn a_read_sent_on_another_pan_is_not_answered() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    net.coord.set_pan(0x1A63);
    net.coord.zcl_rx.clear();
    net.coord.zcl(short, 0x0006, 0x00, 0x00, &[0x00, 0x00]);
    net.run(200);
    net.coord.set_pan(PAN);
    assert!(net.coord.zcl_rx.iter().all(|(s, _, _)| *s != short));
    let seq = net.coord.zcl(short, 0x0006, 0x00, 0x00, &[0x00, 0x00]);
    net.run(200);
    assert_eq!(net.coord.last_zcl(short, 0x0006, 0x01).unwrap()[1], seq);
}

#[cfg(all(feature = "parent", feature = "diagnostics"))]
#[test]
fn a_report_to_a_sleepy_child_counts_as_an_aps_unicast_sent() {
    let mut net = Net::new();
    let a = net.join_node();
    let sa = net.nodes[a].short();
    net.coord.permit(120);
    net.run(600);
    let mut zed = Zed::new(&net.air, true);
    net.link(0, zed.id, 0);
    assert!(zed.join(&mut net, sa));
    net.run(200);
    let ext = net.air.borrow().ports[net.nodes[a].id].ext;
    let mut bind = ext.to_le_bytes().to_vec();
    bind.push(1);
    bind.extend_from_slice(&0x0008u16.to_le_bytes());
    bind.push(3);
    bind.extend_from_slice(&zed.ext.to_le_bytes());
    bind.push(1);
    net.coord.zdo(sa, 0x0021, &bind);
    net.run(200);
    let first = counter(&mut net, sa, 0x0109);
    let idle = counter(&mut net, sa, 0x0109) - first;
    let sent = counter(&mut net, sa, 0x0109);
    net.coord.zcl(sa, 0x0008, 0x11, 0x00, &[50, 0, 0]);
    net.run(3_000);
    assert!(counter(&mut net, sa, 0x0109) - sent > idle, "the report held for the child counts");
}
