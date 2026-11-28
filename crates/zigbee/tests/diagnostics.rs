use std::collections::HashMap;

use crate::sim::*;
use zigbee::hal::ResetCause;
use zigbee::nwk;

const ON_OFF: u16 = 0x0006;
const DIAG: u16 = 0x0B05;
const MFR: u16 = 0x1141;
const ANALOG_INPUT: u16 = 0x000C;
const ANALOG_OUTPUT: u16 = 0x000D;
#[cfg(feature = "fragmentation")]
const BINARY_OUTPUT: u16 = 0x0010;

const RESETS: u16 = 0x0000;
const PERSISTENT_WRITES: u16 = 0x0001;
const MAC_RX_BCAST: u16 = 0x0100;
const MAC_RX_UCAST: u16 = 0x0102;
const MAC_TX_UCAST: u16 = 0x0103;
const MAC_TX_UCAST_RETRY: u16 = 0x0104;
#[cfg(feature = "router")]
const MAC_TX_UCAST_FAIL: u16 = 0x0105;
const APS_RX_UCAST: u16 = 0x0108;
const APS_TX_UCAST_SUCCESS: u16 = 0x0109;
#[cfg(feature = "router")]
const ROUTE_DISC: u16 = 0x010C;
#[cfg(feature = "router")]
const NWK_FC_FAILURE: u16 = 0x0112;
#[cfg(feature = "router")]
const BUFFER_FAILURES: u16 = 0x0117;
#[cfg(feature = "router")]
const RELAYED_UCAST: u16 = 0x0118;
const AVERAGE_RETRIES: u16 = 0x011B;
const UPTIME: u16 = 0x5000;
const CAUSE: u16 = 0x5001;
const WATCHDOG_RESETS: u16 = 0x5002;
#[cfg(feature = "router")]
const NEIGHBORS: u16 = 0x5003;
#[cfg(feature = "router")]
const RELAY_QUEUE_FULL: u16 = 0x5005;
#[cfg(feature = "router")]
const RELAY_NO_ROUTE: u16 = 0x5006;
#[cfg(feature = "router")]
const RELAY_MAC_FAIL: u16 = 0x5007;
#[cfg(feature = "router")]
const RELAY_DUPLICATE: u16 = 0x5008;
#[cfg(feature = "router")]
const NWK_STATUS_SENT: u16 = 0x5009;
#[cfg(feature = "router")]
const BCAST_QUEUE_FULL: u16 = 0x500B;

fn value_len(ty: u8, rest: &[u8]) -> usize {
    match ty {
        0x10 | 0x18 | 0x20 | 0x28 | 0x30 => 1,
        0x19 | 0x21 | 0x31 => 2,
        0x23 | 0x39 => 4,
        0x41 | 0x42 => 1 + rest[0] as usize,
        _ => panic!("type {ty:#x}"),
    }
}

fn records(rsp: &[u8]) -> HashMap<u16, (u8, Vec<u8>)> {
    let mut out = HashMap::new();
    let mut i = 0;
    while i + 3 <= rsp.len() {
        let id = u16::from_le_bytes([rsp[i], rsp[i + 1]]);
        let status = rsp[i + 2];
        i += 3;
        if status != 0 {
            continue;
        }
        let ty = rsp[i];
        let n = value_len(ty, &rsp[i + 1..]);
        out.insert(id, (ty, rsp[i + 1..i + 1 + n].to_vec()));
        i += 1 + n;
    }
    out
}

fn number(v: &[u8]) -> u32 {
    v.iter().rev().fold(0u32, |a, b| a << 8 | *b as u32)
}

fn ids(list: &[u16]) -> Vec<u8> {
    list.iter().flat_map(|a| a.to_le_bytes()).collect()
}

fn diag(net: &mut Net, short: u16, attrs: &[u16]) -> HashMap<u16, (u8, Vec<u8>)> {
    let seq = net.coord.zcl(short, DIAG, 0x00, 0x00, &ids(attrs));
    net.run(60);
    let rsp = net.coord.last_zcl(short, DIAG, 0x01).unwrap();
    assert_eq!(&rsp[..2], &[0x18, seq]);
    records(&rsp[3..])
}

fn diag1(net: &mut Net, short: u16, attr: u16) -> u32 {
    number(&diag(net, short, &[attr])[&attr].1)
}

fn mfr(net: &mut Net, short: u16, attrs: &[u16]) -> HashMap<u16, (u8, Vec<u8>)> {
    let seq = net.coord.zcl_mfr(short, DIAG, 0x00, MFR, 0x00, &ids(attrs));
    net.run(60);
    let rsp = net.coord.last_zcl_mfr(short, DIAG, 0x01).unwrap();
    assert_eq!(&rsp[..4], &[0x1C, 0x41, 0x11, seq]);
    records(&rsp[5..])
}

fn mfr1(net: &mut Net, short: u16, attr: u16) -> u32 {
    number(&mfr(net, short, &[attr])[&attr].1)
}

fn read_ep(net: &mut Net, short: u16, ep: u8, cluster: u16, attrs: &[u16]) -> HashMap<u16, (u8, Vec<u8>)> {
    let seq = net.coord.zcl_ep(short, ep, cluster, 0x00, 0x00, &ids(attrs));
    net.run(60);
    let rsp = net.coord.last_zcl_ep(short, ep, cluster, 0x01).unwrap();
    assert_eq!(&rsp[..2], &[0x18, seq]);
    records(&rsp[3..])
}

fn single(v: &[u8]) -> f32 {
    f32::from_le_bytes([v[0], v[1], v[2], v[3]])
}

fn discover(net: &mut Net, short: u16, ep: u8, cluster: u16, mfr_code: bool, start: u16) -> (bool, Vec<(u16, u8, u8)>) {
    let s = start.to_le_bytes();
    let rsp = if mfr_code {
        net.coord.zcl_mfr(short, cluster, 0x00, MFR, 0x15, &[s[0], s[1], 20]);
        net.run(60);
        net.coord.last_zcl_mfr(short, cluster, 0x16).unwrap()[5..].to_vec()
    } else {
        net.coord.zcl_ep(short, ep, cluster, 0x00, 0x15, &[s[0], s[1], 20]);
        net.run(60);
        net.coord.last_zcl_ep(short, ep, cluster, 0x16).unwrap()[3..].to_vec()
    };
    let complete = rsp[0] == 1;
    (complete, rsp[1..].chunks(4).map(|c| (u16::from_le_bytes([c[0], c[1]]), c[2], c[3])).collect())
}

fn peer(net: &mut Net, n: usize, short: u16) -> Zed {
    let me = net.nodes[n].short();
    let mut z = Zed::router(&net.air, short, me);
    net.link(0, z.id, 0);
    z.link_status(&[(me, 1)]);
    net.run(50);
    z
}

#[cfg(feature = "router")]
fn data_through(z: &mut Zed, dst: u16, discover: u8) -> zigbee::hal::TxStatus {
    let mut h = z.header(nwk::FRAME_DATA, dst);
    h.discover = discover;
    let seq = h.seq;
    z.nwk_send(h, &[0x00, 0x01, 0x06, 0x00, 0x04, 0x01, 0x01, seq, 0x18, seq, 0x0A, 0x00, 0x00, 0x10, 0x01])
}

fn skip(net: &mut Net, ms: u32) {
    net.air.borrow_mut().now += ms;
    net.run(3_000);
}

fn bind(net: &mut Net, n: usize, ep: u8, cluster: u16) -> u8 {
    let short = net.nodes[n].short();
    let ext = net.air.borrow().ports[net.nodes[n].id].ext;
    let mut p = ext.to_le_bytes().to_vec();
    p.push(ep);
    p.extend_from_slice(&cluster.to_le_bytes());
    p.push(3);
    p.extend_from_slice(&COORD_EXT.to_le_bytes());
    p.push(1);
    net.coord.zdo(short, 0x0021, &p);
    net.run(50);
    net.coord.last_zdo(short, 0x8021).unwrap()[1]
}

#[test]
fn the_diagnostics_attributes_are_those_of_the_table_with_its_types() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let (complete, first) = discover(&mut net, short, 1, DIAG, false, 0);
    assert!(!complete);
    let (complete, rest) = discover(&mut net, short, 1, DIAG, false, first.last().unwrap().0 + 1);
    assert!(complete);
    let all: Vec<(u16, u8)> = first.iter().chain(rest.iter()).map(|a| (a.0, a.1)).collect();
    let mut expected = vec![(0x0000, 0x21), (0x0001, 0x21), (0x0100, 0x23), (0x0101, 0x23), (0x0102, 0x23), (0x0103, 0x23)];
    expected.extend((0x0104..=0x011B).map(|id| (id, 0x21)));
    expected.extend([(0x011C, 0x20), (0x011D, 0x28), (0xFFFD, 0x21)]);
    assert_eq!(all, expected);
    for a in first.iter().chain(rest.iter()).filter(|a| a.0 != 0xFFFD) {
        assert_eq!(a.2, 0x05, "{:#06x}: readable, not writable, reportable", a.0);
    }
    assert_eq!(diag(&mut net, short, &[0xFFFD])[&0xFFFD], (0x21, vec![3, 0]));
    let mut m = Vec::new();
    loop {
        let from = m.last().map(|a: &(u16, u8, u8)| a.0 + 1).unwrap_or(0);
        let (complete, part) = discover(&mut net, short, 1, DIAG, true, from);
        m.extend(part);
        if complete {
            break;
        }
    }
    let mut expected: Vec<u16> = (0x5000..=0x501B).collect();
    expected.extend((0x5020..=0x5026).chain(0x5030..=0x5037).chain(0x5040..=0x5044).chain(0x5048..=0x504C));
    expected.extend((0x5050..=0x5053).chain(0x5058..=0x505D));
    assert_eq!(m.iter().map(|a| a.0).collect::<Vec<_>>(), expected);
    for a in &m {
        assert_eq!(a.2, if a.1 == 0x41 { 0x01 } else { 0x05 }, "{:#06x}", a.0);
    }
    assert!(diag(&mut net, short, &[UPTIME]).is_empty(), "no 0x5000 without the manufacturer code");
    let seq = net.coord.zcl_mfr(short, DIAG, 0x00, 0x1234, 0x00, &ids(&[UPTIME]));
    net.run(60);
    assert_eq!(net.coord.last_zcl_mfr(short, DIAG, 0x0B).unwrap(), vec![0x1C, 0x34, 0x12, seq, 0x0B, 0x00, 0x81], "another code");
    let seq = net.coord.zcl(short, DIAG, 0x00, 0x02, &[0x02, 0x01, 0x23, 0, 0, 0, 0]);
    net.run(60);
    assert_eq!(net.coord.last_zcl(short, DIAG, 0x04).unwrap(), vec![0x18, seq, 0x04, 0x88, 0x02, 0x01]);
}

