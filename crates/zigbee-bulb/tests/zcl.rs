use crate::sim::*;
use crate::Net;
use zigbee_light::{Identity, LightApp};

const DIAG: u16 = 0x0B05;
const MFR: u16 = 0x1141;

fn bulb_with(identity: Identity) -> (Net, usize, u16) {
    let mut net = Net::new();
    net.identity = identity;
    let n = net.join_node();
    let short = net.nodes[n].short();
    (net, n, short)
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
    for (cluster, received) in [(DIAG, vec![1, 0x00])] {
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
    for ep in [2u8, 7, 8, 9, 10] {
        let cluster = match ep {
            7 => 0x0011,
            8 => 0x000E,
            9 => 0x0014,
            10 => 0x000F,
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
    let seq = net.coord.zcl_ep(short, 7, 0x0011, 0x00, 0x02, &[0x99, 0x00, 0x10, 1]);
    net.run(100);
    assert_eq!(net.coord.last_zcl_ep(short, 7, 0x0011, 0x04).unwrap(), vec![0x18, seq, 0x04, 0x86, 0x99, 0x00]);
    let states = [&[0x0E, 0x00, 0x48, 0x42, 1, 0, 2][..], b"On"].concat();
    let seq = net.coord.zcl_ep(short, 9, 0x0014, 0x00, 0x02, &[&states[..], &[0x55, 0x00, 0x21, 2, 0]].concat());
    net.run(100);
    assert_eq!(net.coord.last_zcl_ep(short, 9, 0x0014, 0x04).unwrap(), vec![0x18, seq, 0x04, 0x88, 0x0E, 0x00], "StateText read-only, and the PresentValue after it written");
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
fn every_object_is_reportable() {
    let (mut net, _, short) = bulb_with(IDENTITY);
    let objects = [(2u8, 0x000Cu16, 0x39u8), (3, 0x000C, 0x39), (4, 0x000C, 0x39), (5, 0x000C, 0x39), (6, 0x000C, 0x39), (7, 0x0011, 0x10), (8, 0x000E, 0x39), (9, 0x0014, 0x21), (10, 0x000F, 0x10)];
    for (ep, cluster, ty) in objects {
        for (attr, ty) in [(0x0055u16, ty), (0x006F, 0x18)] {
            let a = attr.to_le_bytes();
            let mut p = vec![0x00, a[0], a[1], ty, 1, 0, 0x10, 0x0E];
            match ty {
                0x39 => p.extend_from_slice(&1.0f32.to_le_bytes()),
                0x21 => p.extend_from_slice(&[1, 0]),
                _ => {}
            }
            let seq = net.coord.zcl_ep(short, ep, cluster, 0x00, 0x06, &p);
            net.run(60);
            assert_eq!(net.coord.last_zcl_ep(short, ep, cluster, 0x07).unwrap(), vec![0x18, seq, 0x07, 0x00], "ep {ep} attribute {attr:#06x}: ZCL8 3.14 mandates reporting");
        }
    }
}

#[test]
fn the_light_endpoint_serves_the_lamp_s_clusters_then_those_of_the_sensing() {
    for tw in [false, true] {
        let identity = Identity { color_temperature: tw, ..IDENTITY };
        let (mut net, _, short) = bulb_with(identity);
        let want = [LightApp::clusters(&identity), &zigbee_sense::CLUSTERS].concat();
        assert_eq!(light_clusters(&mut net, short), want, "tw {tw}");
    }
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
        discover(&mut net, short, 7, 0x0011, false, 0, 20),
        vec![
            1, 0x04, 0x00, 0x42, 0x01, 0x1C, 0x00, 0x42, 0x01, 0x2E, 0x00, 0x42, 0x01, 0x51, 0x00, 0x10, 0x01, 0x55, 0x00, 0x10, 0x07, 0x6F, 0x00, 0x18, 0x05, 0x00,
            0x01, 0x23, 0x01, 0xFD, 0xFF, 0x21, 0x01
        ]
    );
    assert_eq!(discover(&mut net, short, 7, 0x0011, false, 0x52, 1), vec![0, 0x55, 0x00, 0x10, 0x07], "PresentValue: read, write, report");
    assert_eq!(
        discover(&mut net, short, 9, 0x0014, false, 0, 3),
        vec![0, 0x0E, 0x00, 0x48, 0x01, 0x1C, 0x00, 0x42, 0x01, 0x4A, 0x00, 0x21, 0x01],
        "StateText an array, NumberOfStates read-only (R*W)"
    );
}
