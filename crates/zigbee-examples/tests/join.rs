use crate::*;
use zigbee::stack::basic;
use zigbee_examples::plug::*;

const NODE_DESC_REQ: u16 = 0x0002;
const POWER_DESC_REQ: u16 = 0x0003;
const SIMPLE_DESC_REQ: u16 = 0x0004;
const ACTIVE_EP_REQ: u16 = 0x0005;
const MATCH_DESC_REQ: u16 = 0x0006;
const OTA: u16 = 0x0019;
const DISCOVER_ATTRIBUTES: u8 = 0x0C;
const DISCOVER_COMMANDS_RECEIVED: u8 = 0x11;
const T_STRING: u8 = 0x42;
const T_ENUM8: u8 = 0x30;

#[test]
fn the_plug_joins_as_a_router_and_announces_itself() {
    let (net, n, short) = joined();
    assert!(up(&net, n));
    let device = net.coord.devices.iter().find(|d| d.ext == ext(&net, n)).unwrap();
    assert!(device.announced && device.verified, "Device_annce and the verified Trust Center link key (BDB 3.0.1 10.2.5)");
    assert_eq!(device.short, short);
}

#[test]
fn its_descriptors_say_one_endpoint_of_a_smart_plug_powered_from_the_mains() {
    let (mut net, _, short) = joined();
    let s = short.to_le_bytes();
    let node = zdo(&mut net, short, NODE_DESC_REQ, &s);
    assert_eq!(node[..3], [0x00, s[0], s[1]]);
    assert_eq!(node[3] & 0x07, 0x01, "logical type router (R22 2.3.2.3.1)");
    assert_eq!(node[5] & 0x0E, 0x0E, "a full function device on the mains with its receiver on when idle (802.15.4 capability)");
    assert_eq!(zdo(&mut net, short, POWER_DESC_REQ, &s), [0x00, s[0], s[1], 0x10, 0xC1], "constant mains, current source mains, 100 %");
    assert_eq!(zdo(&mut net, short, ACTIVE_EP_REQ, &s), [0x00, s[0], s[1], 2, ENDPOINT, 242], "and the Green Power proxy of the core (BDB 3.0.1 6.10)");
    let mut simple = vec![0x00, s[0], s[1], 0, ENDPOINT, 0x04, 0x01, 0x51, 0x00, DEVICE_VERSION, 5];
    IN_CLUSTERS.iter().for_each(|c| simple.extend_from_slice(&c.to_le_bytes()));
    simple.extend_from_slice(&[1, 0x19, 0x00]);
    simple[3] = (simple.len() - 4) as u8;
    assert_eq!(zdo(&mut net, short, SIMPLE_DESC_REQ, &[s[0], s[1], ENDPOINT]), simple);
    let matched = zdo(&mut net, short, MATCH_DESC_REQ, &[s[0], s[1], 0x04, 0x01, 1, 0x04, 0x0B, 0]);
    assert_eq!(matched, [0x00, s[0], s[1], 1, ENDPOINT], "Match_Desc_req for Electrical Measurement finds endpoint 1");
    let ota = zdo(&mut net, short, MATCH_DESC_REQ, &[s[0], s[1], 0x04, 0x01, 0, 1, OTA as u8, 0]);
    assert_eq!(ota, [0x00, s[0], s[1], 1, ENDPOINT], "and the OTA client among the output clusters");
}

#[test]
fn basic_says_who_it_is_and_that_it_is_powered_from_the_mains() {
    let (mut net, _, short) = joined();
    let rsp = read(&mut net, short, basic::CLUSTER, &[0x0005, 0x0007, 0x0004]);
    let mut want = vec![0x05, 0x00, 0x00, T_STRING, 12];
    want.extend_from_slice(b"example-plug");
    want.extend_from_slice(&[0x07, 0x00, 0x00, T_ENUM8, 0x01]);
    want.extend_from_slice(&[0x04, 0x00, 0x00, T_STRING, 7]);
    want.extend_from_slice(b"Outglow");
    assert_eq!(rsp, want, "ModelIdentifier, PowerSource 0x01 (ZCL8 3.2.2.2.8: mains, single phase), ManufacturerName");
}

#[test]
fn the_attributes_and_commands_of_its_clusters_can_be_discovered() {
    let (mut net, _, short) = joined();
    let rsp = ask(&mut net, short, ELECTRICAL_MEASUREMENT, ZCL_GLOBAL, DISCOVER_ATTRIBUTES, &[0x00, 0x00, 20]);
    let ids: Vec<u16> = rsp[3..].chunks(3).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    assert_eq!(rsp[2], 1, "complete");
    assert_eq!(ids, [0x0000, 0x0505, 0x0508, 0x050B, 0x0600, 0x0601, 0x0602, 0x0603, 0x0604, 0x0605, 0xFFFD]);
    let rsp = ask(&mut net, short, ON_OFF, ZCL_GLOBAL, DISCOVER_COMMANDS_RECEIVED, &[0x00, 10]);
    assert_eq!(rsp[2..], [1, OFF, ON, TOGGLE]);
    let rsp = ask(&mut net, short, GROUPS, ZCL_GLOBAL, DISCOVER_COMMANDS_RECEIVED, &[0x00, 10]);
    assert_eq!(rsp[2..], [1, 0, 1, 2, 3, 4, 5]);
}