#[test]
fn last_message_lqi_and_rssi_are_those_of_the_read_itself() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    for lqi in [255u8, 180, 60] {
        net.link(0, net.nodes[n].id, lqi);
        let r = diag(&mut net, short, &[0x011C, 0x011D]);
        assert_eq!(r[&0x011C], (0x20, vec![lqi]));
        assert_eq!(r[&0x011D], (0x28, vec![(lqi as i32 * 84 / 255 - 99) as i8 as u8]));
    }
}

#[test]
fn the_counters_follow_what_the_bulb_receives_and_sends() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let attrs = [MAC_RX_UCAST, MAC_TX_UCAST, APS_RX_UCAST, APS_TX_UCAST_SUCCESS, MAC_RX_BCAST];
    let before = diag(&mut net, short, &attrs);
    for _ in 0..5 {
        net.coord.zcl(short, ON_OFF, 0x01, 0x02, &[]);
        net.run(100);
    }
    let after = diag(&mut net, short, &attrs);
    let d = |a: u16| number(&after[&a].1) - number(&before[&a].1);
    assert!(d(MAC_RX_UCAST) >= 6, "{}", d(MAC_RX_UCAST));
    assert_eq!(d(APS_RX_UCAST), 6);
    assert!(d(MAC_TX_UCAST) >= 12, "{}", d(MAC_TX_UCAST));
    assert_eq!(d(APS_TX_UCAST_SUCCESS), 12, "6 acknowledgements and 6 responses");
    net.run(31_000);
    assert!(diag1(&mut net, short, MAC_RX_BCAST) >= number(&after[&MAC_RX_BCAST].1) + 2);
}

#[test]
fn mac_retries_are_counted_per_transmission_and_per_aps_message() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let id = net.nodes[n].id;
    assert_eq!(diag1(&mut net, short, AVERAGE_RETRIES), 0);
    let r0 = diag1(&mut net, short, MAC_TX_UCAST_RETRY);
    net.air.borrow_mut().ports[id].next_attempts = 4;
    diag1(&mut net, short, RESETS);
    assert_eq!(diag1(&mut net, short, MAC_TX_UCAST_RETRY), r0 + 3);
    net.air.borrow_mut().ports[id].next_attempts = 200;
    diag1(&mut net, short, RESETS);
    let avg = diag1(&mut net, short, AVERAGE_RETRIES);
    assert!(avg >= 1, "{avg}");
    let pv = single(&read_ep(&mut net, short, 3, ANALOG_INPUT, &[0x0055])[&0x0055].1);
    assert!(pv <= avg as f32 + 0.5 && pv >= avg as f32 * 0.8, "{pv} vs {avg}");
    assert_eq!(pv, (pv * 100.0).round() / 100.0, "hundredths");
}

#[cfg(feature = "router")]
#[test]
fn relayed_frames_are_counted_and_so_are_those_lost_by_cause() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let mut x = peer(&mut net, n, 0x2B02);
    let y = peer(&mut net, n, 0x3C03);
    net.link(x.id, y.id, 0);
    let all = [RELAY_QUEUE_FULL, RELAY_NO_ROUTE, RELAY_MAC_FAIL, RELAY_DUPLICATE, NWK_STATUS_SENT, NEIGHBORS];
    let m0 = mfr(&mut net, short, &all);
    let m = |net: &mut Net, a: u16| mfr1(net, short, a) - number(&m0[&a].1);
    assert_eq!(number(&m0[&NEIGHBORS].1), 3, "the coordinator, x and y");
    let s0 = diag(&mut net, short, &[RELAYED_UCAST, MAC_TX_UCAST_FAIL, MAC_TX_UCAST_RETRY, NWK_FC_FAILURE, ROUTE_DISC, BUFFER_FAILURES]);
    let s = |net: &mut Net, a: u16| diag1(net, short, a) - number(&s0[&a].1);
    data_through(&mut x, y.short, 0);
    net.run(100);
    assert_eq!(s(&mut net, RELAYED_UCAST), 1);
    let copy = net.air.borrow().log.iter().rev().find(|e| e.1 == x.id).unwrap().2.clone();
    net.air.borrow_mut().transmit(x.id, &copy);
    net.run(100);
    assert_eq!(s(&mut net, NWK_FC_FAILURE), 1);
    assert_eq!(m(&mut net, RELAY_DUPLICATE), 1);
    assert_eq!(s(&mut net, RELAYED_UCAST), 1);
    net.air.borrow_mut().ports[y.id].powered = false;
    data_through(&mut x, y.short, 0);
    net.run(1_000);
    assert_eq!(m(&mut net, RELAY_MAC_FAIL), 1);
    assert_eq!(s(&mut net, MAC_TX_UCAST_FAIL), 3);
    assert_eq!(s(&mut net, MAC_TX_UCAST_RETRY), 9);
    assert_eq!(m(&mut net, NWK_STATUS_SENT), 1);
    data_through(&mut x, 0x4D4D, 0);
    net.run(500);
    assert_eq!(m(&mut net, RELAY_NO_ROUTE), 1);
    assert_eq!(m(&mut net, NWK_STATUS_SENT), 2);
    data_through(&mut x, 0x4D4E, 1);
    net.run(7_000);
    assert_eq!(s(&mut net, ROUTE_DISC), 1);
    assert_eq!(m(&mut net, RELAY_NO_ROUTE), 2);
    for k in 0..14u16 {
        data_through(&mut x, 0x4E00 + k, 1);
        net.run(30);
    }
    net.run(8_000);
    assert_eq!(m(&mut net, RELAY_QUEUE_FULL), 4);
    let bcast_full = mfr1(&mut net, short, BCAST_QUEUE_FULL);
    assert!(bcast_full > 0);
    assert_eq!(s(&mut net, BUFFER_FAILURES), 4 + bcast_full);
    assert_eq!(m(&mut net, RELAY_NO_ROUTE), 12);
    assert_eq!(s(&mut net, RELAYED_UCAST), 1);
}

#[test]
fn no_frame_costs_a_flash_write_and_the_counters_are_stored_once_an_hour() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let id = net.nodes[n].id;
    net.run(5_000);
    let w0 = net.air.borrow().ports[id].nv_writes;
    let p0 = diag1(&mut net, short, PERSISTENT_WRITES);
    for _ in 0..100 {
        net.coord.zcl(short, ON_OFF, 0x00, 0x00, &[0x00, 0x00]);
        net.run(50);
    }
    assert_eq!(net.air.borrow().ports[id].nv_writes, w0);
    assert_eq!(diag1(&mut net, short, PERSISTENT_WRITES), p0);
    assert!(!net.air.borrow().ports[id].nv.contains_key(&15), "no snapshot yet");
    let rx = diag1(&mut net, short, MAC_RX_UCAST);
    skip(&mut net, 1_800_000);
    assert_eq!(net.air.borrow().ports[id].nv_writes, w0 + 1);
    assert!(net.air.borrow().ports[id].nv.contains_key(&15));
    assert_eq!(diag1(&mut net, short, PERSISTENT_WRITES), p0 + 1);
    skip(&mut net, 1_800_000);
    assert_eq!(net.air.borrow().ports[id].nv_writes, w0 + 1, "not before the hour is over");
    skip(&mut net, 1_800_000);
    assert_eq!(net.air.borrow().ports[id].nv_writes, w0 + 2);
    net.power_cycle(n);
    net.run(3_000);
    let after = diag1(&mut net, short, MAC_RX_UCAST);
    assert!(after > rx && after < rx + 20, "{rx} -> {after}");
}

#[test]
fn every_start_is_counted_exactly_and_a_warm_one_keeps_every_counter() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let id = net.nodes[n].id;
    assert_eq!(diag1(&mut net, short, RESETS), 1);
    assert_eq!(mfr1(&mut net, short, CAUSE), 0, "power-on");
    for k in 2..=4 {
        let w = net.air.borrow().ports[id].nv_writes;
        net.power_cycle(n);
        assert_eq!(net.air.borrow().ports[id].nv_writes, w + 1);
        net.run(3_000);
        assert_eq!(diag1(&mut net, short, RESETS), k);
    }
    assert_eq!(mfr1(&mut net, short, WATCHDOG_RESETS), 0);
    for _ in 0..10 {
        net.coord.zcl(short, ON_OFF, 0x00, 0x00, &[0x00, 0x00]);
        net.run(50);
    }
    net.run(1_100);
    let rx = diag1(&mut net, short, MAC_RX_UCAST);
    let w = net.air.borrow().ports[id].nv_writes;
    net.air.borrow_mut().ports[id].reset_cause = ResetCause::Watchdog;
    net.power_cycle(n);
    assert_eq!(net.air.borrow().ports[id].nv_writes, w + 2, "the start, and the counters the RAM kept");
    net.run(3_000);
    let m = mfr(&mut net, short, &[CAUSE, WATCHDOG_RESETS, UPTIME]);
    assert_eq!(number(&m[&CAUSE].1), 1);
    assert_eq!(number(&m[&WATCHDOG_RESETS].1), 1);
    assert!(number(&m[&UPTIME].1) <= 4);
    assert_eq!(diag1(&mut net, short, RESETS), 5);
    assert!(diag1(&mut net, short, MAC_RX_UCAST) > rx);
    net.air.borrow_mut().ports[id].reset_cause = ResetCause::PowerOn;
    net.power_cycle(n);
    net.run(3_000);
    assert!(diag1(&mut net, short, MAC_RX_UCAST) >= rx);
    assert_eq!(mfr1(&mut net, short, WATCHDOG_RESETS), 1);
}

