use crate::sim::*;
use crate::Net;
use zigbee_bulb::{endpoint_clusters, endpoint_clusters_len};
use zigbee_light::{Identity, LightApp};

const DIAG: u16 = 0x0B05;
const SETTINGS: u16 = 0xFC5F;
const MFR: u16 = 0x1141;

fn bulb_with(identity: Identity) -> (Net, usize, u16) {
    let mut net = Net::new();
    net.identity = identity;
    let n = net.join_node();
    let short = net.nodes[n].short();
    (net, n, short)
}

fn value_len(ty: u8, rest: &[u8]) -> usize {
    match ty {
        0x08 | 0x10 | 0x18 | 0x20 | 0x28 | 0x30 => 1,
        0x09 | 0x19 | 0x21 | 0x29 | 0x31 => 2,
        0x0A | 0x1A | 0x22 | 0x2A => 3,
        0x0B | 0x1B | 0x23 | 0x2B | 0x39 => 4,
        0x41 | 0x42 => 1 + rest[0] as usize,
        _ => panic!("type {ty:#04x}"),
    }
}

fn read_records(rsp: &[u8]) -> Vec<(u16, u8, Vec<u8>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < rsp.len() {
        let id = u16::from_le_bytes([rsp[i], rsp[i + 1]]);
        let status = rsp[i + 2];
        if status != 0 {
            out.push((id, status, vec![]));
            i += 3;
            continue;
        }
        let ty = rsp[i + 3];
        let n = value_len(ty, &rsp[i + 4..]);
        let mut v = vec![ty];
        v.extend_from_slice(&rsp[i + 4..i + 4 + n]);
        out.push((id, 0, v));
        i += 4 + n;
    }
    out
}

fn read(net: &mut Net, short: u16, cluster: u16, ids: &[u16]) -> Vec<(u16, u8, Vec<u8>)> {
    let mut p = Vec::new();
    for id in ids {
        p.extend_from_slice(&id.to_le_bytes());
    }
    let seq = net.coord.zcl(short, cluster, 0x00, 0x00, &p);
    net.run(100);
    let rsp = net.coord.last_zcl(short, cluster, 0x01).unwrap();
    assert_eq!(rsp[..3], [0x18, seq, 0x01]);
    read_records(&rsp[3..])
}

fn ok(id: u16, v: &[u8]) -> (u16, u8, Vec<u8>) {
    (id, 0, v.to_vec())
}

fn missing(id: u16) -> (u16, u8, Vec<u8>) {
    (id, 0x86, vec![])
}

fn global(net: &mut Net, short: u16, cluster: u16, cmd: u8, payload: &[u8]) -> Option<Vec<u8>> {
    net.coord.zcl_rx.clear();
    net.coord.zcl_rx_ep.clear();
    let seq = net.coord.zcl(short, cluster, 0x00, cmd, payload);
    net.run(100);
    let rsp = net.coord.zcl_rx.iter().rev().find(|(s, c, f)| *s == short && *c == cluster && f[1] == seq)?.2.clone();
    assert_eq!(rsp[0], 0x18);
    Some(rsp[2..].to_vec())
}

#[test]
fn the_manufacturer_commands_are_the_diagnostics_clear_and_no_others() {
    let (mut net, _, short) = bulb_with(IDENTITY);
    for (cluster, received) in [(DIAG, vec![1, 0x00]), (SETTINGS, vec![1])] {
        let seq = net.coord.zcl_mfr(short, cluster, 0x00, MFR, 0x11, &[0, 0xFF]);
        net.run(100);
        let rsp = net.coord.last_zcl_mfr(short, cluster, 0x12).unwrap();
        assert_eq!(rsp[..5], [0x1C, 0x41, 0x11, seq, 0x12]);
        assert_eq!(rsp[5..], received[..], "{cluster:#06x}");
        let seq = net.coord.zcl_mfr(short, cluster, 0x00, MFR, 0x13, &[0, 0xFF]);
        net.run(100);
        assert_eq!(net.coord.last_zcl_mfr(short, cluster, 0x14).unwrap(), vec![0x1C, 0x41, 0x11, seq, 0x14, 1]);
    }
}

