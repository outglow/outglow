use crate::Net;
use zigbee_bulb::{BleMode, ProductStackExt};

const ANALOG_VALUE: u16 = 0x000E;
const BINARY_INPUT: u16 = 0x000F;
const MULTISTATE_VALUE: u16 = 0x0014;
const PRESENT_VALUE: u16 = 0x0055;
const WINDOW: (u8, u16) = (8, ANALOG_VALUE);
const MODE: (u8, u16) = (9, MULTISTATE_VALUE);
const RUNNING: (u8, u16) = (10, BINARY_INPUT);
const T_U16: u8 = 0x21;
const T_SINGLE: u8 = 0x39;

fn ble_bulb() -> (Net, usize, u16) {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    (net, n, short)
}

fn read(net: &mut Net, short: u16, (ep, cluster): (u8, u16), id: u16) -> Vec<u8> {
    let i = id.to_le_bytes();
    let seq = net.coord.zcl_ep(short, ep, cluster, 0x00, 0x00, &i);
    net.run(50);
    let rsp = net.coord.last_zcl_ep(short, ep, cluster, 0x01).expect("a read attributes response");
    assert_eq!(&rsp[..5], &[0x18, seq, 0x01, i[0], i[1]], "not manufacturer-specific");
    rsp[5..].to_vec()
}

fn write(net: &mut Net, short: u16, (ep, cluster): (u8, u16), ty: u8, value: &[u8]) -> Vec<u8> {
    let mut p = PRESENT_VALUE.to_le_bytes().to_vec();
    p.push(ty);
    p.extend_from_slice(value);
    let seq = net.coord.zcl_ep(short, ep, cluster, 0x00, 0x02, &p);
    net.run(50);
    let rsp = net.coord.last_zcl_ep(short, ep, cluster, 0x04).expect("a write attributes response");
    assert_eq!(rsp[1], seq);
    rsp[3..].to_vec()
}

fn minutes(m: f32) -> [u8; 4] {
    m.to_le_bytes()
}

fn mode(m: u16) -> [u8; 2] {
    m.to_le_bytes()
}

#[test]
fn out_of_the_box_ble_runs_always_with_a_window_of_twenty_minutes() {
    let (mut net, n, short) = ble_bulb();
    assert_eq!(net.nodes[n].stack.ble_mode(), BleMode::On);
    assert_eq!(net.nodes[n].stack.ble_window_minutes(), 20);
    assert_eq!(read(&mut net, short, MODE, PRESENT_VALUE), vec![0x00, T_U16, 1, 0], "state 1, Always on");
    assert_eq!(read(&mut net, short, WINDOW, PRESENT_VALUE), [&[0x00, T_SINGLE][..], &minutes(20.0)].concat());
    assert_eq!(read(&mut net, short, RUNNING, PRESENT_VALUE), vec![0x00, 0x10, 0]);
    net.nodes[n].stack.set_ble_active(true);
    assert_eq!(read(&mut net, short, RUNNING, PRESENT_VALUE), vec![0x00, 0x10, 1]);
}

#[test]
fn the_states_of_the_mode_are_named_by_the_bulb() {
    let (mut net, _, short) = ble_bulb();
    assert_eq!(read(&mut net, short, MODE, 0x004A), vec![0x00, T_U16, 3, 0], "NumberOfStates");
    let mut texts = vec![0x00, 0x48, 0x42, 3, 0];
    for t in ["Always on", "Power-on window", "Off"] {
        assert!(t.len() <= 16, "ZCL8 3.14.11.18: at most 16 characters");
        texts.push(t.len() as u8);
        texts.extend_from_slice(t.as_bytes());
    }
    assert_eq!(read(&mut net, short, MODE, 0x000E), texts, "StateText, an array of character strings");
}

#[test]
fn the_mode_and_the_window_are_written_and_survive_a_power_cycle() {
    let (mut net, n, short) = ble_bulb();
    assert_eq!(write(&mut net, short, MODE, T_U16, &mode(3)), vec![0x00]);
    assert_eq!(net.nodes[n].stack.ble_mode(), BleMode::Off);
    assert_eq!(write(&mut net, short, WINDOW, T_SINGLE, &minutes(90.0)), vec![0x00]);
    assert_eq!(write(&mut net, short, MODE, T_U16, &mode(2)), vec![0x00]);
    net.power_cycle(n);
    assert_eq!(net.nodes[n].stack.ble_mode(), BleMode::Window);
    assert_eq!(net.nodes[n].stack.ble_window_minutes(), 90);
    net.run(1000);
    assert_eq!(read(&mut net, short, MODE, PRESENT_VALUE), vec![0x00, T_U16, 2, 0]);
    assert_eq!(read(&mut net, short, WINDOW, PRESENT_VALUE), [&[0x00, T_SINGLE][..], &minutes(90.0)].concat());
}