#[test]
fn the_manufacturers_command_clears_every_counter() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    net.power_cycle(n);
    net.run(3_000);
    assert!(diag1(&mut net, short, MAC_RX_UCAST) > 0);
    let seq = net.coord.zcl_mfr(short, DIAG, 0x01, MFR, 0x00, &[]);
    net.run(100);
    assert_eq!(net.coord.last_zcl_mfr(short, DIAG, 0x0B).unwrap(), vec![0x1C, 0x41, 0x11, seq, 0x0B, 0x00, 0x00]);
    assert_eq!(diag1(&mut net, short, RESETS), 0);
    assert!(diag1(&mut net, short, MAC_RX_UCAST) <= 3);
    let seq = net.coord.zcl(short, DIAG, 0x01, 0x00, &[]);
    net.run(100);
    assert_eq!(net.coord.last_zcl(short, DIAG, 0x0B).unwrap(), vec![0x18, seq, 0x0B, 0x00, 0x81]);
    net.power_cycle(n);
    net.run(3_000);
    assert_eq!(diag1(&mut net, short, RESETS), 1);
}

#[test]
fn diagnostic_attributes_are_reported_and_the_configuration_is_kept() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    assert_eq!(bind(&mut net, n, 1, DIAG), 0x00);
    let seq = net.coord.zcl(short, DIAG, 0x00, 0x06, &[0x00, 0x02, 0x01, 0x23, 1, 0, 0, 0, 5, 0, 0, 0]);
    net.run(60);
    assert_eq!(net.coord.last_zcl(short, DIAG, 0x07).unwrap(), vec![0x18, seq, 0x07, 0x00]);
    let seq = net.coord.zcl_mfr(short, DIAG, 0x00, MFR, 0x06, &[0x00, 0x00, 0x50, 0x23, 0, 0, 10, 0, 0xFF, 0xFF, 0xFF, 0xFF]);
    net.run(60);
    assert_eq!(net.coord.last_zcl_mfr(short, DIAG, 0x07).unwrap(), vec![0x1C, 0x41, 0x11, seq, 0x07, 0x00]);
    let reports = |net: &Net, mfr: bool| {
        net.coord.zcl_rx.iter().filter(|e| e.1 == DIAG && (e.2[0] & 0x04 != 0) == mfr && e.2[if mfr { 4 } else { 2 }] == 0x0A).count()
    };
    let r0 = reports(&net, false);
    for _ in 0..6 {
        net.coord.zcl(short, ON_OFF, 0x00, 0x00, &[0x00, 0x00]);
        net.run(300);
    }
    net.run(1_100);
    assert!(reports(&net, false) > r0);
    let last = net.coord.zcl_rx.iter().rev().find(|e| e.1 == DIAG && e.2[2] == 0x0A).unwrap().2.clone();
    assert_eq!(&last[3..6], &[0x02, 0x01, 0x23]);
    net.run(11_000);
    assert!(reports(&net, true) >= 1);
    let last = net.coord.zcl_rx.iter().rev().find(|e| e.1 == DIAG && e.2[0] == 0x1C && e.2[4] == 0x0A).unwrap().2.clone();
    assert_eq!(&last[..3], &[0x1C, 0x41, 0x11]);
    assert_eq!(&last[5..8], &[0x00, 0x50, 0x23]);
    net.power_cycle(n);
    net.run(3_000);
    let seq = net.coord.zcl(short, DIAG, 0x00, 0x08, &[0x00, 0x02, 0x01]);
    net.run(60);
    assert_eq!(net.coord.last_zcl(short, DIAG, 0x09).unwrap(), vec![0x18, seq, 0x09, 0x00, 0x00, 0x02, 0x01, 0x23, 1, 0, 0, 0, 5, 0, 0, 0]);
    net.coord.zcl(short, DIAG, 0x00, 0x06, &[0x00, 0x02, 0x01, 0x23, 0, 0, 0xFF, 0xFF, 0, 0, 0, 0]);
    net.run(60);
    let seq = net.coord.zcl(short, DIAG, 0x00, 0x08, &[0x00, 0x02, 0x01]);
    net.run(60);
    assert_eq!(net.coord.last_zcl(short, DIAG, 0x09).unwrap(), vec![0x18, seq, 0x09, 0x00, 0x00, 0x02, 0x01, 0x23, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]);
}

#[cfg(feature = "fragmentation")]
#[test]
fn the_object_endpoints_describe_themselves() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let r = read_ep(&mut net, short, 2, ANALOG_INPUT, &[0x001C, 0x0041, 0x0045, 0x0051, 0x0055, 0x006A, 0x006F, 0x0075, 0x0100, 0xFFFD]);
    assert_eq!(r[&0x001C].1[1..], *b"Relayed frames lost");
    assert_eq!(single(&r[&0x0045].1), 0.0);
    assert!(single(&r[&0x0041].1) >= 65535.0);
    assert_eq!(single(&r[&0x006A].1), 1.0);
    assert_eq!(r[&0x0051], (0x10, vec![0]));
    assert_eq!(r[&0x006F], (0x18, vec![0]));
    assert_eq!(r[&0x0055].0, 0x39);
    assert_eq!(r[&0x0075], (0x31, vec![95, 0]), "a count has no unit: BACnet no-units");
    assert_eq!(number(&r[&0x0100].1), 0x000C_0000, "Count");
    assert_eq!(r[&0xFFFD], (0x21, vec![1, 0]));
    let r = read_ep(&mut net, short, 4, ANALOG_INPUT, &[0x001C, 0x0075, 0x0100, 0x0055]);
    assert_eq!(r[&0x001C].1[1..], *b"Radio time lent to BLE");
    assert_eq!(r[&0x0075], (0x31, vec![98, 0]), "percent");
    assert_eq!(number(&r[&0x0100].1), 0x0004_0000, "Percentage");
    assert_eq!(single(&r[&0x0055].1), 0.0, "no BLE in the simulation");
    let r = read_ep(&mut net, short, 5, ANALOG_INPUT, &[0x0055]);
    assert_eq!(single(&r[&0x0055].1), 1.0, "the coordinator");
    let r = read_ep(&mut net, short, 7, BINARY_OUTPUT, &[0x001C, 0x0055, 0x0051, 0x006F]);
    assert_eq!(r[&0x001C].1[1..], *b"Allow end devices to join");
    assert_eq!(r[&0x0055], (0x10, vec![1]));
    let r = read_ep(&mut net, short, 8, ANALOG_OUTPUT, &[0x001C, 0x0055, 0x0041, 0x0075]);
    assert_eq!(r[&0x001C].1[1..], *b"BLE window after power-on");
    assert_eq!(single(&r[&0x0055].1), 0.0);
    assert_eq!(single(&r[&0x0041].1), 1440.0);
    assert_eq!(r[&0x0075], (0x31, vec![72, 0]), "minutes");
    let seq = net.coord.zcl_ep(short, 2, ON_OFF, 0x01, 0x00, &[]);
    net.run(60);
    assert_eq!(net.coord.last_zcl_ep(short, 2, ON_OFF, 0x0B).unwrap(), vec![0x18, seq, 0x0B, 0x00, 0xC3]);
    let seq = net.coord.zcl_ep(short, 2, ANALOG_INPUT, 0x00, 0x02, &[0x55, 0x00, 0x39, 0, 0, 0, 0]);
    net.run(60);
    assert_eq!(net.coord.last_zcl_ep(short, 2, ANALOG_INPUT, 0x04).unwrap(), vec![0x18, seq, 0x04, 0x88, 0x55, 0x00]);
}

#[cfg(feature = "parent")]
fn beacon(net: &mut Net, n: usize) -> zigbee::mac::Beacon {
    let id = net.nodes[n].id;
    let t = net.now();
    let scanner = net.air.borrow_mut().add_port(0x1111);
    net.air.borrow_mut().transmit(scanner, &[0x03, 0x08, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0x07]);
    net.run(60);
    let f = net.sent_by(id, t).into_iter().find(|f| f[0] & 7 == 0).unwrap();
    let (h, off) = zigbee::mac::Header::parse(&f).unwrap();
    zigbee::mac::Beacon::parse(&h, &f[off..]).unwrap()
}

fn write_ep(net: &mut Net, short: u16, ep: u8, cluster: u16, ty: u8, value: &[u8]) -> Vec<u8> {
    let mut p = vec![0x55, 0x00, ty];
    p.extend_from_slice(value);
    net.coord.zcl_ep(short, ep, cluster, 0x00, 0x02, &p);
    net.run(60);
    net.coord.last_zcl_ep(short, ep, cluster, 0x04).unwrap()[3..].to_vec()
}

#[cfg(feature = "parent")]
#[test]
fn with_end_devices_not_allowed_none_joins_and_those_there_stay() {
    let mut net = Net::new();
    let a = net.join_node();
    let sa = net.nodes[a].short();
    net.coord.permit(250);
    net.run(600);
    let mut first = Zed::new(&net.air, true);
    net.link(0, first.id, 0);
    assert!(first.join(&mut net, sa));
    net.run(200);
    assert!(beacon(&mut net, a).end_device_capacity);
    assert_eq!(write_ep(&mut net, sa, 7, BINARY_OUTPUT, 0x10, &[0]), vec![0x00]);
    assert!(!net.nodes[a].stack.allows_children());
    let b = beacon(&mut net, a);
    assert!(!b.end_device_capacity && b.router_capacity);
    let mut second = Zed::new(&net.air, true);
    net.link(0, second.id, 0);
    assert!(!second.join(&mut net, sa));
    assert_eq!(second.mac_rx.iter().filter(|(_, p)| p[0] == 0x02).map(|(_, p)| p[3]).next(), Some(0x01));
    assert_eq!(net.nodes[a].stack.child_count(), 1, "the child that was there stays");
    net.power_cycle(a);
    net.run(3_000);
    assert!(!net.nodes[a].stack.allows_children());
    assert_eq!(write_ep(&mut net, sa, 7, BINARY_OUTPUT, 0x10, &[2]), vec![0x87, 0x55, 0x00]);
    assert_eq!(write_ep(&mut net, sa, 7, BINARY_OUTPUT, 0x10, &[1]), vec![0x00]);
    assert!(beacon(&mut net, a).end_device_capacity);
}