#[test]
fn a_cluster_command_for_the_diagnostics_other_than_clear_and_one_for_an_object_endpoint_are_unsupported() {
    let (mut net, _, short) = bulb_with(IDENTITY);
    let seq = net.coord.zcl_mfr(short, DIAG, 0x01, MFR, 0x01, &[]);
    net.run(100);
    assert_eq!(net.coord.last_zcl_mfr(short, DIAG, 0x0B).unwrap(), vec![0x1C, 0x41, 0x11, seq, 0x0B, 0x01, 0x81]);
    for ep in [2u8, 7, 8] {
        let cluster = match ep {
            7 => 0x0010,
            8 => 0x000D,
            _ => 0x000C,
        };
        let seq = net.coord.zcl_ep(short, ep, cluster, 0x01, 0x00, &[]);
        net.run(100);
        assert_eq!(net.coord.last_zcl_ep(short, ep, cluster, 0x0B).unwrap(), vec![0x18, seq, 0x0B, 0x00, 0x81], "endpoint {ep}");
    }
}

#[test]
fn writes_to_the_diagnostics_and_to_objects_answer_what_is_wrong() {
    let (mut net, _, short) = bulb_with(IDENTITY);
    assert_eq!(global(&mut net, short, DIAG, 0x02, &[0x00, 0x00, 0x21, 1, 0]), Some(vec![0x04, 0x88, 0x00, 0x00]));
    assert_eq!(global(&mut net, short, DIAG, 0x02, &[0x00, 0x00, 0x20, 1]), Some(vec![0x04, 0x8D, 0x00, 0x00]));
    assert_eq!(global(&mut net, short, DIAG, 0x02, &[0x99, 0x00, 0x20, 1]), Some(vec![0x04, 0x86, 0x99, 0x00]));
    let seq = net.coord.zcl_ep(short, 7, 0x0010, 0x00, 0x02, &[0x99, 0x00, 0x10, 1]);
    net.run(100);
    assert_eq!(net.coord.last_zcl_ep(short, 7, 0x0010, 0x04).unwrap(), vec![0x18, seq, 0x04, 0x86, 0x99, 0x00]);
}

fn light_clusters(net: &mut Net, short: u16) -> Vec<u16> {
    let s = short.to_le_bytes();
    net.coord.zdo(short, 0x0004, &[s[0], s[1], 1]);
    net.run(100);
    let d = net.coord.last_zdo(short, 0x8004).unwrap();
    let n = d[11] as usize;
    d[12..12 + 2 * n].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
}

#[test]
fn the_ble_settings_attributes_and_their_revision() {
    let (mut net, _, short) = bulb_with(IDENTITY);
    assert_eq!(read(&mut net, short, SETTINGS, &[0xFFFD, 0x0003])[..], [ok(0xFFFD, &[0x21, 1, 0]), missing(3)]);
}

