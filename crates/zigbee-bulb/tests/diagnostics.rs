use std::collections::HashMap;

use crate::sim::*;
use crate::Net;
use zigbee::hal::ResetCause;
use zigbee_bulb::{BleMode, ProductStackExt};

const ON_OFF: u16 = 0x0006;
const DIAG: u16 = 0x0B05;
const MFR: u16 = 0x1141;
const ANALOG_INPUT: u16 = 0x000C;
const ANALOG_OUTPUT: u16 = 0x000D;
const BINARY_OUTPUT: u16 = 0x0010;

const RESETS: u16 = 0x0000;
const MAC_TX_UCAST_RETRY: u16 = 0x0104;
const AVERAGE_RETRIES: u16 = 0x011B;
const UPTIME: u16 = 0x5000;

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

fn peer(net: &mut Net, n: usize, short: u16) -> Zed {
    let me = net.nodes[n].short();
    let mut z = Zed::router(&net.air, short, me);
    net.link(0, z.id, 0);
    z.link_status(&[(me, 1)]);
    net.run(50);
    z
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
    net.nodes[n].stack.set_ble_counters(zigbee_bulb::BleCounters {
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
    let mut c = zigbee_bulb::BleCounters { lends: 7, ms: 900, ..Default::default() };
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
    s.set_ble_counters(zigbee_bulb::BleCounters { connections: 1, ..Default::default() });
    assert_eq!(s.event_seq(), seq.wrapping_add(1), "a BLE connection is logged when the lamp is given the counters");
    assert_eq!(s.event(0).unwrap().kind, zigbee_bulb::ble_ev::CONNECT);
    assert_eq!(s.event(0).unwrap().a, 1);
    net.air.borrow_mut().ports[id].retained = None;
    net.nodes[n].stack.keep_for_restart();
    assert!(net.air.borrow().ports[id].retained.is_some(), "the counters are handed to the HAL to keep over a restart");
}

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

#[test]
fn ble_disconnects_are_logged_as_such_unless_the_link_was_lost() {
    let mut net = Net::new();
    let n = net.join_node();
    let seq = net.nodes[n].stack.event_seq();
    let mut c = zigbee_bulb::BleCounters { disconnects: 1, ..Default::default() };
    net.nodes[n].stack.set_ble_counters(c);
    assert_eq!(net.nodes[n].stack.event_seq(), seq.wrapping_add(1));
    let e = net.nodes[n].stack.event(0).unwrap();
    (c.disconnects, c.links_lost) = (2, 1);
    net.nodes[n].stack.set_ble_counters(c);
    net.nodes[n].stack.set_ble_counters(c);
    let lost = net.nodes[n].stack.event(0).unwrap();
    assert_eq!((e.kind, lost.kind), (zigbee_bulb::ble_ev::DISCONNECT, zigbee_bulb::ble_ev::LOST), "a lost link is its own event");
    assert_eq!((e.a, lost.a), (1, 1));
    assert_eq!(net.nodes[n].stack.event_seq(), seq.wrapping_add(2), "one event for the lost link, not two");
}