#[test]
fn the_ble_window_takes_whole_minutes_in_range_and_is_kept() {
    use zigbee::stack::BleMode;
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    assert_eq!(net.nodes[n].stack.ble_mode(), BleMode::On);
    let r = read_ep(&mut net, short, 8, ANALOG_OUTPUT, &[0x0055]);
    assert_eq!(single(&r[&0x0055].1), 0.0);
    assert_eq!(write_ep(&mut net, short, 8, ANALOG_OUTPUT, 0x39, &30.0f32.to_le_bytes()), vec![0x00]);
    assert_eq!((net.nodes[n].stack.ble_mode(), net.nodes[n].stack.ble_window_minutes()), (BleMode::Window, 30));
    for bad in [30.5f32, -1.0, 1441.0, f32::NAN] {
        assert_eq!(write_ep(&mut net, short, 8, ANALOG_OUTPUT, 0x39, &bad.to_le_bytes()), vec![0x87, 0x55, 0x00], "{bad}");
    }
    assert_eq!(write_ep(&mut net, short, 8, ANALOG_OUTPUT, 0x21, &[1, 0]), vec![0x8D, 0x55, 0x00], "wrong type");
    net.power_cycle(n);
    net.run(3_000);
    assert_eq!((net.nodes[n].stack.ble_mode(), net.nodes[n].stack.ble_window_minutes()), (BleMode::Window, 30));
    let r = read_ep(&mut net, short, 8, ANALOG_OUTPUT, &[0x0055]);
    assert_eq!(single(&r[&0x0055].1), 30.0);
    assert_eq!(write_ep(&mut net, short, 8, ANALOG_OUTPUT, 0x39, &0.0f32.to_le_bytes()), vec![0x00]);
    assert_eq!(net.nodes[n].stack.ble_mode(), BleMode::On);
    assert_eq!(write_ep(&mut net, short, 8, ANALOG_OUTPUT, 0x39, &30.0f32.to_le_bytes()), vec![0x00]);
    net.coord.zdo(short, 0x0034, &[0; 9]);
    net.run(2_000);
    assert_eq!(net.nodes[n].stack.ble_mode(), BleMode::On);
}

#[test]
fn an_analog_input_is_reported_through_the_binding_of_its_endpoint() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    assert_eq!(bind(&mut net, n, 5, ANALOG_INPUT), 0x00);
    assert_eq!(bind(&mut net, n, 6, ANALOG_INPUT), 0x00);
    assert_eq!(bind(&mut net, n, 9, ANALOG_INPUT), 0x82, "no such endpoint");
    let seq = net.coord.zcl_ep(short, 5, ANALOG_INPUT, 0x00, 0x06, &[0x00, 0x55, 0x00, 0x39, 0, 0, 0xE8, 0xFD, 0, 0, 0x80, 0x3F]);
    net.run(60);
    assert_eq!(net.coord.last_zcl_ep(short, 5, ANALOG_INPUT, 0x07).unwrap(), vec![0x18, seq, 0x07, 0x00]);
    let seq = net.coord.zcl_ep(short, 5, ANALOG_INPUT, 0x00, 0x06, &[0x00, 0x1C, 0x00, 0x42, 0, 0, 10, 0]);
    net.run(60);
    assert_eq!(net.coord.last_zcl_ep(short, 5, ANALOG_INPUT, 0x07).unwrap(), vec![0x18, seq, 0x07, 0x8C, 0x00, 0x1C, 0x00]);
    let reports = |net: &Net| {
        net.coord.zcl_rx.iter().zip(net.coord.zcl_rx_ep.iter()).filter(|((_, c, f), e)| *c == ANALOG_INPUT && **e == 5 && f.get(2) == Some(&0x0A)).count()
    };
    let r0 = reports(&net);
    let _x = peer(&mut net, n, 0x2B02);
    net.run(1_500);
    assert_eq!(reports(&net), r0 + 1, "one report, through the one binding of endpoint 5");
    let rep = net.coord.last_zcl_ep(short, 5, ANALOG_INPUT, 0x0A).expect("a report");
    assert_eq!(&rep[3..6], &[0x55, 0x00, 0x39]);
    assert_eq!(single(&rep[6..10]), 2.0);
    assert!(net.coord.last_zcl_ep(short, 1, ANALOG_INPUT, 0x0A).is_none());
}

#[cfg(feature = "router")]
#[test]
fn the_network_tables_and_the_event_log_can_be_read() {
    let mut net = Net::new();
    let a = net.join_node();
    let b = net.join_node();
    net.run(65_000);
    let short = net.nodes[a].short();
    let other = net.nodes[b].short();
    let p = mfr(&mut net, short, &[0x5030, 0x5031, 0x5032, 0x5034, 0x5036, 0x5037]);
    let channel = net.air.borrow().ports[net.nodes[a].id].channel;
    assert_eq!(number(&p[&0x5030].1), channel as u32);
    assert_eq!(p[&0x5032].0, 0x41);
    assert_eq!(p[&0x5032].1.len(), 9, "an 8-byte extended PAN identifier");
    let noise = mfr(&mut net, short, &[0x501A, 0x501B]);
    assert_eq!(noise[&0x501A].1, vec![(-97i8) as u8]);
    let r = mfr(&mut net, short, &[0x5020, 0x5021, 0x5022]);
    assert_eq!(number(&r[&0x5020].1), 0x0000, "first hop to the coordinator");
    assert!(number(&r[&0x5021].1) >= 1 && number(&r[&0x5021].1) <= 7, "a link cost");
    let h = mfr(&mut net, short, &[0x5015, 0x5016, 0x5017, 0x5018, 0x5019]);
    let heard: u32 = h.values().map(|v| number(&v.1)).sum();
    assert!(heard > 0, "frames in the RSSI histogram");
    let mut entries = Vec::new();
    for page in 0x5050..=0x5053u16 {
        let t = mfr(&mut net, short, &[page]);
        let (ty, v) = &t[&page];
        assert_eq!(*ty, 0x41);
        assert_eq!(v[0] as usize, 4 * 15, "four entries of 15 bytes a page");
        for e in v[1..].chunks(15) {
            if e[5] & 1 != 0 {
                entries.push((u16::from_le_bytes([e[0], e[1]]), e[2], u16::from_le_bytes([e[7], e[8]]), e[11]));
            }
        }
    }
    let coord = entries.iter().find(|e| e.0 == 0x0000).expect("the coordinator in the neighbor table");
    assert!(coord.1 > 0 && coord.2 > 0, "LQI and frames heard: {coord:?}");
    assert!(entries.iter().any(|e| e.0 == other), "the other bulb in the neighbor table: {entries:?}");
    let log = mfr(&mut net, short, &[0x5058]);
    let (ty, v) = &log[&0x5058];
    assert_eq!(*ty, 0x41);
    let mut kinds = Vec::new();
    let mut seqs = Vec::new();
    for page in 0x5058..=0x505Du16 {
        let l = mfr(&mut net, short, &[page]);
        let v = &l[&page].1;
        assert_eq!(v[0] as usize % 12, 0);
        kinds.extend(v[1..].chunks(12).map(|e| e[3]));
        seqs.extend(v[1..].chunks(12).map(|e| u16::from_le_bytes([e[0], e[1]])));
    }
    assert!(seqs.windows(2).all(|w| w[0] == w[1] + 1), "{seqs:?}");
    assert!(v[0] > 0);
    assert!(kinds.contains(&1), "start: {kinds:?}");
    assert!(kinds.contains(&2), "on the network: {kinds:?}");
    assert!(kinds.contains(&5), "a neighbor added: {kinds:?}");
    let seq = net.coord.zcl_mfr(short, DIAG, 0x00, MFR, 0x06, &[0x00, 0x50, 0x50, 0x41, 0x00, 0x00, 0x10, 0x0e]);
    net.run(60);
    let rsp = net.coord.last_zcl_mfr(short, DIAG, 0x07).unwrap();
    assert_eq!(rsp[3], seq);
    assert_eq!(rsp[5], 0x8C, "UNREPORTABLE_ATTRIBUTE");
}

#[cfg(feature = "router")]
fn entry(net: &mut Net, short: u16, of: u16) -> Option<(u8, bool, u8, u8)> {
    for page in 0x5050..=0x5053u16 {
        let seq = net.coord.zcl_mfr(short, DIAG, 0x00, MFR, 0x00, &ids(&[page]));
        net.run(200);
        let Some(rsp) = net.coord.last_zcl_mfr(short, DIAG, 0x01) else { continue };
        if rsp[3] != seq {
            continue;
        }
        let r = records(&rsp[5..]);
        let Some((_, v)) = r.get(&page) else { continue };
        for e in v[1..].chunks(15) {
            if e[5] & 1 != 0 && u16::from_le_bytes([e[0], e[1]]) == of {
                return Some(((e[5] >> 4) & 7, e[5] & 0x80 != 0, e[14], e[2]));
            }
        }
    }
    None
}

#[cfg(feature = "router")]
#[test]
fn the_link_cost_comes_from_the_measured_delivery_once_there_is_enough() {
    let mut net = Net::new();
    let a = net.join_node();
    let b = net.join_node();
    net.run(20_000);
    let (ida, idb) = (net.nodes[a].id, net.nodes[b].id);
    let (sa, sb) = (net.nodes[a].short(), net.nodes[b].short());
    net.link(0, ida, 230);
    net.lossy(0, ida, 35);
    net.link(0, idb, 80);
    net.link(ida, idb, 0);
    net.run(60_000);
    let (cost_b, measured_b, _, lqi_b) = entry(&mut net, sb, 0x0000).expect("the coordinator in b's table");
    assert!(!measured_b);
    assert!(cost_b == cost_by_lqi(lqi_b) && cost_b > 1, "by the LQI ({lqi_b}): cost {cost_b}");
    for _ in 0..40 {
        net.coord.zcl(sa, DIAG, 0x00, 0x00, &ids(&[RESETS]));
        net.coord.zcl(sb, DIAG, 0x00, 0x00, &ids(&[RESETS]));
        net.run(300);
    }
    net.lossy(0, ida, 0);
    let (cost_a, measured_a, p_a, _) = entry(&mut net, sa, 0x0000).expect("the coordinator in a's table");
    assert!(measured_a, "enough attempts to measure");
    assert!(p_a < 160 && cost_a == 7, "a third lost each way: p {p_a}/255, cost {cost_a}");
    let (cost_b, measured_b, p_b, _) = entry(&mut net, sb, 0x0000).unwrap();
    assert!(measured_b && p_b >= 231 && cost_b == 1, "nothing lost: p {p_b}/255, cost {cost_b}");
    assert_eq!(mfr1(&mut net, sb, 0x5021), 1);
}