#[test]
fn the_measured_objects_are_reportable_and_the_settings_are_not() {
    let (mut net, _, short) = bulb_with(IDENTITY);
    let mut statuses = vec![];
    for ep in 2..=6u8 {
        for attr in [0x0055u16, 0x006F] {
            let a = attr.to_le_bytes();
            let ty = if attr == 0x0055 { 0x39 } else { 0x18 };
            let mut p = vec![0x00, a[0], a[1], ty, 1, 0, 0x10, 0x0E];
            if ty == 0x39 {
                p.extend_from_slice(&1.0f32.to_le_bytes());
            }
            let seq = net.coord.zcl_ep(short, ep, 0x000C, 0x00, 0x06, &p);
            net.run(60);
            statuses.push(net.coord.last_zcl_ep(short, ep, 0x000C, 0x07).unwrap()[1..].to_vec() == vec![seq, 0x07, 0x00]);
        }
    }
    assert!(statuses.iter().all(|s| *s), "the ten of the five analog inputs");
    for (ep, cluster, attr, ty) in [(7u8, 0x0010u16, 0x0055u16, 0x10u8), (7, 0x0010, 0x006F, 0x18), (8, 0x000D, 0x0055, 0x39), (8, 0x000D, 0x006F, 0x18)] {
        let a = attr.to_le_bytes();
        let mut p = vec![0x00, a[0], a[1], ty, 1, 0, 0x10, 0x0E];
        if ty == 0x39 {
            p.extend_from_slice(&1.0f32.to_le_bytes());
        }
        let seq = net.coord.zcl_ep(short, ep, cluster, 0x00, 0x06, &p);
        net.run(60);
        assert_eq!(net.coord.last_zcl_ep(short, ep, cluster, 0x07).unwrap(), vec![0x18, seq, 0x07, 0x8C, 0x00, a[0], a[1]], "a setting, ep {ep} attribute {attr:#06x}: only the hub changes it");
    }
}

#[test]
fn the_light_endpoint_serves_the_lamp_s_clusters_then_the_ble_settings_then_those_of_the_sensing() {
    for tw in [false, true] {
        let identity = Identity { color_temperature: tw, ..IDENTITY };
        let (mut net, _, short) = bulb_with(identity);
        let want = [LightApp::clusters(&identity), &[SETTINGS], &zigbee_sense::CLUSTERS].concat();
        assert_eq!(light_clusters(&mut net, short), want, "tw {tw}");
    }
}

#[test]
fn the_list_for_the_firmware_is_made_at_compile_time() {
    const LAMP: &[u16] = LightApp::clusters(&IDENTITY_TW);
    const SENSE: &[u16] = &zigbee_sense::CLUSTERS;
    static WITH: [u16; endpoint_clusters_len(LAMP, true, SENSE)] = endpoint_clusters(LAMP, true, SENSE);
    static WITHOUT: [u16; endpoint_clusters_len(LAMP, false, &[])] = endpoint_clusters(LAMP, false, &[]);
    assert_eq!(WITH.to_vec(), [LAMP, &[SETTINGS], SENSE].concat());
    assert_eq!(WITHOUT.to_vec(), LAMP);
}

fn discover(net: &mut Net, short: u16, ep: u8, cluster: u16, mfr: bool, start: u16, max: u8) -> Vec<u8> {
    let p = [&start.to_le_bytes()[..], &[max]].concat();
    net.coord.zcl_rx.clear();
    net.coord.zcl_rx_ep.clear();
    let seq = if mfr { net.coord.zcl_mfr(short, cluster, 0x00, MFR, 0x15, &p) } else { net.coord.zcl_ep(short, ep, cluster, 0x00, 0x15, &p) };
    net.run(100);
    let rsp = net.coord.zcl_rx.iter().rev().find(|(s, c, f)| *s == short && *c == cluster && f.contains(&seq)).unwrap().2.clone();
    let at = if mfr { 5 } else { 3 };
    assert_eq!(rsp[at - 1], 0x16);
    rsp[at..].to_vec()
}

#[test]
fn the_attributes_of_an_object_can_be_discovered() {
    let (mut net, _, short) = bulb_with(IDENTITY);
    assert_eq!(
        discover(&mut net, short, 7, 0x0010, false, 0, 20),
        vec![1, 0x1C, 0x00, 0x42, 0x01, 0x51, 0x00, 0x10, 0x01, 0x55, 0x00, 0x10, 0x03, 0x6F, 0x00, 0x18, 0x01, 0xFD, 0xFF, 0x21, 0x01]
    );
    assert_eq!(discover(&mut net, short, 7, 0x0010, false, 0x52, 1), vec![0, 0x55, 0x00, 0x10, 0x03]);
}
