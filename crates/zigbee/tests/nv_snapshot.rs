use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::sim::*;
use zigbee::hal::{NvId, NvItem, ResetCause};
use zigbee::mac::{self, Addr};
use zigbee::nwk;
use zigbee::stack::{BleMode, Identity, LightApp, OtaState, State};
#[cfg(feature = "sense")]
use zigbee::stack::{SENSE_ON_RATE, SENSE_RECORD};
use zigbee::util::Buf;

type Records = BTreeMap<u8, Vec<u8>>;

const ORIGIN: &str = "e807a0f";
const SCENES_RECORD: NvId = LightApp::SCENES.id();
const SETTINGS_RECORD: NvId = LightApp::SETTINGS.id();
#[cfg(feature = "sense")]
const SENSE_RECORD_ID: NvId = SENSE_RECORD.id();

const ITEMS: &[(NvId, &str)] = &[
    (NvItem::Network.id(), "Network"),
    (NvItem::Counters.id(), "Counters"),
    (NvItem::Tables.id(), "Tables"),
    (NvItem::Children.id(), "Children"),
    (SCENES_RECORD, "Scenes"),
    (NvItem::Proxy0.id(), "Proxy0"),
    (NvItem::OtaProgress.id(), "OtaProgress"),
    (NvItem::Proxy1.id(), "Proxy1"),
    (NvItem::Proxy2.id(), "Proxy2"),
    (NvItem::Proxy3.id(), "Proxy3"),
    (NvItem::Proxy4.id(), "Proxy4"),
    (NvItem::GpKeys.id(), "GpKeys"),
    (NvItem::Children1.id(), "Children1"),
    (NvItem::Children2.id(), "Children2"),
    (NvItem::Diagnostics.id(), "Diagnostics"),
    (NvItem::Boot.id(), "Boot"),
    (NvItem::Reports.id(), "Reports"),
    (SETTINGS_RECORD, "Settings"),
    #[cfg(feature = "sense")]
    (SENSE_RECORD_ID, "Sense"),
];

const BASIC: u16 = 0x0000;
const GROUPS: u16 = 0x0004;
const SCENES: u16 = 0x0005;
const ON_OFF: u16 = 0x0006;
const LEVEL: u16 = 0x0008;
const ANALOG_INPUT: u16 = 0x000C;
const OTA: u16 = 0x0019;
const GP: u16 = 0x0021;
const COLOR: u16 = 0x0300;
const OCCUPANCY: u16 = 0x0406;
const DIAGNOSTICS: u16 = 0x0B05;
#[cfg(feature = "sense")]
const SENSE: u16 = 0xFC5E;
const SETTINGS: u16 = 0xFC5F;
const CODE: u16 = 0x1141;

const BIND_REQ: u16 = 0x0021;

const T_BITMAP8: u8 = 0x18;
const T_U8: u8 = 0x20;
const T_U16: u8 = 0x21;
const T_ENUM8: u8 = 0x30;

const KEY_AFTER_ROTATION: [u8; 16] = [0x5A, 0x4B, 0x3C, 0x2D, 0x1E, 0x0F, 0xF0, 0xE1, 0xD2, 0xC3, 0xB4, 0xA5, 0x96, 0x87, 0x78, 0x69];
const KEY_SEQ_AFTER_ROTATION: u8 = 1;
const UPDATE_ID: u8 = 5;
const GROUP_A: u16 = 0x1234;
const GROUP_B: u16 = 0x0B0B;
const LEVEL_OPTIONS: u8 = 0x01;
const COLOR_OPTIONS: u8 = 0x00;
const ON_LEVEL: u8 = 128;
const BLE_WINDOW_MIN: u16 = 90;
#[cfg(feature = "sense")]
const OCCUPIED_TO_UNOCCUPIED_S: u16 = 7;
#[cfg(feature = "sense")]
const CALIBRATION_S: u8 = 30;
const CHILDREN_JOINED: usize = 27;
const GPD_KEY: [u8; 16] = [0xC0, 0xC1, 0xC2, 0xC3, 0xC4, 0xC5, 0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xCB, 0xCC, 0xCD, 0xCE, 0xCF];
const GP_SHARED_KEY: [u8; 16] = [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xA9, 0xAA, 0xAB, 0xAC, 0xAD, 0xAE, 0xAF];
const GP_LINK_KEY: [u8; 16] = [0x77; 16];
const GPD_SWITCH: u32 = 0x0171_2345;
const GPD_GROUPCAST: u32 = 0x0000_0042;
const GPD_SENSOR: u64 = 0x0011_2233_4455_FFFE;
const GPD_DERIVED: u32 = 0x0000_0099;
const GPD_SHARED: u32 = 0x0000_0777;
const OTA_VERSION: u32 = 0x0002_0000;
const OTA_IMAGE_LEN: usize = 9500;
const OTA_IMAGE_SEED: u8 = 11;
const OTA_BLOCK: usize = 48;
const OTA_BLOCKS_AT_THE_CUT: u32 = 125;
const OTA_FILE_HEADERS: usize = 62;
const OTA_STAGED_AT_THE_CUT: usize = OTA_BLOCKS_AT_THE_CUT as usize * OTA_BLOCK - OTA_FILE_HEADERS;

fn product(identity: Identity) -> Identity {
    Identity {
        ble: true,
        #[cfg(feature = "sense")]
        sense: true,
        ..identity
    }
}

fn bulbs() -> [(&'static str, Identity); 3] {
    [
        ("dimm", product(IDENTITY)),
        ("tw", product(IDENTITY_TW)),
        ("colour", product(IDENTITY_COLOR)),
    ]
}

fn name_of(id: u8) -> &'static str {
    ITEMS.iter().find(|(item, _)| item.get() == id).map_or("unknown", |(_, name)| name)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("two hex digits")).collect()
}

fn snapshot_path(bulb: &str) -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("nv_snapshot").join(format!("{bulb}.txt"))
}

fn render(bulb: &str, records: &Records) -> String {
    let mut text = format!("# NV items of the {bulb} bulb as commit {ORIGIN} stored them: item number, name, bytes.\n");
    text.push_str("# Written by the ignored test nv_snapshot::regenerate_the_snapshots run on that commit; never edit by hand.\n");
    for (id, bytes) in records {
        text.push_str(&format!("{id:02} {:<11} {}\n", name_of(*id), hex(bytes)));
    }
    text
}

fn parse(text: &str) -> Records {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let mut fields = line.split_whitespace();
            let id = fields.next().expect("an item number").parse().expect("a decimal item number");
            (id, unhex(fields.nth(1).expect("the bytes in hex")))
        })
        .collect()
}

fn snapshot(bulb: &str) -> Records {
    parse(&std::fs::read_to_string(snapshot_path(bulb)).expect("the committed snapshot"))
}

fn stored(net: &Net, n: usize) -> Records {
    net.air.borrow().ports[net.nodes[n].id].nv.iter().map(|(id, bytes)| (*id, bytes.clone())).collect()
}

fn ext_of(net: &Net, n: usize) -> u64 {
    net.air.borrow().ports[net.nodes[n].id].ext
}

fn restart(net: &mut Net, n: usize, cause: ResetCause) {
    let id = net.nodes[n].id;
    net.air.borrow_mut().ports[id].reset_cause = cause;
    net.power_cycle(n);
}

fn command(net: &mut Net, short: u16, cluster: u16, cmd: u8, payload: &[u8]) {
    let seq = net.coord.zcl(short, cluster, 0x01, cmd, payload);
    net.run(100);
    assert_eq!(net.coord.last_zcl(short, cluster, 0x0B), Some(vec![0x18, seq, 0x0B, cmd, 0x00]), "cluster {cluster:#06x} command {cmd:#04x}");
}

fn read(net: &mut Net, short: u16, ep: u8, cluster: u16, attr: u16) -> Vec<u8> {
    let a = attr.to_le_bytes();
    let seq = net.coord.zcl_ep(short, ep, cluster, 0x00, 0x00, &a);
    net.run(100);
    let rsp = net.coord.last_zcl_ep(short, ep, cluster, 0x01).expect("a read attributes response");
    assert_eq!(rsp[..6], [0x18, seq, 0x01, a[0], a[1], 0x00], "cluster {cluster:#06x} attribute {attr:#06x}");
    rsp[6..].to_vec()
}

fn write(net: &mut Net, short: u16, cluster: u16, attr: u16, ty: u8, value: &[u8]) {
    let mut p = attr.to_le_bytes().to_vec();
    p.push(ty);
    p.extend_from_slice(value);
    let seq = net.coord.zcl(short, cluster, 0x00, 0x02, &p);
    net.run(100);
    assert_eq!(net.coord.last_zcl(short, cluster, 0x04), Some(vec![0x18, seq, 0x04, 0x00]), "cluster {cluster:#06x} attribute {attr:#06x}");
}