#[cfg(feature = "router")]
#[test]
fn a_neighbour_back_from_a_power_cut_long_enough_to_go_stale_is_measured_anew_from_its_lqi() {
    let mut net = Net::new();
    let a = net.join_node();
    let b = net.join_node();
    let (sa, sb, idb) = (net.nodes[a].short(), net.nodes[b].short(), net.nodes[b].id);
    net.link(0, idb, 0);
    net.coord.via.insert(sb, sa);
    net.run(70_000);
    let ask_b = |net: &mut Net, n: usize| {
        for _ in 0..n {
            net.coord.zcl(sb, DIAG, 0x00, 0x00, &ids(&[RESETS]));
            net.run(1_000);
        }
    };
    ask_b(&mut net, 2);
    let (cost, _, _, lqi) = entry(&mut net, sa, sb).expect("b in a's table");
    assert_eq!(cost, cost_by_lqi(lqi), "a good link before the cut");
    net.set_power(b, false);
    ask_b(&mut net, 4);
    let (cost, measured, p, _) = entry(&mut net, sa, sb).unwrap();
    assert!(measured && p < 160 && cost == 7, "the attempts lost to the cut: p {p}/255, cost {cost}");
    net.run(75_000);
    assert!(stale_events(&mut net, sa).contains(&sb), "b went stale at a");
    ask_b(&mut net, 2);
    net.power_cycle(b);
    net.set_power(b, true);
    net.run(5_000);
    let (cost, measured, _, lqi) = entry(&mut net, sa, sb).unwrap();
    assert!(!measured && cost == cost_by_lqi(lqi), "one link status after b is back, the cost of its LQI: {cost}");
    ask_b(&mut net, 20);
    let (cost, measured, p, _) = entry(&mut net, sa, sb).unwrap();
    assert!(measured && p >= 231 && cost == 1, "and then the delivery measured since: p {p}/255, cost {cost}");
}

fn cost_by_lqi(lqi: u8) -> u8 {
    let dbm = lqi as f64 * 84.0 / 255.0 - 99.0;
    match dbm {
        d if d >= -60.0 => 1,
        d if d >= -68.0 => 2,
        d if d >= -76.0 => 3,
        d if d >= -84.0 => 5,
        _ => 7,
    }
}

#[test]
fn the_initial_link_cost_follows_the_lqi_table() {
    for lqi in 0..=255u8 {
        assert_eq!(nwk::cost_from_lqi(lqi), cost_by_lqi(lqi), "LQI {lqi}");
    }
}

#[cfg(feature = "router")]
fn stale_events(net: &mut Net, short: u16) -> Vec<u16> {
    let mut out = Vec::new();
    for page in 0x5058..=0x505Du16 {
        let l = mfr(net, short, &[page]);
        for e in l[&page].1[1..].chunks(12) {
            if e[3] == 6 {
                out.push(u16::from_le_bytes([e[8], e[9]]));
            }
        }
    }
    out
}

#[cfg(feature = "router")]
#[test]
fn a_neighbor_never_confirmed_by_a_link_status_does_not_go_stale() {
    let mut net = Net::new();
    let a = net.join_node();
    net.run(20_000);
    let short = net.nodes[a].short();
    let before = diag1(&mut net, short, 0x010F);
    let me = net.nodes[a].short();
    let mut z = Zed::router(&net.air, 0x3C01, me);
    net.link(0, z.id, 0);
    data_through(&mut z, 0x0000, 0);
    net.run(70_000);
    assert_eq!(diag1(&mut net, short, 0x010F), before, "nothing went stale");
    assert!(!stale_events(&mut net, short).contains(&0x3C01));
    let _y = peer(&mut net, a, 0x3C02);
    net.run(70_000);
    assert_eq!(diag1(&mut net, short, 0x010F), before + 1, "the confirmed one went stale");
    let ev = stale_events(&mut net, short);
    assert!(ev.contains(&0x3C02) && !ev.contains(&0x3C01), "{ev:?}");
}

#[cfg(feature = "blackbox")]
fn black_box(net: &mut Net, short: u16) -> Vec<u8> {
    let mut blob = Vec::new();
    let mut page = 0u16;
    loop {
        let id = 0x6000 + page;
        let r = mfr(net, short, &[id]);
        let (ty, v) = &r[&id];
        assert_eq!(*ty, 0x41);
        if v[0] == 0 {
            break;
        }
        blob.extend_from_slice(&v[1..]);
        let total = u16::from_le_bytes([blob[20], blob[21]]) as usize;
        if blob.len() >= total {
            break;
        }
        page += 1;
    }
    blob
}

#[cfg(all(feature = "router", feature = "blackbox"))]
#[test]
fn the_black_box_keeps_the_unicasts_per_neighbor_the_frames_sent_and_rows() {
    let mut net = Net::new();
    let a = net.join_node();
    net.run(20_000);
    let short = net.nodes[a].short();
    let id = net.nodes[a].id;
    net.lossy(0, id, 33);
    for _ in 0..30 {
        net.coord.zcl(short, DIAG, 0x00, 0x00, &ids(&[RESETS]));
        net.run(500);
    }
    net.lossy(0, id, 0);
    net.run(10 * 60_000);
    let b = black_box(&mut net, short);
    if let Ok(path) = std::env::var("BLACK_BOX_OUT") {
        std::fs::write(path, &b).unwrap();
    }
    let total = u16::from_le_bytes([b[20], b[21]]) as usize;
    assert_eq!(b.len(), total, "the whole blob");
    assert_eq!(b[0], 2, "version");
    let (neighbors, link_entry, ring_cap, ring_len, ring_entry) = (b[1] as usize, b[2] as usize, b[3] as usize, b[4] as usize, b[5] as usize);
    let rows_cap = u16::from_le_bytes([b[6], b[7]]) as usize;
    let rows_len = u16::from_le_bytes([b[8], b[9]]) as usize;
    let row_entry = b[10] as usize;
    assert_eq!(b[11] as u32 * 10, 120, "a row every two minutes");
    let links = &b[24..24 + neighbors * link_entry];
    let coord = links.chunks(link_entry).find(|e| u16::from_le_bytes([e[0], e[1]]) == 0x0000).expect("the coordinator's slot");
    let len = coord[2] as usize;
    assert!(coord[3] <= 100, "the share of the coordinator's link status heard: {}", coord[3]);
    assert!(len >= 30, "unicasts kept: {len}");
    let frames: Vec<u8> = (0..len).map(|i| (coord[4 + i / 2] >> (4 * (i % 2))) & 0x0F).collect();
    assert!(frames.iter().all(|f| (1..=4).contains(&(f & 7))), "attempts 1..4: {frames:?}");
    assert!(frames.iter().any(|f| f & 7 > 1), "retries among them: {frames:?}");
    assert!(frames.iter().filter(|f| *f & 8 != 0).count() * 10 > len * 8, "mostly delivered: {frames:?}");
    let ring_at = 24 + neighbors * link_entry;
    let ring: Vec<&[u8]> = b[ring_at..ring_at + ring_len * ring_entry].chunks(ring_entry).collect();
    assert!(ring_len > 0 && ring_len <= ring_cap);
    let times: Vec<u32> = ring.iter().map(|e| u32::from_le_bytes([e[0], e[1], e[2], e[3]])).collect();
    assert!(times.windows(2).all(|w| w[0] <= w[1]), "oldest first: {times:?}");
    assert!(ring.iter().any(|e| e[10] & 0x60 == 0x20 && u16::from_le_bytes([e[11], e[12]]) == 0x08 && e[10] & 0x08 != 0),
        "a Link Status (NWK command 0x08) to everyone in range");
    let rows_at = ring_at + ring_cap * ring_entry;
    assert!(rows_len >= 5 && rows_len <= rows_cap, "rows: {rows_len}");
    let rows: Vec<&[u8]> = b[rows_at..rows_at + rows_len * row_entry].chunks(row_entry).collect();
    let minutes: Vec<u16> = rows.iter().map(|r| u16::from_le_bytes([r[0], r[1]])).collect();
    assert!(minutes[0] >= 2, "no row at the start itself: {minutes:?}");
    assert!(minutes.windows(2).all(|w| w[1] == w[0] + 2), "two minutes apart: {minutes:?}");
    let sent: u32 = rows.iter().map(|r| u16::from_le_bytes([r[2], r[3]]) as u32).sum();
    assert!(sent >= 30, "unicasts sent in the rows: {sent}");
    let last = rows.last().unwrap();
    assert!(last[8] & 0x10 != 0 && last[8] & 7 >= 1, "straight to the coordinator, with a cost: {:#04x}", last[8]);
    assert_eq!(last[11] as i8, -97, "the noise floor");
    let past = 0x6000 + total.div_ceil(64) as u16;
    let seq = net.coord.zcl_mfr(short, DIAG, 0x00, MFR, 0x00, &ids(&[past]));
    net.run(60);
    let rsp = net.coord.last_zcl_mfr(short, DIAG, 0x01).unwrap();
    assert_eq!(rsp[3], seq);
    assert_eq!(&rsp[5..], &[past as u8, (past >> 8) as u8, 0x86]);
}

#[cfg(feature = "fragmentation")]
fn counters_snapshot(net: &mut Net, n: usize) -> Vec<(u16, u8, i64)> {
    let mut b = [0u8; zigbee::stack::DIAG_COUNTERS_MAX];
    let len = net.nodes[n].stack.diag_counters(&mut b);
    assert_eq!(len, b.len(), "every attribute written");
    assert_eq!(b[0], 1, "format 1");
    let mut out = Vec::new();
    let mut i = 1;
    while i < len {
        let (id, ty) = (u16::from_le_bytes([b[i], b[i + 1]]), b[i + 2]);
        let w = value_len(ty, &[]);
        let mut v = number(&b[i + 3..i + 3 + w]) as i64;
        if ty == 0x28 {
            v = v as u8 as i8 as i64;
        }
        out.push((id, ty, v));
        i += 3 + w;
    }
    out
}

#[cfg(feature = "fragmentation")]
fn read_all(net: &mut Net, short: u16, ids: &[u16]) -> HashMap<u16, (u8, Vec<u8>)> {
    let mut out = HashMap::new();
    for chunk in ids.chunks(8) {
        out.extend(if chunk[0] >= 0x5000 { mfr(net, short, chunk) } else { diag(net, short, chunk) });
    }
    out
}

