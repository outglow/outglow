use crate::sim::*;
use crate::Net;
use zigbee::stack::{Identity, LightApp};
use zigbee_sense::{with_sensing, CLUSTERS, OCCUPANCY, SENSE};

const MFR: u16 = 0x1141;

fn bulb_with(identity: Identity) -> (Net, u16) {
    let mut net = Net::empty();
    net.identity = identity;
    let n = net.join_node();
    let short = net.nodes[n].short();
    (net, short)
}

fn light_clusters(net: &mut Net, short: u16) -> Vec<u16> {
    let s = short.to_le_bytes();
    net.coord.zdo(short, 0x0004, &[s[0], s[1], 1]);
    net.run(100);
    let d = net.coord.last_zdo(short, 0x8004).unwrap();
    let n = d[11] as usize;
    d[12..12 + 2 * n].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
}

fn discover(net: &mut Net, short: u16, cluster: u16, start: u16, max: u8) -> Vec<u8> {
    let p = [&start.to_le_bytes()[..], &[max]].concat();
    net.coord.zcl_rx.clear();
    let seq = net.coord.zcl_ep(short, 1, cluster, 0x00, 0x15, &p);
    net.run(100);
    let rsp = net.coord.zcl_rx.iter().rev().find(|(s, c, f)| *s == short && *c == cluster && f.contains(&seq)).unwrap().2.clone();
    assert_eq!(rsp[2], 0x16);
    rsp[3..].to_vec()
}

#[test]
fn the_light_endpoint_serves_the_clusters_of_its_variant_and_those_of_the_sensing_last() {
    for (tw, ble) in [(false, false), (true, false), (false, true), (true, true)] {
        let identity = Identity { color_temperature: tw, ble, ..IDENTITY };
        let (mut net, short) = bulb_with(identity);
        let want = [LightApp::clusters(&identity), &CLUSTERS].concat();
        assert_eq!(light_clusters(&mut net, short), want, "tw {tw} ble {ble}");
        assert_eq!(want[want.len() - 2..], [OCCUPANCY, SENSE]);
    }
}

#[test]
fn the_list_for_the_firmware_is_made_at_compile_time() {
    const LAMP: &[u16] = LightApp::clusters(&IDENTITY_TW);
    static ALL: [u16; LAMP.len() + 2] = with_sensing(LAMP);
    assert_eq!(ALL.to_vec(), [LAMP, &CLUSTERS].concat());
}

#[test]
fn the_attributes_of_the_occupancy_cluster_can_be_discovered() {
    let (mut net, short) = bulb_with(IDENTITY);
    assert_eq!(discover(&mut net, short, OCCUPANCY, 0, 3), vec![0, 0x00, 0x00, 0x18, 0x05, 0x01, 0x00, 0x30, 0x01, 0x02, 0x00, 0x18, 0x01]);
    assert_eq!(discover(&mut net, short, OCCUPANCY, 0x0010, 9), vec![1, 0x10, 0x00, 0x21, 0x03, 0xFD, 0xFF, 0x21, 0x01]);
}

#[test]
fn the_sense_cluster_has_no_manufacturer_commands_to_discover() {
    let (mut net, short) = bulb_with(IDENTITY);
    let seq = net.coord.zcl_mfr(short, SENSE, 0x00, MFR, 0x11, &[0, 0xFF]);
    net.run(100);
    assert_eq!(net.coord.last_zcl_mfr(short, SENSE, 0x12).unwrap(), vec![0x1C, 0x41, 0x11, seq, 0x12, 1]);
}