fn read_mfr(net: &mut Net, short: u16, cluster: u16, attr: u16) -> Vec<u8> {
    let a = attr.to_le_bytes();
    let seq = net.coord.zcl_mfr(short, cluster, 0x00, CODE, 0x00, &a);
    net.run(100);
    let rsp = net.coord.last_zcl_mfr(short, cluster, 0x01).expect("a read attributes response");
    assert_eq!(rsp[..8], [0x1C, 0x41, 0x11, seq, 0x01, a[0], a[1], 0x00], "cluster {cluster:#06x} attribute {attr:#06x}");
    rsp[8..].to_vec()
}

fn write_mfr(net: &mut Net, short: u16, cluster: u16, attr: u16, ty: u8, value: &[u8]) {
    let mut p = attr.to_le_bytes().to_vec();
    p.push(ty);
    p.extend_from_slice(value);
    let seq = net.coord.zcl_mfr(short, cluster, 0x00, CODE, 0x02, &p);
    net.run(100);
    assert_eq!(net.coord.last_zcl_mfr(short, cluster, 0x04), Some(vec![0x1C, 0x41, 0x11, seq, 0x04, 0x00]), "cluster {cluster:#06x} attribute {attr:#06x}");
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scope {
    Standard,
    Manufacturer,
}

fn global(net: &mut Net, short: u16, ep: u8, cluster: u16, scope: Scope, (cmd, answer): (u8, u8), payload: &[u8]) -> Vec<u8> {
    match scope {
        Scope::Standard => {
            let seq = net.coord.zcl_ep(short, ep, cluster, 0x00, cmd, payload);
            net.run(100);
            let rsp = net.coord.last_zcl_ep(short, ep, cluster, answer).expect("an answer to a global command");
            assert_eq!(rsp[..3], [0x18, seq, answer], "endpoint {ep} cluster {cluster:#06x}");
            rsp[3..].to_vec()
        }
        Scope::Manufacturer => {
            let seq = net.coord.zcl_mfr(short, cluster, 0x00, CODE, cmd, payload);
            net.run(100);
            let rsp = net.coord.last_zcl_mfr(short, cluster, answer).expect("an answer to a manufacturer-specific global command");
            assert_eq!(rsp[..5], [0x1C, 0x41, 0x11, seq, answer], "cluster {cluster:#06x}");
            rsp[5..].to_vec()
        }
    }
}

fn configure_reporting(net: &mut Net, short: u16, ep: u8, cluster: u16, scope: Scope, records: &[u8]) {
    assert_eq!(global(net, short, ep, cluster, scope, (0x06, 0x07), records), vec![0x00], "endpoint {ep} cluster {cluster:#06x}");
}

fn reporting_configuration(net: &mut Net, short: u16, ep: u8, cluster: u16, scope: Scope, attr: u16) -> Vec<u8> {
    let a = attr.to_le_bytes();
    global(net, short, ep, cluster, scope, (0x08, 0x09), &[0x00, a[0], a[1]])
}

fn zdo(net: &mut Net, short: u16, cluster: u16, payload: &[u8]) -> Vec<u8> {
    let seq = net.coord.zdo(short, cluster, payload);
    net.run(300);
    let rsp = net.coord.last_zdo(short, cluster | 0x8000).expect("a ZDO response");
    assert_eq!(rsp[0], seq);
    rsp[1..].to_vec()
}

fn bind(net: &mut Net, n: usize, ep: u8, cluster: u16, dst: &[u8]) {
    let short = net.nodes[n].short();
    let mut p = ext_of(net, n).to_le_bytes().to_vec();
    p.push(ep);
    p.extend_from_slice(&cluster.to_le_bytes());
    p.extend_from_slice(dst);
    assert_eq!(zdo(net, short, BIND_REQ, &p), vec![0x00], "endpoint {ep} cluster {cluster:#06x}");
}

fn to_the_coordinator() -> Vec<u8> {
    let mut d = vec![3];
    d.extend_from_slice(&COORD_EXT.to_le_bytes());
    d.push(1);
    d
}

fn to_group(group: u16) -> Vec<u8> {
    let g = group.to_le_bytes();
    vec![1, g[0], g[1]]
}

fn bindings(identity: &Identity) -> Vec<(u8, u16, Vec<u8>)> {
    let mut all = vec![
        (1, ON_OFF, to_the_coordinator()),
        (1, LEVEL, to_group(GROUP_A)),
        (2, ANALOG_INPUT, to_the_coordinator()),
        (1, OCCUPANCY, to_the_coordinator()),
        (1, DIAGNOSTICS, to_the_coordinator()),
    ];
    if identity.color_temperature {
        all.push((1, COLOR, to_the_coordinator()));
    }
    all
}

fn standard_reports(identity: &Identity) -> Vec<(u16, u16, Vec<u8>)> {
    let mut all = vec![(ON_OFF, 0x0000, vec![0x10, 2, 0, 0x2C, 0x01]), (LEVEL, 0x0000, vec![T_U8, 5, 0, 120, 0, 3])];
    if identity.color_temperature {
        all.push((COLOR, 0x0007, vec![T_U16, 0, 0, 60, 0, 10, 0]));
    }
    all
}

fn object_reports(identity: &Identity) -> Vec<(u8, u16, Scope, u16, Vec<u8>)> {
    let mut all = vec![
        (2, ANALOG_INPUT, Scope::Standard, 0x0055, vec![0x39, 10, 0, 0x58, 0x02, 0x00, 0x00, 0x80, 0x3F]),
        (2, ANALOG_INPUT, Scope::Standard, 0x006F, vec![T_BITMAP8, 30, 0, 60, 0]),
        (1, DIAGNOSTICS, Scope::Standard, 0x0100, vec![0x23, 60, 0, 0x10, 0x0E, 100, 0, 0, 0]),
        (1, DIAGNOSTICS, Scope::Manufacturer, 0x500C, vec![0x23, 90, 0, 0x08, 0x07, 50, 0, 0, 0]),
    ];
    if identity.color {
        all.push((1, COLOR, Scope::Standard, 0x0001, vec![T_U8, 1, 0, 0x10, 0x0E, 1]));
        all.push((1, COLOR, Scope::Standard, 0x0004, vec![T_U16, 1, 0, 0x10, 0x0E, 0x10, 0x00]));
        all.push((1, COLOR, Scope::Standard, 0x0008, vec![T_ENUM8, 1, 0, 0x10, 0x0E]));
    }
    all
}

fn configured(attr: u16, config: &[u8]) -> Vec<u8> {
    let a = attr.to_le_bytes();
    let mut record = vec![0x00, a[0], a[1]];
    record.extend_from_slice(config);
    record
}

fn pairings() -> [Pairing; 5] {
    let mut groupcast = Pairing::new(GPD_GROUPCAST, 2);
    groupcast.group = 0x0B84;
    groupcast.seq_cap = true;
    let mut sensor = Pairing::new(0, 3).secured(4, Some(GPD_KEY), 300);
    sensor.ieee = Some((GPD_SENSOR, 5));
    let mut derived = Pairing::new(GPD_DERIVED, 1);
    derived.alias = Some(0x1234);
    derived.radius = Some(7);
    derived.fixed = true;
    [Pairing::new(GPD_SWITCH, 3).secured(4, Some(GPD_KEY), 100), groupcast, sensor, derived, Pairing::new(GPD_SHARED, 3).secured(2, None, 200)]
}

fn sensor_pairings() -> Vec<Pairing> {
    let base = || {
        let mut p = Pairing::new(0, 3).secured(4, Some(GPD_KEY), 300);
        p.ieee = Some((GPD_SENSOR, 5));
        p
    };
    let mut second_sink = base();
    second_sink.sink = (0x0011_2233_4455_6677, 0x4321);
    let mut all = vec![second_sink];
    for group in [0x0B85u16, 0x0B86] {
        let mut chosen = base();
        chosen.mode = 2;
        chosen.group = group;
        chosen.alias = Some(group + 0x1000);
        all.push(chosen);
    }
    all
}

fn gp_keys_written() -> Vec<u8> {
    let mut write = vec![0x20, 0x00, 0x18, 0x02, 0x21, 0x00, 0xF1];
    write.extend_from_slice(&GP_SHARED_KEY);
    write.extend_from_slice(&[0x22, 0x00, 0xF1]);
    write.extend_from_slice(&GP_LINK_KEY);
    write
}

fn write_gp_keys(net: &mut Net, short: u16) {
    let seq = net.coord.gp_unicast(short, 0x08, 0x02, &gp_keys_written());
    net.run(100);
    assert_eq!(net.coord.last_zcl(short, GP, 0x04), Some(vec![0x10, seq, 0x04, 0x00]));
}

fn network_update(net: &mut Net, short: u16, update_id: u8) {
    let mut p = vec![nwk::CMD_NETWORK_UPDATE, 0x01];
    p.extend_from_slice(&EXT_PAN.to_le_bytes());
    p.push(update_id);
    p.extend_from_slice(&PAN.to_le_bytes());
    net.coord.nwk_command(short, 1, &p);
    net.run(12_000);
}

fn store_scene(net: &mut Net, short: u16, id: u8) {
    let g = GROUP_A.to_le_bytes();
    let seq = net.coord.zcl(short, SCENES, 0x01, 0x04, &[g[0], g[1], id]);
    net.run(100);
    assert_eq!(net.coord.last_zcl(short, SCENES, 0x04), Some(vec![0x19, seq, 0x04, 0x00, g[0], g[1], id]));
}

fn added_scene() -> Vec<u8> {
    let g = GROUP_A.to_le_bytes();
    vec![g[0], g[1], 6, 2, 0, 0, 0x06, 0x00, 1, 0x00, 0x08, 0x00, 1, 55]
}

fn store_scenes(net: &mut Net, short: u16, identity: &Identity) {
    net.coord.zcl(short, LEVEL, 0x11, 0x04, &[100, 0, 0]);
    net.run(100);
    store_scene(net, short, 1);
    if identity.color {
        net.coord.zcl(short, COLOR, 0x11, 0x07, &[0xCD, 0x4C, 0x99, 0x99, 0, 0]);
        net.run(100);
        store_scene(net, short, 2);
        net.coord.zcl(short, COLOR, 0x11, 0x06, &[40, 200, 0, 0]);
        net.run(100);
        store_scene(net, short, 3);
    }
    if identity.color_temperature {
        net.coord.zcl(short, COLOR, 0x11, 0x0A, &[250, 0, 0, 0]);
        net.run(100);
        store_scene(net, short, 4);
    }
    net.coord.zcl(short, ON_OFF, 0x11, 0x00, &[]);
    net.run(100);
    store_scene(net, short, 5);
    let seq = net.coord.zcl(short, SCENES, 0x01, 0x00, &added_scene());
    net.run(100);
    let g = GROUP_A.to_le_bytes();
    assert_eq!(net.coord.last_zcl(short, SCENES, 0x00), Some(vec![0x19, seq, 0x00, 0x00, g[0], g[1], 6]));
    net.coord.zcl(short, ON_OFF, 0x11, 0x01, &[]);
    net.run(100);
}

fn scene_ids(identity: &Identity) -> Vec<u8> {
    [(1, true), (2, identity.color), (3, identity.color), (4, identity.color_temperature), (5, true), (6, true)].into_iter().filter(|(_, stored)| *stored).map(|(id, _)| id).collect()
}

#[cfg(feature = "sense")]
fn jitter(net: &mut Net) {
    let mut x = 0x2545_F491u32;
    net.air.borrow_mut().rssi_model = Some(Box::new(move |_, _, _| {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        Some(-52 + ((x >> 24) % 5) as i8)
    }));
}

#[cfg(feature = "sense")]
fn sense(net: &mut Net, short: u16, other: u16) {
    jitter(net);
    for bulb in [short, other] {
        write_mfr(net, bulb, SENSE, 0x0001, T_U8, &[SENSE_ON_RATE]);
    }
    write(net, short, OCCUPANCY, 0x0010, T_U16, &OCCUPIED_TO_UNOCCUPIED_S.to_le_bytes());
    write_mfr(net, short, SENSE, 0x0004, T_U8, &[1]);
    let t = net.now();
    net.run(70_000u32.saturating_sub(t));
    write_mfr(net, short, SENSE, 0x0003, T_U8, &[CALIBRATION_S]);
    net.run(CALIBRATION_S as u32 * 1000 + 5_000);
    assert_eq!(read_mfr(net, short, SENSE, 0x0003), vec![T_U8, 0], "the calibration over");
    net.air.borrow_mut().rssi_model = None;
}

fn child_is_sleepy(i: usize) -> bool {
    !i.is_multiple_of(3)
}

fn child_timeout(i: usize) -> Option<u8> {
    (i % 4 == 1).then_some(3 + (i % 5) as u8)
}

fn children(net: &mut Net, short: u16) -> Vec<Zed> {
    net.coord.permit(254);
    net.run(600);
    (0..CHILDREN_JOINED)
        .map(|i| {
            let mut zed = Zed::new(&net.air, child_is_sleepy(i));
            net.link(0, zed.id, 0);
            assert!(zed.join(net, short), "child {i} joined");
            net.run(20);
            if let Some(timeout) = child_timeout(i) {
                let mut h = zed.header(nwk::FRAME_CMD, short);
                h.radius = 1;
                zed.nwk_send(h, &[nwk::CMD_TIMEOUT_REQUEST, timeout, 0]);
                net.run(100);
                zed.poll(net, 20);
            }
            zed
        })
        .collect()
}

fn ota_image() -> Vec<u8> {
    make_image(OTA_IMAGE_LEN, OTA_IMAGE_SEED)
}

fn offer(net: &mut Net, identity: &Identity) {
    let data = make_ota_file(&ota_image(), CODE, identity.image_type, OTA_VERSION, 0, false);
    net.coord.ota_file = Some(OtaFile { manufacturer: CODE, image_type: identity.image_type, version: OTA_VERSION, data });
}

fn staged_at_the_cut() -> Vec<u8> {
    let mut staging = vec![0xFF; STAGING_MAX];
    staging[..OTA_STAGED_AT_THE_CUT].copy_from_slice(&ota_image()[..OTA_STAGED_AT_THE_CUT]);
    staging[8] = 0xFF;
    staging
}

fn download_until_the_cut(net: &mut Net, n: usize, identity: &Identity) {
    let short = net.nodes[n].short();
    offer(net, identity);
    net.coord.ota_notify(short);
    net.run_until(60_000, "the download at the cut", |net| net.coord.ota_blocks >= OTA_BLOCKS_AT_THE_CUT);
    assert_eq!(net.nodes[n].stack.ota_state(), OtaState::Downloading);
    assert_eq!(net.air.borrow().ports[net.nodes[n].id].staging, staged_at_the_cut(), "what the flash holds at the cut");
}

fn populate(identity: Identity) -> (Net, usize) {
    let mut net = Net::new();
    net.identity = identity;
    let n = net.join_node();
    let m = net.join_node();
    let short = net.nodes[n].short();
    #[cfg(feature = "sense")]
    let other = net.nodes[m].short();
    net.run(5_000);
    for node in [n, m] {
        let (s, ext) = (net.nodes[node].short(), ext_of(&net, node));
        net.coord.transport_network_key(s, ext, &KEY_AFTER_ROTATION, KEY_SEQ_AFTER_ROTATION, true);
    }
    net.run(100);
    net.coord.switch_key(KEY_SEQ_AFTER_ROTATION);
    net.coord.use_key(&KEY_AFTER_ROTATION, KEY_SEQ_AFTER_ROTATION, false);
    net.run(100);
    for _ in 0..1100 {
        net.coord.zcl_encrypted(short, BASIC, 0x00, 0x00, &[0x00, 0x00]);
        net.run(4);
    }
    for _ in 0..1100 {
        net.coord.zcl(short, BASIC, 0x00, 0x00, &[0x00, 0x00]);
        net.run(4);
    }
    net.run(500);
    network_update(&mut net, short, UPDATE_ID);
    for group in [GROUP_A, GROUP_B] {
        let g = group.to_le_bytes();
        net.coord.zcl(short, GROUPS, 0x01, 0x00, &[g[0], g[1], 0]);
        net.run(100);
    }
    for (ep, cluster, dst) in bindings(&identity) {
        bind(&mut net, n, ep, cluster, &dst);
    }
    for (cluster, attr, config) in standard_reports(&identity) {
        configure_reporting(&mut net, short, 1, cluster, Scope::Standard, &configured(attr, &config));
    }
    for (ep, cluster, scope, attr, config) in object_reports(&identity) {
        configure_reporting(&mut net, short, ep, cluster, scope, &configured(attr, &config));
    }
    write(&mut net, short, LEVEL, 0x000F, T_BITMAP8, &[LEVEL_OPTIONS]);
    write(&mut net, short, LEVEL, 0x0011, T_U8, &[ON_LEVEL]);
    if identity.color_temperature {
        write(&mut net, short, COLOR, 0x000F, T_BITMAP8, &[COLOR_OPTIONS]);
    }
    store_scenes(&mut net, short, &identity);
    write_mfr(&mut net, short, SETTINGS, 0x0001, T_U16, &BLE_WINDOW_MIN.to_le_bytes());
    write_mfr(&mut net, short, SETTINGS, 0x0000, T_ENUM8, &[1]);
    for pairing in pairings().iter().chain(sensor_pairings().iter()) {
        net.coord.gp_pair(pairing);
        net.run(200);
    }
    write_gp_keys(&mut net, short);
    let mut switch = Gpd::new(&net.air, GPD_SWITCH, Some(GPD_KEY));
    switch.counter = 150;
    switch.send(0x22, &[]);
    net.run(11_000);
    restart(&mut net, n, ResetCause::Watchdog);
    net.run(2_000);
    restart(&mut net, n, ResetCause::PowerOn);
    net.run(20_000);
    #[cfg(feature = "sense")]
    sense(&mut net, short, other);
    let zeds = children(&mut net, short);
    assert_eq!(net.nodes[n].stack.child_count(), zeds.len());
    download_until_the_cut(&mut net, n, &identity);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    (net, n)
}

fn populate_rekeying() -> (Net, usize) {
    let mut net = Net::new();
    net.identity = bulbs()[0].1;
    let n = net.add_node();
    let port = net.nodes[n].id;
    net.run_until(20_000, "the new link key waits for its confirmation", |net| {
        net.air.borrow().ports[port].nv.get(&(NvItem::Network as u8)).and_then(|network| network.last().copied()) == Some(LINK_KEY_UNVERIFIED)
    });
    net.coord.mute_key_exchange = true;
    let (short, ext) = (net.nodes[n].short(), ext_of(&net, n));
    net.coord.transport_network_key(short, ext, &KEY_AFTER_ROTATION, KEY_SEQ_AFTER_ROTATION, true);
    net.run(100);
    (net, n)
}

#[test]
#[ignore = "writes tests/nv_snapshot/*.txt and refuses to on any commit but e807a0f, the last before the stack was taken apart"]
fn regenerate_the_snapshots() {
    let head = std::process::Command::new("git").args(["rev-parse", "--short=7", "HEAD"]).current_dir(env!("CARGO_MANIFEST_DIR")).output().expect("git");
    assert_eq!(String::from_utf8_lossy(&head.stdout).trim(), ORIGIN, "the snapshots are what {ORIGIN} stored: check that commit out, copy this file and its line of tests/main.rs there, run it there");
    for (bulb, identity) in bulbs() {
        let (net, n) = populate(identity);
        let records = stored(&net, n);
        let (again, k) = populate(identity);
        assert_eq!(stored(&again, k), records, "{bulb}: the same records from a second run");
        let ids: Vec<u8> = records.keys().copied().collect();
        assert_eq!(ids, (1..=LightApp::NV_LAST).collect::<Vec<u8>>(), "{bulb}: every item is stored");
        std::fs::create_dir_all(snapshot_path(bulb).parent().unwrap()).unwrap();
        std::fs::write(snapshot_path(bulb), render(bulb, &records)).unwrap();
    }
    let (net, n) = populate_rekeying();
    let records = stored(&net, n);
    let (again, k) = populate_rekeying();
    assert_eq!(stored(&again, k), records, "{REKEYING}: the same records from a second run");
    let network = record(&records, NvItem::Network.id());
    assert_eq!((network[NETWORK_PREVIOUS_KEY_FLAGS], network[NETWORK_LINK_KEY_STATE]), (NEXT_KEY_HELD, LINK_KEY_UNVERIFIED), "{REKEYING}: both exchanges under way");
    std::fs::write(snapshot_path(REKEYING), render(REKEYING, &records)).unwrap();
}

const FIRST_SHORT: u16 = 0x7A21;
const CHANNEL: u8 = 11;
const COORD_COUNTERS: u32 = 0x0010_0000;
const SWITCH_COUNTER_STORED: u32 = 151;
const RESETS_STORED: u16 = 3;
const WATCHDOG_RESETS_STORED: u16 = 1;

const REKEYING: &str = "dimm-rekeying";
const NETWORK_UPDATE_ID: usize = 14;
const NETWORK_SHORT: usize = 4;
const NETWORK_KEY: usize = 18;
const NETWORK_PREVIOUS_KEY_FLAGS: usize = 35;
const NETWORK_PREVIOUS_KEY: usize = 37;
const NETWORK_TCLK: usize = 61;
const NETWORK_NEXT_TCLK: usize = 77;
const NETWORK_LINK_KEY_STATE: usize = 93;
const NEXT_KEY_HELD: u8 = 0x01;
const PREVIOUS_KEY_HELD: u8 = 0x03;
const LINK_KEY_UNVERIFIED: u8 = 1;
const LINK_KEY_VERIFIED: u8 = 2;
const DIAGNOSTICS_WRITES: usize = 1;
const DIAGNOSTICS_MAC_RX_UCAST: usize = 11;
const OTA_PROGRESS_OFFSET: usize = 9;
const CHILD_RECORD: usize = 12;
const CHILDREN_IN_A_PART: usize = 13;
#[cfg(feature = "sense")]
const SENSE_HEAD: usize = 7;
#[cfg(feature = "sense")]
const SENSE_LINE: usize = 6;
#[cfg(feature = "sense")]
const NO_LINE: u16 = 0xFFFF;

struct Restored {
    net: Net,
    n: usize,
    port: usize,
    short: u16,
    records: Records,
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn record(records: &Records, item: NvId) -> &Vec<u8> {
    records.get(&(item.get())).unwrap_or_else(|| panic!("no record {}", name_of(item.get())))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Keys {
    Exchanged,
    BeingExchanged,
}

fn key_at(bytes: &[u8], at: usize) -> [u8; 16] {
    let mut key = [0u8; 16];
    key.copy_from_slice(&bytes[at..at + 16]);
    key
}

fn restore(bulb: &str, identity: Identity, cause: ResetCause) -> Restored {
    restore_with(bulb, identity, cause, Keys::Exchanged)
}

fn restore_with(bulb: &str, identity: Identity, cause: ResetCause, keys: Keys) -> Restored {
    let records = snapshot(bulb);
    let mut net = Net::new();
    net.identity = identity;
    if keys == Keys::Exchanged {
        net.coord.use_key(&KEY_AFTER_ROTATION, KEY_SEQ_AFTER_ROTATION, false);
    }
    net.coord.fc = COORD_COUNTERS;
    net.coord.aps_fc = COORD_COUNTERS;
    let n = net.add_node();
    let port = net.nodes[n].id;
    let network = record(&records, NvItem::Network.id());
    let short = u16_at(network, NETWORK_SHORT);
    let tclk = key_at(network, NETWORK_TCLK);
    let tclk_new = (keys == Keys::BeingExchanged).then(|| key_at(network, NETWORK_NEXT_TCLK));
    net.coord.devices.push(Device { ext: ext_of(&net, n), short, announced: true, link_status: false, tclk, tclk_new, verified: keys == Keys::Exchanged, parent: None, left: false });
    {
        let mut air = net.air.borrow_mut();
        air.ports[port].nv = records.iter().map(|(id, bytes)| (*id, bytes.clone())).collect();
        air.ports[port].staging = staged_at_the_cut();
    }
    restart(&mut net, n, cause);
    Restored { net, n, port, short, records }
}

fn restored(bulb: &str, identity: Identity) -> Restored {
    let mut r = restore(bulb, identity, ResetCause::PowerOn);
    r.net.run(2_000);
    r
}

impl Restored {
    fn now_stored(&self, item: NvId) -> Option<Vec<u8>> {
        self.net.air.borrow().ports[self.port].nv.get(&(item.get())).cloned()
    }

    fn forget(&mut self, item: NvId) {
        self.net.air.borrow_mut().ports[self.port].nv.remove(&(item.get()));
    }

    fn snapshot(&self, item: NvId) -> Vec<u8> {
        record(&self.records, item).clone()
    }

    fn assert_written_again_as_it_was(&self, bulb: &str, item: NvId) {
        assert_eq!(self.now_stored(item).map(|b| hex(&b)), Some(hex(&self.snapshot(item))), "{bulb}: {} written again", name_of(item.get()));
    }

    fn children(&self) -> Vec<(u64, u16, u8, u8)> {
        [NvItem::Children.id(), NvItem::Children1.id(), NvItem::Children2.id()]
            .iter()
            .flat_map(|item| record(&self.records, *item)[1..].as_chunks::<CHILD_RECORD>().0)
            .map(|c| (u64::from_le_bytes(c[..8].try_into().unwrap()), u16_at(c, 8), c[10], c[11]))
            .collect()
    }

    fn child(&mut self, i: usize) -> Zed {
        let (ext, short, capability, _) = self.children()[i];
        let mut zed = Zed::new(&self.net.air, capability & 0x08 == 0);
        self.net.link(0, zed.id, 0);
        zed.ext = ext;
        zed.short = short;
        zed.parent = self.short;
        zed.key = Some(KEY_AFTER_ROTATION);
        zed.key_seq = KEY_SEQ_AFTER_ROTATION;
        {
            let mut air = self.net.air.borrow_mut();
            air.ports[zed.id].ext = ext;
            air.ports[zed.id].short = short;
            air.ports[zed.id].pan = PAN;
        }
        self.net.coord.via.insert(short, self.short);
        zed
    }
}

fn nwk_counters(net: &Net, port: usize, since: u32) -> Vec<u32> {
    net.sent_by(port, since)
        .iter()
        .filter_map(|mpdu| {
            let (mh, off) = mac::Header::parse(mpdu)?;
            let payload = &mpdu[off..];
            let (h, hl) = nwk::Header::parse(payload).filter(|_| mh.frame_type == mac::FRAME_DATA)?;
            nwk::parse_aux(payload, hl).filter(|_| h.security).map(|aux| aux.counter)
        })
        .collect()
}

fn aps_counters(net: &Net, port: usize, since: u32) -> Vec<u32> {
    net.nwk_sent_by(port, since)
        .into_iter()
        .filter(|(_, h, p)| h.frame_type == nwk::FRAME_DATA && p[0] & 0x20 != 0)
        .map(|(_, _, p)| u32_at(&p, if p[0] & 3 == 1 { 3 } else { 9 }))
        .collect()
}

fn beacon_of(net: &mut Net, port: usize) -> mac::Beacon {
    let asker = net.air.borrow_mut().add_port(0x0015_8D00_0000_BEAC);
    let mut f = Buf::new();
    mac::Header { frame_type: mac::FRAME_CMD, security: false, pending: false, ack_request: false, seq: 1, dst_pan: 0xFFFF, dst: Addr::Short(0xFFFF), src_pan: 0xFFFF, src: Addr::None }.write(&mut f);
    f.u8(mac::CMD_BEACON_REQ);
    let since = net.now();
    net.air.borrow_mut().transmit(asker, f.as_slice());
    net.run(1_000);
    net.sent_by(port, since)
        .iter()
        .find_map(|mpdu| {
            let (h, off) = mac::Header::parse(mpdu)?;
            mac::Beacon::parse(&h, &mpdu[off..]).filter(|_| h.frame_type == mac::FRAME_BEACON)
        })
        .expect("a beacon of the bulb")
}

fn under_the_key_before_the_switch(r: &mut Restored) -> u8 {
    r.net.coord.use_key(&NWK_KEY, 0, false);
    let seq = r.net.coord.zcl(r.short, BASIC, 0x00, 0x00, &[0x00, 0x00]);
    r.net.coord.use_key(&KEY_AFTER_ROTATION, KEY_SEQ_AFTER_ROTATION, false);
    r.net.run(100);
    seq
}

#[test]
fn a_restored_bulb_is_on_its_network_with_its_addresses_and_keys() {
    for (bulb, identity) in bulbs() {
        let mut r = restore(bulb, identity, ResetCause::PowerOn);
        let stack = &r.net.nodes[r.n].stack;
        assert_eq!((stack.state(), stack.short_address(), stack.pan_id(), stack.channel()), (State::Up, FIRST_SHORT, PAN, CHANNEL), "{bulb}");
        assert_eq!(r.short, FIRST_SHORT);
        let seq = under_the_key_before_the_switch(&mut r);
        assert_eq!(r.net.coord.last_zcl(r.short, BASIC, 0x01).map(|rsp| rsp[1]), Some(seq), "{bulb}: reads the key before the switch from one not heard under the new one");
        r.net.run(2_000);
        let beacon = beacon_of(&mut r.net, r.port);
        assert_eq!((beacon.pan, beacon.short, beacon.ext_pan, beacon.update_id, beacon.depth), (PAN, FIRST_SHORT, EXT_PAN, UPDATE_ID, 1), "{bulb}");
        assert_eq!(read(&mut r.net, r.short, 1, BASIC, 0x0000).len(), 2, "{bulb}: answers under the network key it switched to");
        let seq = under_the_key_before_the_switch(&mut r);
        assert_ne!(r.net.coord.last_zcl(r.short, BASIC, 0x01).map(|rsp| rsp[1]), Some(seq), "{bulb}: the old key from one that moved on is a replay");
        assert_eq!(read(&mut r.net, r.short, 1, BASIC, 0x0000).len(), 2, "{bulb}: and the bulb stays with the new key");
        let before = r.net.coord.aps_encrypted_rx;
        let seq = r.net.coord.zcl_encrypted(r.short, BASIC, 0x00, 0x00, &[0x00, 0x00]);
        r.net.run(100);
        assert_eq!(r.net.coord.last_zcl(r.short, BASIC, 0x01).map(|rsp| rsp[1]), Some(seq), "{bulb}");
        assert!(r.net.coord.aps_encrypted_rx > before && r.net.coord.mic_failures == 0, "{bulb}: answered under the Trust Center link key");
    }
}

#[test]
fn a_restart_steps_the_frame_counters_and_counts_itself_and_leaves_every_other_record_alone() {
    for (bulb, identity) in bulbs() {
        let mut r = restore(bulb, identity, ResetCause::PowerOn);
        let counters = r.snapshot(NvItem::Counters.id());
        let (nwk_stored, aps_stored) = (u32_at(&counters, 0), u32_at(&counters, 4));
        assert!(aps_stored >= 1024 && nwk_stored > aps_stored, "{bulb}: counters {nwk_stored} and {aps_stored} in the snapshot, each its own");
        let since = r.net.now();
        r.net.run(2_000);
        r.net.coord.zcl_encrypted(r.short, BASIC, 0x00, 0x00, &[0x00, 0x00]);
        r.net.run(200);
        let sent = nwk_counters(&r.net, r.port, since);
        assert!(sent.len() >= 2, "{bulb}: {} secured frames", sent.len());
        assert_eq!(sent, (nwk_stored..nwk_stored + sent.len() as u32).collect::<Vec<u32>>(), "{bulb}: from the stored counter on, none twice");
        let secured = aps_counters(&r.net, r.port, since);
        assert!(!secured.is_empty(), "{bulb}: an answer under the link key");
        assert_eq!(secured, (aps_stored..aps_stored + secured.len() as u32).collect::<Vec<u32>>(), "{bulb}: from the stored counter on, none twice");
        let mut stepped = (nwk_stored + 1024).to_le_bytes().to_vec();
        stepped.extend_from_slice(&(aps_stored + 1024).to_le_bytes());
        let (resets, watchdog) = ((RESETS_STORED + 1).to_le_bytes(), WATCHDOG_RESETS_STORED.to_le_bytes());
        for (id, bytes) in &r.records {
            let item = ITEMS.iter().find(|(item, _)| item.get() == *id).map(|(item, _)| *item);
            assert!(item.is_some() || *id > LightApp::NV_LAST, "{bulb}: item {id} is a known item");
            let want = match item {
                Some(item) if item == NvItem::Counters.id() => stepped.clone(),
                Some(item) if item == NvItem::Boot.id() => vec![1, resets[0], resets[1], watchdog[0], watchdog[1]],
                _ => bytes.clone(),
            };
            let now = r.net.air.borrow().ports[r.port].nv.get(id).cloned();
            assert_eq!(now.map(|b| hex(&b)), Some(hex(&want)), "{bulb}: {} after the restart", name_of(*id));
        }
        assert_eq!(stored(&r.net, r.n).len(), r.records.len(), "{bulb}: no record more");
    }
}

#[test]
fn a_restart_by_the_watchdog_counts_it_and_stores_the_counters_with_one_more_write() {
    for (bulb, identity) in bulbs() {
        let r = restore(bulb, identity, ResetCause::Watchdog);
        assert_eq!(r.net.nodes[r.n].stack.resets(), (RESETS_STORED + 1, WATCHDOG_RESETS_STORED + 1), "{bulb}");
        let (resets, watchdog) = ((RESETS_STORED + 1).to_le_bytes(), (WATCHDOG_RESETS_STORED + 1).to_le_bytes());
        assert_eq!(r.now_stored(NvItem::Boot.id()), Some(vec![1, resets[0], resets[1], watchdog[0], watchdog[1]]), "{bulb}");
        let mut want = r.snapshot(NvItem::Diagnostics.id());
        let writes = (u16_at(&want, DIAGNOSTICS_WRITES) + 1).to_le_bytes();
        want[DIAGNOSTICS_WRITES..DIAGNOSTICS_WRITES + 2].copy_from_slice(&writes);
        assert_eq!(r.now_stored(NvItem::Diagnostics.id()).map(|b| hex(&b)), Some(hex(&want)), "{bulb}: the counters with the write of the frame counters");
    }
}

#[test]
fn the_diagnostic_counters_go_on_from_the_stored_ones() {
    for (bulb, identity) in bulbs() {
        let mut r = restore(bulb, identity, ResetCause::PowerOn);
        let snapshot = r.snapshot(NvItem::Diagnostics.id());
        let at = DIAGNOSTICS_MAC_RX_UCAST;
        let mac = r.net.nodes[r.n].stack.mac_counters();
        assert_eq!(
            (mac.rx_ucast, mac.tx_ucast, mac.tx_ucast_retries, mac.tx_ucast_failures),
            (u32_at(&snapshot, at), u32_at(&snapshot, at + 4), u16_at(&snapshot, at + 8) as u32, u16_at(&snapshot, at + 10) as u32),
            "{bulb}"
        );
        assert!(mac.rx_ucast > 1000 && mac.tx_ucast > 1000, "{bulb}: counters of a bulb that has worked");
        assert_eq!(r.net.nodes[r.n].stack.resets(), (RESETS_STORED + 1, WATCHDOG_RESETS_STORED), "{bulb}");
        r.net.run(2_000);
        assert_eq!(read(&mut r.net, r.short, 1, DIAGNOSTICS, 0x0000), vec![T_U16, RESETS_STORED as u8 + 1, 0], "{bulb}");
        let writes = u16_at(&snapshot, DIAGNOSTICS_WRITES) + 1;
        assert_eq!(read(&mut r.net, r.short, 1, DIAGNOSTICS, 0x0001), vec![T_U16, writes as u8, (writes >> 8) as u8], "{bulb}");
    }
}

fn group_membership(net: &mut Net, short: u16) -> Vec<u8> {
    let seq = net.coord.zcl(short, GROUPS, 0x01, 0x02, &[0]);
    net.run(100);
    let rsp = net.coord.last_zcl(short, GROUPS, 0x02).expect("a group membership response");
    assert_eq!(rsp[1], seq);
    rsp[4..].to_vec()
}

fn binding_table(net: &mut Net, short: u16) -> Vec<u8> {
    let mut entries = vec![];
    let mut start = 0u8;
    loop {
        let rsp = zdo(net, short, 0x0033, &[start]);
        assert_eq!((rsp[0], rsp[2]), (0x00, start));
        entries.extend_from_slice(&rsp[4..]);
        start += rsp[3];
        if start >= rsp[1] {
            return entries;
        }
    }
}

fn bound(ext: u64, identity: &Identity) -> Vec<u8> {
    let mut entries = vec![];
    for (ep, cluster, dst) in bindings(identity) {
        entries.extend_from_slice(&ext.to_le_bytes());
        entries.push(ep);
        entries.extend_from_slice(&cluster.to_le_bytes());
        entries.extend_from_slice(&dst);
    }
    entries
}

#[test]
fn the_groups_bindings_reports_and_light_options_come_back() {
    for (bulb, identity) in bulbs() {
        let mut r = restored(bulb, identity);
        let (a, b) = (GROUP_A.to_le_bytes(), GROUP_B.to_le_bytes());
        assert_eq!(group_membership(&mut r.net, r.short), vec![2, a[0], a[1], b[0], b[1]], "{bulb}");
        let ext = ext_of(&r.net, r.n);
        assert_eq!(hex(&binding_table(&mut r.net, r.short)), hex(&bound(ext, &identity)), "{bulb}");
        for (cluster, attr, config) in standard_reports(&identity) {
            let mut want = vec![0x00];
            want.extend_from_slice(&configured(attr, &config));
            assert_eq!(reporting_configuration(&mut r.net, r.short, 1, cluster, Scope::Standard, attr), want, "{bulb}: cluster {cluster:#06x}");
        }
        assert_eq!(read(&mut r.net, r.short, 1, LEVEL, 0x000F), vec![T_BITMAP8, LEVEL_OPTIONS], "{bulb}");
        assert_eq!(read(&mut r.net, r.short, 1, LEVEL, 0x0011), vec![T_U8, ON_LEVEL], "{bulb}");
        let settings = r.net.nodes[r.n].stack.light_settings();
        assert_eq!((settings.level_options, settings.color_options), (LEVEL_OPTIONS, identity.color_temperature.then_some(COLOR_OPTIONS)), "{bulb}");
        if identity.color_temperature {
            assert_eq!(read(&mut r.net, r.short, 1, COLOR, 0x000F), vec![T_BITMAP8, COLOR_OPTIONS], "{bulb}");
        }
        assert!(r.net.nodes[r.n].stack.allows_children(), "{bulb}");
        r.net.coord.zcl(r.short, ON_OFF, 0x11, 0x00, &[]);
        r.net.run(100);
        r.net.coord.zcl(r.short, ON_OFF, 0x11, 0x01, &[]);
        r.net.run(1_000);
        assert_eq!((r.net.nodes[r.n].on, r.net.nodes[r.n].level), (true, ON_LEVEL), "{bulb}: on at the on-level");
        r.net.coord.zcl_group(GROUP_B, ON_OFF, 0x00, &[]);
        r.net.run(3_000);
        assert!(!r.net.nodes[r.n].on, "{bulb}: a command to its group");
        let reported: Vec<Vec<u8>> = r.net.coord.zcl_rx.iter().filter(|(s, c, f)| *s == r.short && *c == ON_OFF && f[2] == 0x0A).map(|(_, _, f)| f[3..].to_vec()).collect();
        assert_eq!(reported.last(), Some(&vec![0x00, 0x00, 0x10, 0x00]), "{bulb}: reported to the binding");
    }
}

fn scene_membership(net: &mut Net, short: u16) -> Vec<u8> {
    let g = GROUP_A.to_le_bytes();
    let seq = net.coord.zcl(short, SCENES, 0x01, 0x06, &g);
    net.run(100);
    let rsp = net.coord.last_zcl(short, SCENES, 0x06).expect("a scene membership response");
    assert_eq!(rsp[..4], [0x19, seq, 0x06, 0x00]);
    assert_eq!(rsp[5..7], g);
    rsp[8..].to_vec()
}

fn recall(net: &mut Net, short: u16, id: u8) {
    let g = GROUP_A.to_le_bytes();
    command(net, short, SCENES, 0x05, &[g[0], g[1], id]);
    net.run(500);
}

#[test]
fn the_scenes_come_back_with_their_levels_and_colours() {
    for (bulb, identity) in bulbs() {
        let mut r = restored(bulb, identity);
        assert_eq!(scene_membership(&mut r.net, r.short), scene_ids(&identity), "{bulb}");
        let g = GROUP_A.to_le_bytes();
        let seq = r.net.coord.zcl(r.short, SCENES, 0x01, 0x01, &[g[0], g[1], 6]);
        r.net.run(100);
        let mut want = vec![0x19, seq, 0x01, 0x00];
        want.extend_from_slice(&added_scene());
        let view = r.net.coord.last_zcl(r.short, SCENES, 0x01).unwrap();
        assert_eq!(view[..want.len()], want[..], "{bulb}: the added scene, its transition time and level");
        recall(&mut r.net, r.short, 5);
        assert!(!r.net.nodes[r.n].on, "{bulb}: the scene stored off");
        recall(&mut r.net, r.short, 1);
        let node = &r.net.nodes[r.n];
        assert_eq!((node.on, node.level), (true, 100), "{bulb}");
        if identity.color {
            recall(&mut r.net, r.short, 2);
            let node = &r.net.nodes[r.n];
            assert_eq!((node.color_mode, node.x, node.y), (bulb_core::colour::ColorMode::Xy, 0x4CCD, 0x9999), "{bulb}");
            recall(&mut r.net, r.short, 3);
            let node = &r.net.nodes[r.n];
            assert_eq!((node.color_mode, node.hue, node.sat), (bulb_core::colour::ColorMode::HueSaturation, 40, 200), "{bulb}");
        }
        if identity.color_temperature {
            recall(&mut r.net, r.short, 4);
            let node = &r.net.nodes[r.n];
            assert_eq!((node.color_mode, node.color_temp), (bulb_core::colour::ColorMode::Temperature, 250), "{bulb}");
        }
    }
}

#[test]
fn the_reports_of_the_objects_and_the_diagnostics_come_back() {
    for (bulb, identity) in bulbs() {
        let mut r = restored(bulb, identity);
        for (ep, cluster, scope, attr, config) in object_reports(&identity) {
            let mut want = vec![0x00];
            want.extend_from_slice(&configured(attr, &config));
            assert_eq!(reporting_configuration(&mut r.net, r.short, ep, cluster, scope, attr), want, "{bulb}: endpoint {ep} cluster {cluster:#06x} attribute {attr:#06x}");
        }
        r.net.run(61_000);
        let flags = r.net.coord.last_zcl_ep(r.short, 2, ANALOG_INPUT, 0x0A).expect("a periodic report of the object");
        assert_eq!(flags[3..6], [0x6F, 0x00, T_BITMAP8], "{bulb}");
    }
}

#[test]
fn the_children_come_back_and_are_served() {
    for (bulb, identity) in bulbs() {
        let mut r = restored(bulb, identity);
        let children = r.children();
        assert_eq!((children.len(), r.net.nodes[r.n].stack.child_count()), (CHILDREN_JOINED, CHILDREN_JOINED), "{bulb}");
        for (i, (ext, short, capability, timeout)) in children.iter().enumerate() {
            assert_eq!((*capability, *timeout), (if child_is_sleepy(i) { 0x80 } else { 0x88 }, child_timeout(i).unwrap_or(8)), "{bulb}: child {i}");
            let s = short.to_le_bytes();
            let mut want = vec![0x00];
            want.extend_from_slice(&ext.to_le_bytes());
            want.extend_from_slice(&s);
            assert_eq!(zdo(&mut r.net, r.short, 0x0001, &[s[0], s[1], 0, 0]), want, "{bulb}: child {i}");
        }
        assert_eq!(read(&mut r.net, r.short, 6, ANALOG_INPUT, 0x0055), [vec![0x39], (CHILDREN_JOINED as f32).to_le_bytes().to_vec()].concat(), "{bulb}");
        let mut listening = r.child(0);
        r.net.coord.zcl(listening.short, ON_OFF, 0x11, 0x01, &[]);
        r.net.run(300);
        listening.drain();
        assert!(listening.rx.iter().any(|(h, _)| h.dst == listening.short && h.src == 0x0000), "{bulb}: a child that listens gets its frame at once");
        let mut sleepy = r.child(1);
        r.net.coord.zcl(sleepy.short, ON_OFF, 0x11, 0x01, &[]);
        r.net.run(300);
        sleepy.drain();
        assert!(sleepy.rx.is_empty(), "{bulb}: kept for a child that sleeps");
        assert!(r.net.air.borrow().ports[r.port].pending.0.contains(&sleepy.short), "{bulb}");
        sleepy.poll(&mut r.net, 50);
        assert!(sleepy.rx.iter().any(|(h, _)| h.dst == sleepy.short && h.src == 0x0000), "{bulb}: handed over at its poll");
    }
}

fn proxy_table(net: &mut Net, short: u16) -> Vec<u8> {
    let mut entries = vec![];
    let mut index = 0u8;
    loop {
        let seq = net.coord.gp_unicast(short, 0x19, 0x0B, &[0x08, index]);
        net.run(100);
        let rsp = net.coord.last_zcl(short, GP, 0x0B).expect("a proxy table response");
        assert_eq!(rsp[..4], [0x11, seq, 0x0B, 0x00]);
        assert_eq!(rsp[5], index);
        entries.extend_from_slice(&rsp[7..]);
        index += rsp[6];
        if index >= rsp[4] {
            return entries;
        }
    }
}

fn gp_keys(net: &mut Net, short: u16) -> Vec<u8> {
    let seq = net.coord.gp_unicast(short, 0x08, 0x00, &[0x20, 0x00, 0x21, 0x00, 0x22, 0x00]);
    net.run(100);
    let rsp = net.coord.last_zcl(short, GP, 0x01).expect("a read attributes response of the proxy");
    assert_eq!(rsp[..3], [0x10, seq, 0x01]);
    rsp[3..].to_vec()
}

fn notifications(net: &Net) -> usize {
    net.coord.zcl_rx.iter().filter(|(_, c, f)| *c == GP && f[2] == 0x00).count()
}

const PROXY_TABLE: &str = "5844452371011397000000c0c1c2c3c4c5c6c7c8c9cacbcccdcecf0101000000004b12000000ff3801420000000000000001840bffffff5a41feff55443322110005132c010000c0c1c2c3c4c5c6c7c8c9cacbcccdcecf0201000000004b120000007766554433221100214302850b851b860b861bff9828990000003412075840770700000bc8000000000000000000000000000000000000000101000000004b12000000ff";

#[test]
fn the_proxy_table_and_the_green_power_keys_come_back() {
    for (bulb, identity) in bulbs() {
        let mut r = restored(bulb, identity);
        assert_eq!(hex(&proxy_table(&mut r.net, r.short)), PROXY_TABLE, "{bulb}");
        let mut keys = vec![0x20, 0x00, 0x00, 0x18, 0x02, 0x21, 0x00, 0x00, 0xF1];
        keys.extend_from_slice(&GP_SHARED_KEY);
        keys.extend_from_slice(&[0x22, 0x00, 0x00, 0xF1]);
        keys.extend_from_slice(&GP_LINK_KEY);
        assert_eq!(gp_keys(&mut r.net, r.short), keys, "{bulb}");
        let mut switch = Gpd::new(&r.net.air, GPD_SWITCH, Some(GPD_KEY));
        switch.counter = SWITCH_COUNTER_STORED - 1;
        switch.send(0x22, &[]);
        r.net.run(300);
        assert_eq!(notifications(&r.net), 0, "{bulb}: the frame counter stored is not taken again");
        switch.send(0x22, &[]);
        r.net.run(300);
        assert_eq!(notifications(&r.net), 1, "{bulb}: the next one is forwarded, decrypted with the stored key");
    }
}

#[test]
fn the_ble_settings_come_back() {
    for (bulb, identity) in bulbs() {
        let mut r = restored(bulb, identity);
        let stack = &r.net.nodes[r.n].stack;
        assert_eq!((stack.ble_mode(), stack.ble_window_minutes()), (BleMode::Window, BLE_WINDOW_MIN), "{bulb}");
        assert_eq!(read_mfr(&mut r.net, r.short, SETTINGS, 0x0000), vec![T_ENUM8, 1], "{bulb}");
        assert_eq!(read_mfr(&mut r.net, r.short, SETTINGS, 0x0001), [vec![T_U16], BLE_WINDOW_MIN.to_le_bytes().to_vec()].concat(), "{bulb}");
        assert_eq!(read(&mut r.net, r.short, 8, 0x000D, 0x0055), [vec![0x39], (BLE_WINDOW_MIN as f32).to_le_bytes().to_vec()].concat(), "{bulb}");
    }
}

#[cfg(feature = "sense")]
#[test]
fn the_motion_sensing_comes_back_with_its_line() {
    for (bulb, identity) in bulbs() {
        let mut r = restored(bulb, identity);
        let snapshot = r.snapshot(SENSE_RECORD_ID);
        let lines: Vec<&[u8; SENSE_LINE]> = snapshot[SENSE_HEAD..].as_chunks::<SENSE_LINE>().0.iter().filter(|l| u16_at(&l[..], 0) != NO_LINE).collect();
        assert_eq!(lines.len(), 1, "{bulb}: the line to the other bulb");
        assert!(r.net.nodes[r.n].stack.sense_on(), "{bulb}");
        assert_eq!(read_mfr(&mut r.net, r.short, SENSE, 0x0000), vec![T_U8, snapshot[1]], "{bulb}");
        assert_eq!(read_mfr(&mut r.net, r.short, SENSE, 0x0001), vec![T_U8, SENSE_ON_RATE], "{bulb}");
        assert_eq!(read(&mut r.net, r.short, 1, OCCUPANCY, 0x0010), [vec![T_U16], OCCUPIED_TO_UNOCCUPIED_S.to_le_bytes().to_vec()].concat(), "{bulb}");
        assert_eq!(read_mfr(&mut r.net, r.short, SENSE, 0x0004)[1..], [1], "{bulb}: self-tuning");
        assert_eq!(read_mfr(&mut r.net, r.short, SENSE, 0x0006)[1..], [1], "{bulb}: automatic calibration");
        let line = lines[0];
        assert_eq!(read_mfr(&mut r.net, r.short, SENSE, 0x0005), vec![0x41, 4, line[0], line[1], line[2], line[3]], "{bulb}: the calibrated sensitivity and its anchor");
        assert_ne!(line[2], snapshot[1], "{bulb}: a calibration set the line apart from the default");
    }
}

fn block_requests(net: &Net, port: usize, since: u32) -> Vec<u32> {
    net.nwk_sent_by(port, since).into_iter().filter(|(_, _, p)| p.len() > 23 && u16_at(p, 2) == OTA && p[10] == 0x03).map(|(_, _, p)| u32_at(&p, 20)).collect()
}

#[test]
fn the_download_goes_on_from_the_stored_checkpoint() {
    for (bulb, identity) in bulbs() {
        let mut r = restored(bulb, identity);
        let progress = r.snapshot(NvItem::OtaProgress.id());
        let offset = u32_at(&progress, OTA_PROGRESS_OFFSET);
        assert!(offset > 4096 && (offset as usize) < OTA_BLOCKS_AT_THE_CUT as usize * OTA_BLOCK, "{bulb}: a checkpoint at {offset}");
        offer(&mut r.net, &identity);
        let since = r.net.now();
        r.net.coord.ota_notify(r.short);
        r.net.run_until(120_000, "upgrade end", |net| net.coord.ota_end.is_some());
        r.net.run(2_000);
        assert_eq!(block_requests(&r.net, r.port, since).first(), Some(&offset), "{bulb}: the first block asked for");
        assert_eq!(r.net.coord.ota_end, Some(0x00), "{bulb}");
        let image = ota_image();
        let port = &r.net.air.borrow().ports[r.port];
        assert!(port.activated, "{bulb}");
        assert_eq!(port.staging[..image.len()], image[..], "{bulb}: the image whole, the part before the cut and the part after");
    }
}

fn write_again(change: impl Fn(&mut Restored, Identity), items: &[NvId]) {
    for (bulb, identity) in bulbs() {
        let mut r = restored(bulb, identity);
        for item in items {
            r.forget(*item);
        }
        change(&mut r, identity);
        for item in items {
            r.assert_written_again_as_it_was(bulb, *item);
        }
    }
}

#[test]
fn the_network_record_is_written_again_byte_for_byte() {
    write_again(|r, _| network_update(&mut r.net, r.short, UPDATE_ID), &[NvItem::Network.id()]);
}

#[test]
fn the_tables_are_written_again_byte_for_byte() {
    write_again(|r, _| write(&mut r.net, r.short, LEVEL, 0x0011, T_U8, &[ON_LEVEL]), &[NvItem::Tables.id()]);
}

#[test]
fn the_scenes_are_written_again_byte_for_byte() {
    write_again(
        |r, _| {
            r.net.coord.zcl(r.short, SCENES, 0x01, 0x00, &added_scene());
            r.net.run(100);
        },
        &[SCENES_RECORD],
    );
}

#[test]
fn the_reports_of_the_objects_are_written_again_byte_for_byte() {
    write_again(
        |r, identity| {
            let (ep, cluster, scope, attr, config) = object_reports(&identity).remove(0);
            configure_reporting(&mut r.net, r.short, ep, cluster, scope, &configured(attr, &config));
        },
        &[NvItem::Reports.id()],
    );
}

#[test]
fn the_ble_settings_are_written_again_byte_for_byte() {
    write_again(|r, _| write_mfr(&mut r.net, r.short, SETTINGS, 0x0001, T_U16, &BLE_WINDOW_MIN.to_le_bytes()), &[SETTINGS_RECORD]);
}

#[cfg(feature = "sense")]
#[test]
fn the_motion_sensing_record_is_written_again_byte_for_byte() {
    write_again(|r, _| write_mfr(&mut r.net, r.short, SENSE, 0x0004, T_U8, &[1]), &[SENSE_RECORD_ID]);
}

#[test]
fn the_green_power_keys_are_written_again_byte_for_byte() {
    write_again(|r, _| write_gp_keys(&mut r.net, r.short), &[NvItem::GpKeys.id()]);
}

#[test]
fn the_proxy_table_entries_are_written_again_byte_for_byte() {
    write_again(
        |r, _| {
            for mut pairing in pairings().into_iter().chain(sensor_pairings()) {
                if pairing.gpd == GPD_SWITCH {
                    pairing.counter = None;
                }
                r.net.coord.gp_pair(&pairing);
                r.net.run(200);
            }
        },
        &[NvItem::Proxy0.id(), NvItem::Proxy1.id(), NvItem::Proxy2.id(), NvItem::Proxy3.id(), NvItem::Proxy4.id()],
    );
}

fn ask_for_timeout(r: &mut Restored, zed: &mut Zed, timeout: u8) {
    let mut h = zed.header(nwk::FRAME_CMD, r.short);
    h.radius = 1;
    zed.nwk_send(h, &[nwk::CMD_TIMEOUT_REQUEST, timeout, 0]);
    r.net.run(100);
}

#[test]
fn every_part_of_the_children_is_written_again_byte_for_byte() {
    for (bulb, identity) in bulbs() {
        let mut r = restored(bulb, identity);
        for (part, item) in [NvItem::Children.id(), NvItem::Children1.id(), NvItem::Children2.id()].into_iter().enumerate() {
            let i = part * CHILDREN_IN_A_PART;
            let timeout = r.children()[i].3;
            let mut zed = r.child(i);
            ask_for_timeout(&mut r, &mut zed, timeout ^ 1);
            assert_ne!(r.now_stored(item), Some(r.snapshot(item)), "{bulb}: {} with another timeout of child {i}", name_of(item.get()));
            r.forget(item);
            ask_for_timeout(&mut r, &mut zed, timeout);
            r.assert_written_again_as_it_was(bulb, item);
        }
    }
}

const SET_BY_THE_COMMANDS_ALONE: [NvId; 12] = [
    NvItem::Tables.id(),
    SCENES_RECORD,
    NvItem::Proxy0.id(),
    NvItem::Proxy1.id(),
    NvItem::Proxy2.id(),
    NvItem::Proxy3.id(),
    NvItem::Proxy4.id(),
    NvItem::GpKeys.id(),
    NvItem::Reports.id(),
    SETTINGS_RECORD,
    NvItem::OtaProgress.id(),
    NvItem::Boot.id(),
];

#[cfg(feature = "sense")]
const SET_BY_TIMING_AND_RANDOM_NUMBERS_TOO: [NvId; 7] =
    [NvItem::Network.id(), NvItem::Counters.id(), NvItem::Children.id(), NvItem::Children1.id(), NvItem::Children2.id(), NvItem::Diagnostics.id(), SENSE_RECORD_ID];

fn assert_the_same_history_stores(items: &[NvId], meaning: &str) {
    for (bulb, identity) in bulbs() {
        let (net, n) = populate(identity);
        let now = stored(&net, n);
        let was = snapshot(bulb);
        for item in items {
            assert_eq!(hex(record(&now, *item)), hex(record(&was, *item)), "{bulb}: {}: {meaning}", name_of(item.get()));
        }
    }
}

#[test]
fn the_same_history_stores_the_same_records() {
    assert_the_same_history_stores(&SET_BY_THE_COMMANDS_ALONE, "this record depends on the commands the bulb got and on nothing else, so its format changed");
}

#[cfg(feature = "sense")]
#[test]
fn the_same_history_gives_the_same_link_key_counters_child_addresses_and_calibration() {
    assert_the_same_history_stores(
        &SET_BY_TIMING_AND_RANDOM_NUMBERS_TOO,
        "the format of this record is proven by the tests that restore it and write it again; a difference here alone means the stack sends at other moments or draws random numbers in another order than e807a0f did",
    );
}

fn rekeying() -> Restored {
    restore_with(REKEYING, bulbs()[0].1, ResetCause::PowerOn, Keys::BeingExchanged)
}

#[test]
fn a_bulb_restored_in_the_middle_of_both_key_exchanges_finishes_them() {
    let mut r = rekeying();
    let was = r.snapshot(NvItem::Network.id());
    let (link_key, next_link_key) = (key_at(&was, NETWORK_TCLK), key_at(&was, NETWORK_NEXT_TCLK));
    assert_eq!((was[NETWORK_PREVIOUS_KEY_FLAGS], was[NETWORK_LINK_KEY_STATE]), (NEXT_KEY_HELD, LINK_KEY_UNVERIFIED));
    assert_eq!((link_key, key_at(&was, NETWORK_KEY), key_at(&was, NETWORK_PREVIOUS_KEY)), (TCLK, NWK_KEY, KEY_AFTER_ROTATION));
    assert_ne!(next_link_key, link_key);
    r.net.run(30_000);
    let device = r.net.coord.device(r.short).expect("the bulb at the Trust Center");
    assert_eq!((device.verified, device.tclk), (true, next_link_key), "the key it was given before the restart, verified after it");
    let before = r.net.coord.aps_encrypted_rx;
    let seq = r.net.coord.zcl_encrypted(r.short, BASIC, 0x00, 0x00, &[0x00, 0x00]);
    r.net.run(100);
    assert_eq!(r.net.coord.last_zcl(r.short, BASIC, 0x01).map(|rsp| rsp[1]), Some(seq));
    assert!(r.net.coord.aps_encrypted_rx > before && r.net.coord.mic_failures == 0);
    r.net.coord.switch_key(KEY_SEQ_AFTER_ROTATION);
    r.net.coord.use_key(&KEY_AFTER_ROTATION, KEY_SEQ_AFTER_ROTATION, false);
    r.net.run(100);
    assert_eq!(read(&mut r.net, r.short, 1, BASIC, 0x0000).len(), 2, "switched to the network key it held");
    let now = r.now_stored(NvItem::Network.id()).expect("the network record");
    assert_eq!((key_at(&now, NETWORK_KEY), key_at(&now, NETWORK_PREVIOUS_KEY), now[NETWORK_PREVIOUS_KEY_FLAGS]), (KEY_AFTER_ROTATION, NWK_KEY, PREVIOUS_KEY_HELD));
    assert_eq!((key_at(&now, NETWORK_TCLK), key_at(&now, NETWORK_NEXT_TCLK), now[NETWORK_LINK_KEY_STATE]), (next_link_key, next_link_key, LINK_KEY_VERIFIED));
}

#[test]
fn the_network_record_in_the_middle_of_both_key_exchanges_is_written_again_byte_for_byte() {
    let mut r = rekeying();
    r.net.coord.mute_key_exchange = true;
    r.forget(NvItem::Network.id());
    let update_id = r.snapshot(NvItem::Network.id())[NETWORK_UPDATE_ID];
    network_update(&mut r.net, r.short, update_id);
    r.assert_written_again_as_it_was(REKEYING, NvItem::Network.id());
}

#[test]
fn the_same_start_of_both_key_exchanges_stores_the_same_records() {
    let (net, n) = populate_rekeying();
    let was = snapshot(REKEYING);
    assert_eq!(stored(&net, n).iter().map(|(id, bytes)| (*id, hex(bytes))).collect::<Vec<_>>(), was.iter().map(|(id, bytes)| (*id, hex(bytes))).collect::<Vec<_>>());
}