#[cfg(feature = "fragmentation")]
#[test]
fn the_counters_snapshot_holds_what_the_cluster_answers() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    net.run(5_000);
    let first = counters_snapshot(&mut net, n);
    let ids: Vec<u16> = first.iter().map(|c| c.0).collect();
    let mut expected = vec![0x0000, 0x0001];
    expected.extend(0x0100..=0x011D);
    expected.extend(0x5000..=0x5014);
    assert_eq!(ids, expected);
    let before = read_all(&mut net, short, &ids);
    let snap = counters_snapshot(&mut net, n);
    let after = read_all(&mut net, short, &ids);
    for (id, ty, v) in snap {
        let (a, b) = (&before[&id], &after[&id]);
        assert_eq!((a.0, b.0), (ty, ty), "{id:#06x}: the cluster's type");
        let num = |x: &[u8]| if ty == 0x28 { x[0] as i8 as i64 } else { number(x) as i64 };
        let (lo, hi) = (num(&a.1).min(num(&b.1)), num(&a.1).max(num(&b.1)));
        assert!((lo..=hi).contains(&v), "{id:#06x}: {v} between the reads {lo}..={hi}");
    }
}

#[test]
fn the_light_settings_and_the_options_as_the_device_page_sets_them() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let s = net.nodes[n].stack.light_settings();
    assert_eq!((s.start_up_on_off, s.start_up_level, s.level_options), (0xFF, 0xFF, 0));
    assert_eq!((s.color_options, s.ct_min, s.ct_max, s.start_up_color_temperature), (None, 0, 0, 0xFFFF), "a dimmable bulb");
    assert_eq!((s.min_level, s.max_level, s.global_scene_control), (1, 254, true));
    assert!(!net.nodes[n].stack.set_level_options(0x02));
    assert!(!net.nodes[n].stack.set_color_options(0x01));
    assert!(net.nodes[n].stack.set_level_options(0x01));
    assert_eq!(net.nodes[n].stack.light_settings().level_options, 1);
    let seq = net.coord.zcl(short, 0x0008, 0x00, 0x00, &ids(&[0x000F]));
    net.run(60);
    let rsp = net.coord.last_zcl(short, 0x0008, 0x01).unwrap();
    assert_eq!(rsp, vec![0x18, seq, 0x01, 0x0F, 0x00, 0x00, 0x18, 0x01], "the same through Zigbee");
}

#[test]
fn identify_on_request_is_logged_and_frames_to_the_light_are_handed_out() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let seq = net.nodes[n].stack.event_seq();
    net.nodes[n].stack.log_identify();
    assert_eq!(net.nodes[n].stack.event_seq(), seq.wrapping_add(1));
    let e = net.nodes[n].stack.event(0).unwrap();
    assert_eq!((e.kind, e.seq, e.this_start), (zigbee::stack::ev::IDENTIFY, seq, true));
    let count = (0..30).take_while(|i| net.nodes[n].stack.event(*i).is_some()).count();
    assert!(count < 30 && net.nodes[n].stack.event(count).is_none());
    assert_eq!(net.nodes[n].stack.event(count - 1).unwrap().kind, zigbee::stack::ev::START, "the oldest");

    let id = net.nodes[n].id;
    net.air.borrow_mut().ports[id].zcl_received.clear();
    net.link(0, id, 180);
    net.coord.zcl(short, ON_OFF, 0x01, 0x01, &[]);
    net.run(60);
    let got = net.air.borrow().ports[id].zcl_received.clone();
    assert_eq!(got.len(), 1, "{got:?}");
    let (src, cluster, cmd, fc, lqi, rssi) = got[0];
    assert_eq!((src, cluster, cmd, fc & 0x07, lqi), (0x0000, ON_OFF, 0x01, 0x01, 180));
    assert!(rssi < 0);
    net.air.borrow_mut().ports[id].zcl_received.clear();
    diag(&mut net, short, &[RESETS]);
    assert_eq!(net.air.borrow().ports[id].zcl_received.iter().map(|f| (f.1, f.2)).collect::<Vec<_>>(), [(DIAG, 0x00)]);
}

#[cfg(feature = "fragmentation")]
#[test]
fn the_network_and_platform_attributes_have_the_values_they_stand_for() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let id = net.nodes[n].id;
    net.air.borrow_mut().ports[id].hal_counters = zigbee::hal::HalCounters {
        loop_max_us: 0x0102_0304,
        flash_busy_max_us: 0x090A_0B0C,
        stack_free: 0x0D0E_0F10,
        irq_stack_free: 0x1112,
        ..Default::default()
    };
    net.nodes[n].stack.set_ble_counters(zigbee::stack::BleCounters {
        lend_max_us: 0x0506_0708,
        connections: 21,
        disconnects: 22,
        links_lost: 23,
        events: 24,
        events_skipped: 25,
        ..Default::default()
    });
    let ids: Vec<u16> = [0x5023, 0x5031, 0x5033, 0x5034, 0x5035, 0x5036, 0x5037].into_iter().chain(0x5040..=0x5044).chain(0x5048..=0x504C).collect();
    let p = mfr(&mut net, short, &ids);
    let v = |id: u16| number(&p[&id].1);
    assert_eq!(v(0x5031), PAN as u32);
    assert_eq!(v(0x5033), 0, "the update identifier");
    assert_eq!(v(0x5034), 0, "the key sequence number");
    assert!(v(0x5035) > 0, "the NWK frame counter");
    assert_eq!(v(0x5036), 1, "one hop below the coordinator");
    assert_eq!(v(0x5037), 0x0000, "the coordinator is the parent");
    assert_eq!(v(0x5023) as usize, 0, "no routes in use");
    assert_eq!(
        [0x5040, 0x5041, 0x5042, 0x5043, 0x5044].map(v),
        [0x0102_0304, 0x0506_0708, 0x090A_0B0C, 0x0D0E_0F10, 0x1112]
    );
    assert_eq!([0x5048, 0x5049, 0x504A, 0x504B, 0x504C].map(v), [21, 22, 23, 24, 25]);
    let lent = |net: &mut Net| [0x5012, 0x5013].map(|id| mfr1(net, short, id));
    let before = lent(&mut net);
    let mut c = zigbee::stack::BleCounters { lends: 7, ms: 900, ..Default::default() };
    net.nodes[n].stack.set_ble_counters(c);
    (c.lends, c.ms) = (10, 1_000);
    net.nodes[n].stack.set_ble_counters(c);
    assert_eq!(lent(&mut net), [before[0] + 10, before[1] + 1_000], "the radio lent to BLE adds up in the application's counters");
    assert_eq!(net.nodes[n].stack.ble_counters(), c);
    let fc = v(0x5035);
    net.coord.zcl(short, ON_OFF, 0x01, 0x02, &[]);
    net.run(100);
    assert!(mfr1(&mut net, short, 0x5035) > fc, "every frame sent counts");
}

#[test]
fn the_platform_figures_for_the_firmware() {
    let mut net = Net::new();
    let n = net.join_node();
    let id = net.nodes[n].id;
    net.run(5_000);
    let s = &mut net.nodes[n].stack;
    let up = s.uptime_s();
    assert!((5..=30).contains(&up), "uptime {up}");
    assert_eq!(s.reset_cause(), ResetCause::PowerOn);
    assert_eq!(s.resets(), (1, 0));
    let counts = s.neighbor_counts();
    assert_eq!((counts.routers, counts.end_devices), (1, 0));
    let mac = s.mac_counters();
    assert!(mac.rx_ucast > 0 && mac.tx_ucast > 0);
    assert_eq!(mac.tx_ucast_failures, 0);
    let short = s.short_address();
    let signal = diag(&mut net, short, &[0x011C, 0x011D]);
    let heard = (signal[&0x011C].1[0], signal[&0x011D].1[0] as i8);
    assert_eq!(net.nodes[n].stack.last_signal(), heard);
    let s = &mut net.nodes[n].stack;
    let seq = s.event_seq();
    s.set_ble_counters(zigbee::stack::BleCounters { connections: 1, ..Default::default() });
    assert_eq!(s.event_seq(), seq.wrapping_add(1), "a BLE connection is logged when the lamp is given the counters");
    assert_eq!(s.event(0).unwrap().kind, zigbee::stack::ble_ev::CONNECT);
    assert_eq!(s.event(0).unwrap().a, 1);
    net.air.borrow_mut().ports[id].retained = None;
    net.nodes[n].stack.keep_for_restart();
    assert!(net.air.borrow().ports[id].retained.is_some(), "the counters are handed to the HAL to keep over a restart");
}

#[cfg(feature = "blackbox")]
#[test]
fn a_black_box_read_only_in_part_records_again_once_the_hold_is_over() {
    let mut net = Net::new();
    let a = net.join_node();
    net.run(5_000);
    let short = net.nodes[a].short();
    mfr(&mut net, short, &[0x6000]);
    let held_from = net.now();
    for _ in 0..14 {
        net.coord.zcl(short, DIAG, 0x00, 0x00, &ids(&[RESETS]));
        net.run(5_000);
    }
    let b = black_box(&mut net, short);
    let (neighbors, link_entry, ring_cap, ring_len, ring_entry) = (b[1] as usize, b[2] as usize, b[3] as usize, b[4] as usize, b[5] as usize);
    assert!(ring_len < ring_cap, "not full yet: {ring_len}");
    let ring_at = 24 + neighbors * link_entry;
    let times: Vec<u32> = b[ring_at..ring_at + ring_len * ring_entry].chunks(ring_entry).map(|e| u32::from_le_bytes([e[0], e[1], e[2], e[3]])).collect();
    assert!(times.iter().any(|t| *t > held_from + 60_000), "recorded after the hold: {times:?}");
    assert!(!times.iter().any(|t| (held_from..held_from + 60_000).contains(t)), "nothing during it: {times:?}");
    assert!(b[ring_at + ring_len * ring_entry..ring_at + ring_cap * ring_entry].iter().all(|x| *x == 0), "the rest of the ring is empty");
    let rows_len = u16::from_le_bytes([b[8], b[9]]) as usize;
    let rows_at = ring_at + ring_cap * ring_entry;
    assert!(b[rows_at + rows_len * b[10] as usize..].iter().all(|x| *x == 0), "and so are the rows not written yet");
}