#[test]
fn the_measurement_is_read_with_its_formatting() {
    let (mut net, n, short) = joined();
    net.nodes[n].stack.with_app(|plug, cx| plug.switch(cx, true));
    measure(&mut net, n, KETTLE);
    let rsp = read(&mut net, short, ELECTRICAL_MEASUREMENT, &[0x0000, 0x0505, 0x0508, 0x050B, 0x0603, 0x0605, 0xFFFD]);
    let want = [
        &[0x00, 0x00, 0x00, 0x1B, 0x09, 0, 0, 0][..],
        &[0x05, 0x05, 0x00, 0x21, 230, 0],
        &[0x08, 0x05, 0x00, 0x21, 0xFC, 0x21],
        &[0x0B, 0x05, 0x00, 0x29, 0x20, 0x4E],
        &[0x03, 0x06, 0x00, 0x21, 0xE8, 0x03],
        &[0x05, 0x06, 0x00, 0x21, 10, 0],
        &[0xFD, 0xFF, 0x00, 0x21, 3, 0],
    ]
    .concat();
    assert_eq!(rsp, want, "active AC phase A; 230 V, 8.7 A (milliamps over 1000), 2000.0 W (tenths over 10), revision 3 (ZCL8 4.9)");
}

#[test]
fn a_plug_switched_off_reads_the_voltage_but_no_current_and_no_power() {
    let (mut net, n, short) = joined();
    measure(&mut net, n, KETTLE);
    let rsp = read(&mut net, short, ELECTRICAL_MEASUREMENT, &[0x0505, 0x0508, 0x050B]);
    let want = [&[0x05, 0x05, 0x00, 0x21, 230, 0][..], &[0x08, 0x05, 0x00, 0x21, 0, 0], &[0x0B, 0x05, 0x00, 0x29, 0, 0]].concat();
    assert_eq!(rsp, want, "the relay open: the mains still there, nothing drawn");
}

#[test]
fn groups_and_on_off_give_their_attributes_and_basic_its_reset_command() {
    let (mut net, _, short) = joined();
    let rsp = ask(&mut net, short, GROUPS, ZCL_GLOBAL, DISCOVER_ATTRIBUTES, &[0x00, 0x00, 20]);
    assert_eq!(rsp[2..], [1, 0x00, 0x00, 0x18, 0xFD, 0xFF, 0x21], "NameSupport map8 and ClusterRevision (ZCL8 3.6.2.2)");
    assert_eq!(read(&mut net, short, GROUPS, &[0x0000, 0xFFFD]), [0x00, 0x00, 0x00, 0x18, 0, 0xFD, 0xFF, 0x00, 0x21, 3, 0], "no group names, revision 3");
    let rsp = read(&mut net, short, ON_OFF, &[ATTR_START_UP_ON_OFF, CLUSTER_REVISION]);
    assert_eq!(rsp, [0x03, 0x40, 0x00, T_ENUM8, START_UP_PREVIOUS, 0xFD, 0xFF, 0x00, 0x21, ON_OFF_REVISION as u8, 0], "StartUpOnOff previous out of the box (ZCL8 3.8.2.2.5), revision 2");
    let rsp = ask(&mut net, short, basic::CLUSTER, ZCL_GLOBAL, DISCOVER_COMMANDS_RECEIVED, &[0x00, 10]);
    assert_eq!(rsp[2..], [1, basic::RESET_TO_FACTORY_DEFAULTS]);
    let rsp = ask(&mut net, short, ELECTRICAL_MEASUREMENT, ZCL_GLOBAL, DISCOVER_COMMANDS_RECEIVED, &[0x00, 10]);
    assert_eq!(rsp[2..], [1], "Electrical Measurement takes no command of the plug");
    let rsp = ask(&mut net, short, ELECTRICAL_MEASUREMENT, ZCL_SPECIFIC, 0x00, &[]);
    assert_eq!(rsp, [0x18, DEFAULT_RSP, 0x00, 0x81], "UNSUP_COMMAND");
}

#[test]
fn the_stack_takes_the_power_source_of_the_plug_s_basic() {
    let (net, n, _) = joined();
    assert_eq!(net.nodes[n].stack.basic().map(|b| b.power_source), Some(basic::PowerSource::Mains));
    assert_eq!(Plug::default(), Plug::new());
}