#[test]
fn the_window_keeps_its_value_whatever_the_mode() {
    let (mut net, _, short) = ble_bulb();
    assert_eq!(write(&mut net, short, MODE, T_U16, &mode(3)), vec![0x00]);
    assert_eq!(read(&mut net, short, WINDOW, PRESENT_VALUE), [&[0x00, T_SINGLE][..], &minutes(20.0)].concat(), "not 0 when BLE is off");
    assert_eq!(read(&mut net, short, WINDOW, 0x0051), vec![0x00, 0x10, 0], "and not out of service either");
}

#[test]
fn values_out_of_range_the_wrong_type_and_the_state_are_refused() {
    let (mut net, n, short) = ble_bulb();
    assert_eq!(write(&mut net, short, MODE, T_U16, &mode(0)), vec![0x87, 0x55, 0x00]);
    assert_eq!(write(&mut net, short, MODE, T_U16, &mode(4)), vec![0x87, 0x55, 0x00]);
    assert_eq!(write(&mut net, short, WINDOW, T_SINGLE, &minutes(0.0)), vec![0x87, 0x55, 0x00]);
    assert_eq!(write(&mut net, short, WINDOW, T_SINGLE, &minutes(1441.0)), vec![0x87, 0x55, 0x00]);
    assert_eq!(write(&mut net, short, WINDOW, T_SINGLE, &minutes(2.5)), vec![0x87, 0x55, 0x00], "whole minutes");
    assert_eq!(write(&mut net, short, WINDOW, T_SINGLE, &minutes(1440.0)), vec![0x00], "1440 minutes is the longest");
    assert_eq!(write(&mut net, short, MODE, 0x20, &[2]), vec![0x8D, 0x55, 0x00]);
    assert_eq!(write(&mut net, short, RUNNING, 0x10, &[1]), vec![0x88, 0x55, 0x00], "the state is the bulb's");
    assert_eq!(net.nodes[n].stack.ble_mode(), BleMode::On);
}

#[test]
fn a_manufacturer_specific_frame_to_an_object_is_refused() {
    let (mut net, n, short) = ble_bulb();
    let seq = net.coord.zcl_mfr_ep(short, MODE.0, MULTISTATE_VALUE, 0x00, 0x1141, 0x02, &[0x55, 0x00, T_U16, 3, 0]);
    net.run(50);
    let rsp = net.coord.last_zcl_mfr_ep(short, MODE.0, MULTISTATE_VALUE, 0x0B).unwrap();
    assert_eq!(rsp, vec![0x1C, 0x41, 0x11, seq, 0x0B, 0x02, 0x81]);
    assert_eq!(net.nodes[n].stack.ble_mode(), BleMode::On);
}

#[test]
fn leaving_the_network_brings_ble_back() {
    let (mut net, n, short) = ble_bulb();
    write(&mut net, short, MODE, T_U16, &mode(3));
    net.coord.permit_join = false;
    net.nodes[n].stack.leave();
    net.run(100);
    assert!(!net.nodes[n].stack.is_joined());
    assert_eq!(net.nodes[n].stack.ble_mode(), BleMode::On, "out of the network BLE is the way to the bulb");
    net.power_cycle(n);
    assert_eq!(net.nodes[n].stack.ble_mode(), BleMode::On, "and nothing of the setting is stored");
}

#[test]
fn reset_to_factory_defaults_brings_ble_back() {
    let (mut net, n, short) = ble_bulb();
    write(&mut net, short, WINDOW, T_SINGLE, &minutes(5.0));
    write(&mut net, short, MODE, T_U16, &mode(3));
    net.coord.zcl(short, 0x0000, 0x01, 0x00, &[]);
    net.run(50);
    assert_eq!(net.nodes[n].stack.ble_mode(), BleMode::On);
    assert_eq!(net.nodes[n].stack.ble_window_minutes(), 20);
    net.power_cycle(n);
    assert_eq!(net.nodes[n].stack.ble_mode(), BleMode::On);
    assert!(net.nodes[n].stack.is_joined(), "the attributes, not the network");
}

#[test]
fn a_damaged_settings_record_leaves_ble_on() {
    let (mut net, n, short) = ble_bulb();
    write(&mut net, short, MODE, T_U16, &mode(3));
    let id = net.nodes[n].id;
    for bad in [vec![1, 7, 20, 0], vec![1, 2, 0, 0], vec![9, 2, 20, 0], vec![1, 2]] {
        net.air.borrow_mut().ports[id].nv.insert(zigbee_bulb::RECORD.get(), bad.clone());
        net.power_cycle(n);
        assert_eq!(net.nodes[n].stack.ble_mode(), BleMode::On, "record {bad:?}");
    }
}

#[test]
fn the_settings_are_reportable_as_zcl_mandates() {
    let (mut net, _, short) = ble_bulb();
    for (ep, cluster) in [WINDOW, MODE, RUNNING] {
        for attr in [0x55u8, 0x6F] {
            let seq = net.coord.zcl_ep(short, ep, cluster, 0x00, 0x08, &[0x00, attr, 0x00]);
            net.run(50);
            let rsp = net.coord.last_zcl_ep(short, ep, cluster, 0x09).unwrap();
            assert_eq!((rsp[1], rsp[3]), (seq, 0x00), "ep {ep} attribute {attr:#04x} reportable (ZCL8 3.14): {rsp:02x?}");
        }
    }
}