fn crash_with(net: &mut Net, n: usize, damage: impl Fn(&mut Vec<u8>)) {
    let id = net.nodes[n].id;
    net.nodes[n].stack.keep_for_restart();
    let mut kept = net.air.borrow().ports[id].retained.clone().unwrap();
    damage(&mut kept);
    let mut air = net.air.borrow_mut();
    air.ports[id].retained = Some(kept);
    air.ports[id].reset_cause = ResetCause::Watchdog;
    drop(air);
    net.power_cycle(n);
    net.run(3_000);
}

#[test]
fn counters_kept_over_a_restart_of_another_version_or_cut_short_are_not_taken() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    net.run(130_000);
    for damage in [0usize, 1] {
        for _ in 0..20 {
            net.coord.zcl(short, ON_OFF, 0x00, 0x00, &[0x00, 0x00]);
            net.run(50);
        }
        let rx = diag1(&mut net, short, MAC_RX_UCAST);
        crash_with(&mut net, n, |k| if damage == 0 { k[0] ^= 0x55 } else { k.truncate(10) });
        assert!(diag1(&mut net, short, MAC_RX_UCAST) < rx, "damage {damage}: the stored counters, not the kept ones");
        assert!((0..8).filter_map(|i| net.nodes[n].stack.event(i)).all(|e| e.this_start), "damage {damage}: nor the kept events");
    }
}

#[test]
fn a_kept_event_log_that_does_not_add_up_is_dropped_but_the_counters_are_taken() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    for _ in 0..20 {
        net.coord.zcl(short, ON_OFF, 0x00, 0x00, &[0x00, 0x00]);
        net.run(50);
    }
    let rx = diag1(&mut net, short, MAC_RX_UCAST);
    let events = net.nodes[n].stack.event_seq();
    assert!(events > 0);
    let snapshot = zigbee::stack::RETAIN_MAX - zigbee::stack::DIAG_EVENTS_LEN;
    crash_with(&mut net, n, |k| k[snapshot] = 0xFF);
    assert!(diag1(&mut net, short, MAC_RX_UCAST) > rx);
    assert!((0..4).filter_map(|i| net.nodes[n].stack.event(i)).all(|e| e.this_start), "only this start's events");
}

#[test]
fn counters_kept_over_a_restart_without_the_event_log_are_taken_and_the_log_starts_anew() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    for _ in 0..20 {
        net.coord.zcl(short, ON_OFF, 0x00, 0x00, &[0x00, 0x00]);
        net.run(50);
    }
    let rx = diag1(&mut net, short, MAC_RX_UCAST);
    let snapshot = zigbee::stack::RETAIN_MAX - zigbee::stack::DIAG_EVENTS_LEN;
    crash_with(&mut net, n, |k| k.truncate(snapshot));
    assert!(diag1(&mut net, short, MAC_RX_UCAST) > rx);
    assert!((0..4).filter_map(|i| net.nodes[n].stack.event(i)).all(|e| e.this_start), "only this start's events");
}

#[test]
fn a_restart_by_the_watchdog_with_nothing_kept_starts_from_the_stored_counters() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let id = net.nodes[n].id;
    let resets = diag1(&mut net, short, 0x0000);
    let mut air = net.air.borrow_mut();
    air.ports[id].retained = None;
    air.ports[id].reset_cause = ResetCause::Watchdog;
    drop(air);
    net.power_cycle(n);
    net.run(3_000);
    assert_eq!(diag1(&mut net, short, 0x0000), resets + 1);
}

#[test]
fn the_event_log_kept_over_a_restart_comes_back_with_the_counters() {
    let mut net = Net::new();
    let n = net.join_node();
    net.run(1_000);
    assert!(net.nodes[n].stack.event_seq() > 0);
    crash_with(&mut net, n, |_| {});
    assert!((0..8).filter_map(|i| net.nodes[n].stack.event(i)).any(|e| !e.this_start), "events of the start before");
}

#[test]
fn a_boot_record_of_another_version_restarts_the_reset_count() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let id = net.nodes[n].id;
    net.power_cycle(n);
    net.run(1_000);
    let resets = diag1(&mut net, short, 0x0000);
    assert!(resets >= 2);
    let item = zigbee::hal::NvItem::Boot as u8;
    let mut boot = net.air.borrow().ports[id].nv[&item].clone();
    boot[0] ^= 0xFF;
    net.air.borrow_mut().ports[id].nv.insert(item, boot);
    net.power_cycle(n);
    net.run(1_000);
    assert_eq!(diag1(&mut net, short, 0x0000), 1);
}

#[test]
fn without_a_noise_measurement_the_noise_stays_unknown() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let id = net.nodes[n].id;
    net.air.borrow_mut().ports[id].noise = None;
    net.power_cycle(n);
    net.run(70_000);
    assert_eq!(mfr1(&mut net, short, 0x501A), 0x80, "i8::MIN: not measured");
    net.air.borrow_mut().ports[id].noise = Some(-97);
    net.run(2_000);
    assert_eq!(mfr1(&mut net, short, 0x501A), -97i8 as u8 as u32, "measured a second after the last try");
}

#[test]
fn the_noise_peak_is_the_loudest_measured() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let id = net.nodes[n].id;
    for dbm in [-80i8, -90] {
        net.air.borrow_mut().ports[id].noise = Some(dbm);
        net.run(61_000);
    }
    let noise = mfr(&mut net, short, &[0x501A, 0x501B]);
    assert_eq!((noise[&0x501A].1[0] as i8, noise[&0x501B].1[0] as i8), (-90, -80));
}

#[cfg(feature = "parent")]
#[test]
fn a_bulb_behind_another_names_it_as_its_way_to_the_coordinator_and_counts_its_children_and_restarts() {
    let mut net = Net::new();
    let a = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let b = net.add_node();
    let (ida, idb) = (net.nodes[a].id, net.nodes[b].id);
    net.link(0, idb, 0);
    net.run_until(30_000, "b joined through a", |net| net.nodes[b].stack.state() == zigbee::stack::State::Up);
    net.run(20_000);
    net.coord.many_to_one_route_request(false);
    net.run(2_000);
    let (sa, sb) = (net.nodes[a].short(), net.nodes[b].short());
    let r = mfr(&mut net, sb, &[0x5020, 0x5021, 0x5022]);
    assert_eq!((number(&r[&0x5020].1), number(&r[&0x5022].1)), (sa as u32, 1), "through a, many-to-one");
    assert!((1..=7).contains(&number(&r[&0x5021].1)));
    let mut zed = Zed::new(&net.air, true);
    net.link(0, zed.id, 0);
    net.link(idb, zed.id, 0);
    assert!(zed.join(&mut net, sa));
    net.run(200);
    let counts = net.nodes[a].stack.neighbor_counts();
    assert_eq!(counts.end_devices, 1);
    let _ = ida;
    net.nodes[a].stack.keep_for_restart();
    net.air.borrow_mut().ports[ida].reset_cause = ResetCause::Watchdog;
    net.power_cycle(a);
    net.run(1_000);
    assert_eq!(net.nodes[a].stack.resets(), (2, 1));
}

#[test]
fn every_write_to_persistent_memory_is_counted() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let before = diag1(&mut net, short, 0x0001);
    net.coord.zcl(short, 0x0004, 0x01, 0x00, &[0x34, 0x12, 0]);
    net.run(11_000);
    assert!(diag1(&mut net, short, 0x0001) > before);
}

#[test]
fn leaving_the_network_keeps_the_count_of_restarts() {
    let mut net = Net::new();
    let n = net.join_node();
    net.power_cycle(n);
    net.run(1_000);
    assert_eq!(net.nodes[n].stack.resets(), (2, 0));
    net.coord.permit_join = false;
    net.nodes[n].stack.leave();
    net.run(200);
    net.power_cycle(n);
    net.run(500);
    assert_eq!(net.nodes[n].stack.resets(), (3, 0));
}

#[test]
fn ble_disconnects_are_logged_as_such_unless_the_link_was_lost() {
    let mut net = Net::new();
    let n = net.join_node();
    let seq = net.nodes[n].stack.event_seq();
    let mut c = zigbee::stack::BleCounters { disconnects: 1, ..Default::default() };
    net.nodes[n].stack.set_ble_counters(c);
    assert_eq!(net.nodes[n].stack.event_seq(), seq.wrapping_add(1));
    let e = net.nodes[n].stack.event(0).unwrap();
    (c.disconnects, c.links_lost) = (2, 1);
    net.nodes[n].stack.set_ble_counters(c);
    net.nodes[n].stack.set_ble_counters(c);
    let lost = net.nodes[n].stack.event(0).unwrap();
    assert_eq!((e.kind, lost.kind), (zigbee::stack::ble_ev::DISCONNECT, zigbee::stack::ble_ev::LOST), "a lost link is its own event");
    assert_eq!((e.a, lost.a), (1, 1));
    assert_eq!(net.nodes[n].stack.event_seq(), seq.wrapping_add(2), "one event for the lost link, not two");
}

#[test]
fn without_aps_messages_sent_the_average_of_retries_is_zero() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let seq = net.coord.zcl_mfr(short, DIAG, 0x01, MFR, 0x00, &[]);
    net.run(100);
    assert_eq!(net.coord.last_zcl_mfr(short, DIAG, 0x0B).unwrap()[3], seq);
    assert_eq!(diag1(&mut net, short, AVERAGE_RETRIES), 0);
    let ai = read_ep(&mut net, short, 3, ANALOG_INPUT, &[0x0055]);
    assert_eq!(single(&ai[&0x0055].1), 0.0);
}

#[test]
fn the_counters_need_room_for_all_of_them() {
    let mut net = Net::new();
    let n = net.join_node();
    let mut small = [0u8; 16];
    assert_eq!(net.nodes[n].stack.diag_counters(&mut small), 0);
    assert_eq!(small, [0; 16]);
}

#[test]
fn the_network_status_figures_follow_the_statuses_heard() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let before = mfr(&mut net, short, &[0x5024, 0x5025, 0x5026]);
    assert_eq!([0x5024, 0x5025, 0x5026].map(|a| number(&before[&a].1)), [0, 0, 0]);
    net.coord.nwk_command(short, 1, &[nwk::CMD_NETWORK_STATUS, 0x09, 0x34, 0x12]);
    net.run(100);
    let after = mfr(&mut net, short, &[0x5024, 0x5025]);
    assert_eq!([0x5024, 0x5025].map(|a| number(&after[&a].1)), [1, 0x09]);
}

#[cfg(feature = "router")]
#[test]
fn a_busy_channel_is_a_channel_access_failure() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let id = net.nodes[n].id;
    let before = mfr1(&mut net, short, 0x500D);
    net.air.borrow_mut().ports[id].busy = 2;
    let seq = net.coord.zcl(short, ON_OFF, 0x00, 0x00, &[0x00, 0x00]);
    net.run(200);
    assert_eq!(net.coord.last_zcl(short, ON_OFF, 0x01).unwrap()[1], seq, "answered once the channel is free");
    assert_eq!(mfr1(&mut net, short, 0x500D), before + 2);
}

#[cfg(feature = "blackbox")]
#[test]
fn without_a_black_box_its_pages_are_empty() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let id = net.nodes[n].id;
    net.air.borrow_mut().ports[id].no_black_box = true;
    let r = mfr(&mut net, short, &[0x6000]);
    assert_eq!(r[&0x6000], (0x41, vec![0]));
}

#[cfg(all(feature = "router", feature = "blackbox"))]
#[test]
fn the_black_box_lays_its_parts_out_one_after_the_other_and_says_what_each_frame_was() {
    let mut net = Net::new();
    let a = net.join_node();
    let short = net.nodes[a].short();
    net.run(16_000);
    net.coord.zcl(short, ON_OFF, 0x00, 0x00, &[0x00, 0x00]);
    net.run(200);
    let b = black_box(&mut net, short);
    let (neighbors, link_entry, ring_cap, ring_len, ring_entry) = (b[1] as usize, b[2] as usize, b[3] as usize, b[4] as usize, b[5] as usize);
    let rows_cap = u16::from_le_bytes([b[6], b[7]]) as usize;
    let total = u16::from_le_bytes([b[20], b[21]]) as usize;
    assert_eq!((neighbors, link_entry, ring_cap, ring_entry, rows_cap, b[10]), (16, 36, 64, 16, 360, 12));
    assert_eq!(total, 24 + neighbors * link_entry + ring_cap * ring_entry + rows_cap * b[10] as usize);
    let ring_at = 24 + neighbors * link_entry;
    let ring: Vec<&[u8]> = b[ring_at..ring_at + ring_len * ring_entry].chunks(ring_entry).collect();
    let kind_of = |e: &[u8]| (e[10], u16::from_le_bytes([e[11], e[12]]));
    assert!(ring.iter().any(|e| kind_of(e) == (0x04 | 0x40, ON_OFF)), "a secured unicast of On/Off: {:02x?}", ring.iter().map(|e| kind_of(e)).collect::<Vec<_>>());
    assert!(ring.iter().any(|e| kind_of(e) == (0x01 | 0x04 | 0x08 | 0x20, 0x08)), "a secured broadcast Link Status");
    assert!(ring.iter().all(|e| e[10] & 0x10 == 0), "nothing relayed");
    assert!(ring.iter().any(|e| kind_of(e) == (0x04 | 0x60, ON_OFF)), "the APS acknowledgement of the read");
}

#[cfg(all(feature = "parent", feature = "blackbox"))]
#[test]
fn a_frame_passed_on_for_another_device_is_marked_relayed_in_the_black_box() {
    let mut net = Net::new();
    let a = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let b = net.add_node();
    let pb = net.nodes[b].id;
    net.link(0, pb, 0);
    net.run_until(30_000, "b joined through a", |net| net.nodes[b].stack.state() == zigbee::stack::State::Up);
    net.run(20_000);
    let (sa, sb) = (net.nodes[a].short(), net.nodes[b].short());
    net.coord.zcl(sb, ON_OFF, 0x00, 0x00, &[0x00, 0x00]);
    net.run(500);
    let bx = black_box(&mut net, sa);
    let (neighbors, link_entry, ring_len, ring_entry) = (bx[1] as usize, bx[2] as usize, bx[4] as usize, bx[5] as usize);
    let ring_at = 24 + neighbors * link_entry;
    let relayed: Vec<&[u8]> = bx[ring_at..ring_at + ring_len * ring_entry].chunks(ring_entry).filter(|e| e[10] & 0x10 != 0).collect();
    assert!(relayed.iter().any(|e| u16::from_le_bytes([e[6], e[7]]) == sb), "the read passed on to the second bulb");
    assert!(relayed.iter().all(|e| u16::from_le_bytes([e[8], e[9]]) != sa));
}

#[cfg(all(feature = "router", feature = "blackbox"))]
#[test]
fn the_black_box_keeps_each_unicasts_attempts_and_outcome_oldest_first() {
    let mut net = Net::new();
    let a = net.join_node();
    let short = net.nodes[a].short();
    let id = net.nodes[a].id;
    net.run(16_000);
    net.coord.zcl(short, ON_OFF, 0x00, 0x00, &[0x00, 0x00]);
    net.run(200);
    net.air.borrow_mut().loss[id][0] = 100;
    net.coord.zcl(short, ON_OFF, 0x00, 0x00, &[0x00, 0x00]);
    net.run(30);
    net.air.borrow_mut().loss[id][0] = 0;
    let b = black_box(&mut net, short);
    let (neighbors, link_entry, ring_len, ring_entry) = (b[1] as usize, b[2] as usize, b[4] as usize, b[5] as usize);
    let coord = b[24..24 + neighbors * link_entry].chunks(link_entry).find(|e| e[..2] == [0, 0]).unwrap();
    let len = coord[2] as usize;
    let frames: Vec<u8> = (0..len).map(|i| (coord[4 + i / 2] >> (4 * (i % 2))) & 0x0F).collect();
    assert!(frames.windows(5).any(|w| w == [9, 4, 4, 4, 4]), "delivered at once, then four tries of four attempts each lost, in that order: {frames:?}");
    let ring_at = 24 + neighbors * link_entry;
    let ring: Vec<&[u8]> = b[ring_at..ring_at + ring_len * ring_entry].chunks(ring_entry).filter(|e| e[4..6] == [0, 0] && e[10] & 0x60 == 0x40).collect();
    assert!(ring.iter().any(|e| e[14] == 4 | 1 << 4), "four attempts, no acknowledgement");
    assert!(ring.iter().any(|e| e[14] == 1), "one attempt, delivered");
}

#[cfg(all(feature = "parent", feature = "blackbox"))]
#[test]
fn the_black_box_tells_the_cluster_of_a_groupcast_and_of_an_ack_with_its_fields_only() {
    let mut net = Net::new();
    let a = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let b = net.add_node();
    let pb = net.nodes[b].id;
    net.link(0, pb, 0);
    net.run_until(30_000, "b joined through a", |net| net.nodes[b].stack.state() == zigbee::stack::State::Up);
    net.run(20_000);
    let (sa, sb) = (net.nodes[a].short(), net.nodes[b].short());
    let ext = net.air.borrow().ports[net.nodes[a].id].ext;
    let mut bind = ext.to_le_bytes().to_vec();
    bind.push(1);
    bind.extend_from_slice(&0x0008u16.to_le_bytes());
    bind.extend_from_slice(&[1, 0x34, 0x12]);
    net.coord.zdo(sa, 0x0021, &bind);
    net.run(200);
    net.coord.zcl(sa, 0x0008, 0x11, 0x00, &[50, 0, 0]);
    net.run(2_000);
    net.coord.nwk_data(sb, &[0x12, 0x44, 0x06, 0x00]);
    net.coord.nwk_data(sb, &[0x02, 0x01, 0x06, 0x00, 0x04, 0x01, 0x01, 0x45]);
    net.run(500);
    let bx = black_box(&mut net, sa);
    let (neighbors, link_entry, ring_len, ring_entry) = (bx[1] as usize, bx[2] as usize, bx[4] as usize, bx[5] as usize);
    let ring_at = 24 + neighbors * link_entry;
    let ring: Vec<&[u8]> = bx[ring_at..ring_at + ring_len * ring_entry].chunks(ring_entry).collect();
    let kind_id = |e: &[u8]| (e[10], u16::from_le_bytes([e[11], e[12]]));
    assert!(ring.iter().any(|e| kind_id(e) == (0x04 | 0x08 | 0x40, 0x0008)), "the level report to the group: {:02x?}", ring.iter().map(|e| kind_id(e)).collect::<Vec<_>>());
    let relayed: Vec<(u8, u16)> = ring.iter().filter(|e| e[10] & 0x10 != 0 && u16::from_le_bytes([e[6], e[7]]) == sb).map(|e| kind_id(e)).collect();
    assert_eq!(relayed.iter().filter(|r| **r == (0x04 | 0x10 | 0x60, 0x0006)).count(), 1, "one acknowledgement with its cluster: {relayed:02x?}");
    assert!(relayed.contains(&(0x04 | 0x10, 0)), "and one without fields: {relayed:02x?}");
}

#[cfg(feature = "fragmentation")]
#[test]
fn a_read_of_every_standard_counter_is_answered_in_one_frame_as_far_as_numbers_fit() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let all: Vec<u16> = [0x0000u16, 0x0001].into_iter().chain(0x0100..=0x011D).collect();
    let seq = net.coord.zcl(short, DIAG, 0x00, 0x00, &ids(&all));
    net.run(200);
    let rsp = net.coord.last_zcl(short, DIAG, 0x01).unwrap();
    assert_eq!(rsp[1], seq);
    assert_eq!(records(&rsp[3..]).len(), all.len(), "{} bytes", rsp.len());
}

#[test]
fn a_snapshot_the_nv_refuses_is_stored_once_it_takes_writes_again() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let id = net.nodes[n].id;
    net.run(3_000);
    let snapshot = zigbee::hal::NvItem::Diagnostics as u8;
    let written = |net: &Net| net.air.borrow().ports[id].nv_written.iter().filter(|&&i| i == snapshot).count();
    {
        let mut air = net.air.borrow_mut();
        air.ports[id].nv_log = NvCounters::battery(4096);
        air.ports[id].nv_log.ready = false;
    }
    let before = written(&net);
    net.coord.zcl_mfr(short, DIAG, 0x01, MFR, 0x00, &[]);
    net.run(100);
    assert_eq!(written(&net), before, "the snapshot of the cleared counters refused while the supply is too low");
    net.air.borrow_mut().ports[id].nv_log.supply_back();
    net.run(10);
    assert_eq!(written(&net), before + 1, "owed, and stored once the NV takes writes");
}
