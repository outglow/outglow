use bulb_core::command::Command;
#[cfg(feature = "touchlink-target")]
use zigbee::mac::Addr;
#[cfg(any(feature = "router", feature = "touchlink-target"))]
use zigbee::mac;
use zigbee::nwk;
#[cfg(feature = "ota-client")]
use zigbee::stack::OtaState;
use zigbee::stack::State;
use zigbee_light::Identity;
#[cfg(any(feature = "router", feature = "touchlink-target"))]
use zigbee::util::Buf;

use crate::sim::leap::{under, with_deadlines_late_by, Polling};
use crate::sim::*;

#[cfg(feature = "fragmentation")]
const BASIC: u16 = 0x0000;
const IDENTIFY: u16 = 0x0003;
const GROUPS: u16 = 0x0004;
const SCENES: u16 = 0x0005;
const ON_OFF: u16 = 0x0006;
const ANALOG_INPUT: u16 = 0x000C;
const LEVEL: u16 = 0x0008;
const COLOR: u16 = 0x0300;
#[cfg(feature = "router")]
const DIAGNOSTICS: u16 = 0x0B05;
#[cfg(any(feature = "router", feature = "ota-client"))]
const MFG: u16 = 0x1141;
#[cfg(feature = "ota-client")]
const IMAGE_TYPE: u16 = 0x0390;
const SWITCH: u32 = 0x0171_2345;
#[cfg(feature = "touchlink-target")]
const INITIATOR: u64 = 0x00AA_BBCC_DDEE_FF01;

struct Outcome {
    log: Vec<(u32, usize, Vec<u8>)>,
    nv: Vec<Vec<(u8, Vec<u8>)>>,
    nv_writes: Vec<u32>,
    retained: Vec<Option<Vec<u8>>>,
    staged: Vec<(Vec<u8>, bool)>,
    commands: Vec<Vec<Command>>,
    states: Vec<String>,
}

fn outcome(net: &Net) -> Outcome {
    let air = net.air.borrow();
    let ports = || net.nodes.iter().map(|n| &air.ports[n.id]);
    let sorted = |nv: &std::collections::HashMap<u8, Vec<u8>>| {
        let mut all: Vec<(u8, Vec<u8>)> = nv.iter().map(|(k, v)| (*k, v.clone())).collect();
        all.sort();
        all
    };
    Outcome {
        log: air.log.clone(),
        nv: ports().map(|p| sorted(&p.nv)).collect(),
        nv_writes: ports().map(|p| p.nv_writes).collect(),
        retained: ports().map(|p| p.retained.clone()).collect(),
        staged: ports().map(|p| (p.staging.clone(), p.activated)).collect(),
        commands: net.nodes.iter().map(|n| n.commands.clone()).collect(),
        states: net.nodes.iter().map(|n| n.seen().state().to_string()).collect(),
    }
}

fn difference(polled: &Outcome, other: &Outcome) -> Option<String> {
    if let Some(i) = polled.log.iter().zip(other.log.iter()).position(|(a, b)| a != b) {
        let (a, b) = (&polled.log[i], &other.log[i]);
        return Some(format!("frame {i} of the air: at {} from port {} {:02x?}, not at {} from port {} {:02x?}", b.0, b.1, b.2, a.0, a.1, a.2));
    }
    let state = polled.states.iter().zip(other.states.iter()).enumerate().find_map(|(n, (a, b))| {
        let line = a.lines().zip(b.lines()).find(|(x, y)| x != y)?;
        Some(format!("the state of node {n} at the end: {:.300} not {:.300}", line.1, line.0))
    });
    let checks = [
        (polled.log.len() != other.log.len(), "the number of frames on the air"),
        (polled.nv != other.nv, "what is stored"),
        (polled.nv_writes != other.nv_writes, "the number of writes"),
        (polled.retained != other.retained, "what is kept in RAM for a restart"),
        (polled.staged != other.staged, "the image staged"),
        (polled.commands != other.commands, "the commands to the light"),
    ];
    checks.iter().find(|c| c.0).map(|c| c.1.to_string()).or(state)
}

fn every_way(script: fn() -> Net) -> (Outcome, u64) {
    let (leaping, skipped) = under(Polling::Leaping, || outcome(&script()));
    let (jumping, _) = under(Polling::Jumping, || outcome(&script()));
    assert_eq!(difference(&leaping, &jumping), None, "the clock moved straight to the next event of the coordinator or a node");
    for &mode in crate::sim::leap::millisecond_modes() {
        let (polled, _) = under(mode, || outcome(&script()));
        assert_eq!(difference(&polled, &leaping), None, "{mode:?} against polled only when the stack asks");
    }
    (leaping, skipped)
}

fn joined_as(identity: Identity) -> (Net, usize, u16) {
    let mut net = Net::new();
    net.identity = identity;
    let n = net.add_node();
    net.run(10_000);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    let short = net.nodes[n].short();
    (net, n, short)
}

fn joined() -> (Net, usize, u16) {
    joined_as(IDENTITY)
}

fn bind(net: &mut Net, n: usize, short: u16, cluster: u16) {
    let ext = net.air.borrow().ports[net.nodes[n].id].ext;
    let mut bind = ext.to_le_bytes().to_vec();
    bind.push(1);
    bind.extend_from_slice(&cluster.to_le_bytes());
    bind.push(3);
    bind.extend_from_slice(&COORD_EXT.to_le_bytes());
    bind.push(1);
    net.coord.zdo(short, 0x0021, &bind);
    net.run(300);
}

fn out_of_step(net: &mut Net, short: u16) {
    net.coord.zcl(short, ON_OFF, 0x10, 0x02, &[0x01, 0x40, 0x21, 0, 0]);
}

fn states_over(net: &mut Net, n: usize, steps: u32, ms: u32) -> Vec<State> {
    (0..steps)
        .map(|_| {
            net.run(ms);
            net.nodes[n].stack.state()
        })
        .collect()
}

fn joining_reporting_and_leaving() -> Net {
    let (mut net, n, short) = joined();
    bind(&mut net, n, short, ON_OFF);
    net.coord.zcl(short, ON_OFF, 0x01, 0x00, &[]);
    net.run(3_000);
    net.coord.zcl(short, ON_OFF, 0x01, 0x01, &[]);
    net.run(3_000);
    assert!(net.coord.last_zcl(short, ON_OFF, 0x0A).is_some(), "the change was reported");
    let ext = net.air.borrow().ports[net.nodes[n].id].ext;
    let mut leave = ext.to_le_bytes().to_vec();
    leave.push(0);
    net.coord.zdo(short, 0x0034, &leave);
    net.run(1_000);
    assert_ne!(net.nodes[n].stack.state(), State::Up);
    net.run(15_000);
    assert_eq!(net.nodes[n].stack.state(), State::Up, "and it joins again");
    net
}

#[test]
fn joining_a_report_and_leaving_are_the_same_frames_at_the_same_times_however_the_stack_is_polled() {
    let (polled, skipped) = every_way(joining_reporting_and_leaving);
    assert!(skipped > 32_000, "a joined bulb is polled for its frames and its deadlines alone: {skipped} polls left out of 32 300");
    assert!(polled.log.len() > 40);
}

fn nobody_to_join() -> Net {
    let mut net = Net::new();
    net.coord.permit_join = false;
    let n = net.add_node();
    let states = states_over(&mut net, n, 400, 100);
    assert!(states.contains(&State::Scan) && states.contains(&State::Down));
    net
}

#[test]
fn a_bulb_with_nobody_to_join_scans_and_waits_the_same_however_it_is_polled() {
    let (_, skipped) = every_way(nobody_to_join);
    assert!(skipped > 39_000, "between the channels of a scan and between the scans there is nothing to do: {skipped} polls left out of 40 000");
}

fn association_without_an_answer() -> Net {
    let mut net = Net::new();
    net.coord.ignore_associations = true;
    let n = net.add_node();
    let states = states_over(&mut net, n, 3_000, 10);
    assert!(states.contains(&State::AssocWait));
    net
}

#[test]
fn an_association_that_is_never_answered_is_waited_for_the_same_however_the_stack_is_polled() {
    every_way(association_without_an_answer);
}

fn a_key_that_never_comes() -> Net {
    let mut net = Net::new();
    net.coord.join_key = [0x55; 16];
    let n = net.add_node();
    let states = states_over(&mut net, n, 3_000, 10);
    assert!(states.contains(&State::WaitKey));
    assert!(!states.contains(&State::Up));
    net
}

#[test]
fn a_network_key_that_never_comes_is_waited_for_the_same_however_the_stack_is_polled() {
    every_way(a_key_that_never_comes);
}

#[cfg(feature = "parent")]
fn a_parent_with_children() -> Net {
    let (mut net, n, short) = joined();
    net.coord.permit(254);
    net.run(600);
    let mut sleepy = Zed::new(&net.air, true);
    net.link(0, sleepy.id, 0);
    assert!(sleepy.join(&mut net, short));
    net.run(200);
    let mut awake = Zed::new(&net.air, false);
    net.link(0, awake.id, 0);
    assert!(awake.join(&mut net, short));
    net.run(5_000);
    assert_eq!(net.nodes[n].stack.child_count(), 2);
    net.coord.zcl(sleepy.short, ON_OFF, 0x01, 0x00, &[]);
    net.run(3_000);
    sleepy.poll(&mut net, 50);
    net.coord.zcl(sleepy.short, ON_OFF, 0x01, 0x01, &[]);
    net.run(12_000);
    net.power_cycle(n);
    net.run(30_000);
    assert_eq!(net.nodes[n].stack.child_count(), 2);
    net
}

#[cfg(feature = "parent")]
#[test]
fn a_parent_keeps_frames_for_its_children_and_announces_them_the_same_however_it_is_polled() {
    every_way(a_parent_with_children);
}

#[cfg(feature = "parent")]
fn a_parent_without_a_trust_center() -> Net {
    let mut net = Net::new();
    net.coord.join_key = DISTRIBUTED_LINK_KEY;
    net.coord.tc_ext = u64::MAX;
    let n = net.add_node();
    net.run(12_000);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    let short = net.nodes[n].short();
    net.coord.permit(254);
    net.run(600);
    let mut child = Zed::new(&net.air, false);
    net.link(0, child.id, 0);
    assert!(child.join(&mut net, short), "the parent itself sends the network key");
    net.run(5_000);
    assert_eq!(net.nodes[n].stack.child_count(), 1);
    net
}

#[cfg(feature = "parent")]
#[test]
fn a_parent_without_a_trust_center_sends_the_key_at_the_same_time_however_it_is_polled() {
    every_way(a_parent_without_a_trust_center);
}

#[cfg(feature = "ota-client")]
fn an_update_over_the_air() -> Net {
    let (mut net, n, short) = joined();
    let image = make_image(3_000, 7);
    net.coord.ota_file = Some(OtaFile { manufacturer: MFG, image_type: IMAGE_TYPE, version: 0x0002_0000, data: make_ota_file(&image, MFG, IMAGE_TYPE, 0x0002_0000, 0, false) });
    net.coord.ota_drop_blocks = 2;
    net.coord.ota_notify(short);
    net.run(1_500);
    assert_eq!(net.nodes[n].stack.ota_state(), OtaState::Downloading);
    net.run(60_000);
    assert!(net.air.borrow().ports[net.nodes[n].id].activated);
    net.run(5_000);
    net
}

#[cfg(feature = "ota-client")]
#[test]
fn an_update_is_downloaded_block_by_block_at_the_same_times_however_the_stack_is_polled() {
    every_way(an_update_over_the_air);
}

#[cfg(feature = "fragmentation")]
fn long_frames_in_fragments() -> Net {
    let (mut net, _, short) = joined();
    let request: Vec<u8> = (0..60u16).flat_map(|i| (0x1000 + i).to_le_bytes()).collect();
    let acks = net.coord.fragment_acks;
    net.coord.zcl_fragmented(short, BASIC, 0x00, 0x00, &request, 50);
    net.run(3_000);
    assert!(net.coord.fragment_acks > acks);
    net.coord.drop_fragments = 100;
    net.coord.zcl_fragmented(short, BASIC, 0x00, 0x00, &request, 50);
    net.run(12_000);
    net.coord.drop_fragments = 0;
    net.coord.zcl_fragmented(short, BASIC, 0x00, 0x00, &request[..100], 50);
    net.run(200);
    net.coord.zcl_fragmented(short, BASIC, 0x00, 0x00, &request[..70], 50);
    net.run(9_000);
    net
}

#[cfg(feature = "fragmentation")]
#[test]
fn fragments_are_sent_again_and_given_up_at_the_same_times_however_the_stack_is_polled() {
    every_way(long_frames_in_fragments);
}

fn green_power_commissioning() -> Net {
    let (mut net, _, short) = joined();
    let mut commissioning = vec![0x02, 0x81, 0xB2];
    commissioning.extend_from_slice(&[0xC0, 0xC1, 0xC2, 0xC3, 0xC4, 0xC5, 0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xCB, 0xCC, 0xCD, 0xCE, 0xCF]);
    commissioning.extend_from_slice(&1u32.to_le_bytes());
    let mut gpd = Gpd::new(&net.air, SWITCH, None);
    net.coord.gp_commissioning_mode(true, true);
    net.run(100);
    gpd.send(0xE0, &commissioning);
    net.run(300);
    net.coord.gp_response(short, 11, SWITCH, 0xF0, &[0x00]);
    net.run(7_000);
    net.coord.gp_pairing(SWITCH, true, 2, 0x4321, 0, None, 0);
    net.run(500);
    net.coord.gp_commissioning_mode(false, false);
    net.run(500);
    gpd.send(0x22, &[]);
    net.run(3_000);
    gpd.send(0x22, &[]);
    net.run(3_000);
    net.coord.gp_commissioning_mode(true, false);
    net.run(185_000);
    net
}

#[test]
fn a_green_power_proxy_forwards_and_ends_commissioning_the_same_however_it_is_polled() {
    every_way(green_power_commissioning);
}

#[cfg(feature = "touchlink-target")]
fn touchlink_scan(net: &mut Net, port: usize, seq: u8, channels: &[u8]) {
    let mut f = Buf::new();
    mac::Header {
        frame_type: mac::FRAME_DATA,
        security: false,
        pending: false,
        ack_request: false,
        seq,
        dst_pan: 0xFFFF,
        dst: Addr::Short(0xFFFF),
        src_pan: 0x1234,
        src: Addr::Ext(INITIATOR),
    }
    .write(&mut f);
    f.u16(0x000B);
    f.u8(0x0B);
    f.u16(0x1000);
    f.u16(0xC05E);
    f.bytes(&[0x11, seq, 0x00, 0x78, 0x56, 0x34, seq, 0x05, 0x12]);
    for channel in channels {
        net.air.borrow_mut().ports[port].channel = *channel;
        net.air.borrow_mut().transmit(port, f.as_slice());
        net.run(40);
    }
}

#[cfg(feature = "touchlink-target")]
fn a_touchlink_scan() -> Net {
    let mut net = Net::new();
    net.coord.permit_join = false;
    net.add_node();
    net.run(500);
    let port = net.air.borrow_mut().add_port(INITIATOR);
    for (wait, seq) in [(0, 1u8), (9_000, 2)] {
        net.run(wait);
        touchlink_scan(&mut net, port, seq, &[11, 15, 20, 25]);
    }
    assert!(!net.air.borrow().ports[port].queue.is_empty(), "the scan was answered");
    net.run(12_000);
    net
}

#[cfg(feature = "touchlink-target")]
fn a_touchlink_scan_of_a_joined_bulb() -> Net {
    let (mut net, _, _) = joined();
    let port = net.air.borrow_mut().add_port(INITIATOR);
    net.run(13);
    touchlink_scan(&mut net, port, 1, &[11]);
    assert!(!net.air.borrow().ports[port].queue.is_empty(), "the scan was answered");
    net.run(12_000);
    net
}

#[cfg(feature = "touchlink-target")]
#[test]
fn a_touchlink_transaction_with_a_joined_bulb_ends_at_the_same_time_however_it_is_polled() {
    every_way(a_touchlink_scan_of_a_joined_bulb);
}

#[cfg(feature = "touchlink-target")]
#[test]
fn a_touchlink_transaction_holds_the_scan_and_ends_the_same_however_the_stack_is_polled() {
    every_way(a_touchlink_scan);
}

fn a_light_in_use() -> Net {
    let (mut net, n, short) = joined_as(IDENTITY_TW);
    for cluster in [ON_OFF, LEVEL, COLOR] {
        bind(&mut net, n, short, cluster);
    }
    net.coord.zcl(short, LEVEL, 0x00, 0x06, &[0x00, 0x00, 0x00, 0x20, 1, 0, 4, 0, 1]);
    net.run(200);
    net.coord.zcl(short, ON_OFF, 0x01, 0x01, &[]);
    net.run(500);
    net.coord.zcl(short, LEVEL, 0x01, 0x04, &[40, 20, 0]);
    net.run(700);
    net.coord.zcl(short, COLOR, 0x01, 0x0A, &[0x2C, 0x01, 30, 0]);
    net.run(1_200);
    net.coord.zcl(short, IDENTIFY, 0x01, 0x00, &[3, 0]);
    net.run(4_037);
    net.coord.zcl_ep(short, 2, ANALOG_INPUT, 0x00, 0x06, &[0x00, 0x6F, 0x00, 0x18, 1, 0, 2, 0]);
    net.run(300);
    net.coord.zcl(short, ON_OFF, 0x01, 0x42, &[0x00, 30, 0, 50, 0]);
    net.run(9_000);
    net.coord.zcl(short, GROUPS, 0x01, 0x00, &[0x34, 0x12, 0]);
    net.run(300);
    net.coord.zcl(short, SCENES, 0x01, 0x04, &[0x34, 0x12, 3]);
    net.run(300);
    net.coord.zcl(short, LEVEL, 0x01, 0x04, &[200, 50, 0]);
    net.run(2_000);
    net.coord.zcl(short, LEVEL, 0x01, 0x03, &[]);
    net.run(1_000);
    net.coord.zcl(short, LEVEL, 0x01, 0x04, &[0, 15, 0]);
    net.run(2_000);
    let stored = net.air.borrow().ports[net.nodes[n].id].nv_writes;
    assert!(net.nodes[n].stack.set_level_options(0x01));
    assert!(net.nodes[n].stack.wants_poll(), "an option set by the application waits to be stored");
    net.run(30_000);
    assert!(net.air.borrow().ports[net.nodes[n].id].nv_writes > stored);
    assert!(net.nodes[n].commands.len() > 6);
    net
}

#[test]
fn transitions_identify_timed_off_scenes_and_reports_are_the_same_however_the_stack_is_polled() {
    every_way(a_light_in_use);
}

#[cfg(feature = "router")]
fn a_network_that_falls_silent() -> Net {
    let (mut net, n, short) = joined();
    net.coord.permit_join = false;
    net.coord.nwk_command(short, 1, &[nwk::CMD_LEAVE, 0x60]);
    net.run(12_000);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    assert!(!net.coord.rejoins.is_empty());
    net.coord.ignore_rejoin = true;
    net.coord.nwk_command(short, 1, &[nwk::CMD_LEAVE, 0x60]);
    net.run(8_000);
    net.coord.ignore_rejoin = false;
    assert_eq!(net.nodes[n].stack.state(), State::Up, "a rejoin nobody answers leaves it where it was");
    let (coordinator, port) = (net.coord.id, net.nodes[n].id);
    net.link(coordinator, port, 0);
    let states = states_over(&mut net, n, 200, 1_000);
    assert!(states.contains(&State::Scan), "after three minutes of silence it looks for its network");
    net.link(coordinator, port, 255);
    net.run(20_000);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    net
}

#[cfg(feature = "router")]
#[test]
fn a_rejoin_and_the_search_after_three_silent_minutes_are_the_same_however_the_stack_is_polled() {
    every_way(a_network_that_falls_silent);
}

fn a_network_that_moves() -> Net {
    let (mut net, n, short) = joined();
    let mut channel = (1u32 << 20).to_le_bytes().to_vec();
    channel.extend_from_slice(&[0xFE, 1]);
    net.coord.zdo(short, 0x0038, &channel);
    net.run(10_000);
    assert_eq!(net.nodes[n].stack.channel(), 20);
    let coordinator = net.coord.id;
    net.air.borrow_mut().ports[coordinator].channel = 20;
    let mut pan = vec![nwk::CMD_NETWORK_UPDATE, 0x01];
    pan.extend_from_slice(&EXT_PAN.to_le_bytes());
    pan.push(7);
    pan.extend_from_slice(&0x2B3Cu16.to_le_bytes());
    net.coord.nwk_command(short, 30, &pan);
    net.run(9_500);
    assert_eq!(net.nodes[n].stack.pan_id(), 0x2B3C);
    net.coord.set_pan(0x2B3C);
    net.coord.zcl(short, ON_OFF, 0x01, 0x02, &[]);
    net.run(3_000);
    assert_eq!(net.nodes[n].commands.len(), 1);
    net
}

#[test]
fn a_change_of_channel_and_of_pan_identifier_is_made_at_the_same_time_however_the_stack_is_polled() {
    every_way(a_network_that_moves);
}

#[cfg(feature = "router")]
fn conflicts_of_addresses_and_networks() -> Net {
    let (mut net, n, short) = joined();
    let stranger = net.air.borrow_mut().add_port(0x00AA_0000_0000_0001);
    let mut beacon = Buf::new();
    mac::Beacon {
        pan: PAN,
        short: 0x0000,
        permit_join: false,
        pan_coordinator: true,
        stack_profile: 2,
        protocol_version: 2,
        router_capacity: true,
        end_device_capacity: true,
        depth: 0,
        ext_pan: 0x1122_3344_5566_7788,
        update_id: 0,
    }
    .write(7, &mut beacon);
    net.air.borrow_mut().transmit(stranger, beacon.as_slice());
    net.run(500);
    assert!(net.coord.nwk_cmd_rx.iter().any(|(src, p)| *src == short && p.first() == Some(&nwk::CMD_NETWORK_REPORT)), "the other network is reported");
    let announce = |z: &mut Zed| {
        let mut aps = vec![0x08, 0x00, 0x13, 0x00, 0x00, 0x00, 0x00, 0x31, 0x32];
        aps.extend_from_slice(&z.short.to_le_bytes());
        aps.extend_from_slice(&z.ext.to_le_bytes());
        aps.push(0x8C);
        let h = z.header(nwk::FRAME_DATA, 0xFFFD);
        z.mac_send(0xFFFF, h, &aps);
    };
    let mut first = Zed::router(&net.air, 0x2B02, short);
    let mut second = Zed::router(&net.air, 0x3C03, short);
    announce(&mut first);
    announce(&mut second);
    net.run(2_000);
    second.short = first.short;
    announce(&mut second);
    net.run(2_000);
    let reported = net.nwk_sent_by(net.nodes[n].id, 0).iter().any(|(_, h, p)| h.frame_type == nwk::FRAME_CMD && p[..2] == [nwk::CMD_NETWORK_STATUS, nwk::STATUS_ADDRESS_CONFLICT]);
    assert!(reported, "the address used twice is reported");
    net.run(70_000);
    net
}

#[cfg(feature = "router")]
#[test]
fn conflicts_are_reported_and_forgotten_at_the_same_times_however_the_stack_is_polled() {
    every_way(conflicts_of_addresses_and_networks);
}

fn frames_under_an_unknown_key() -> Net {
    let (mut net, _, short) = joined();
    net.coord.zcl(short, ON_OFF, 0x00, 0x00, &[0x00, 0x00]);
    net.run(500);
    net.coord.key = [0x6A; 16];
    net.coord.key_seq = 7;
    for _ in 0..6 {
        net.coord.zcl(short, ON_OFF, 0x00, 0x00, &[0x00, 0x00]);
        net.run(100);
    }
    net.run(45_000);
    assert!(!net.coord.rejoins.is_empty(), "thirty seconds after the last frame it could read it asks the Trust Center");
    net
}

#[test]
fn a_rejoin_after_frames_under_an_unknown_key_comes_at_the_same_time_however_the_stack_is_polled() {
    every_way(frames_under_an_unknown_key);
}

fn a_link_key_nobody_gives() -> Net {
    let mut net = Net::new();
    net.coord.mute_key_exchange = true;
    let n = net.add_node();
    let states = states_over(&mut net, n, 300, 10);
    assert_eq!(states.last(), Some(&State::Up));
    net.run(7);
    let short = net.nodes[n].short();
    out_of_step(&mut net, short);
    net.coord.permit_join = false;
    net.run(25_000);
    assert_ne!(net.nodes[n].stack.state(), State::Up, "three requests without an answer and it leaves");
    net
}

#[test]
fn a_link_key_is_asked_for_again_and_given_up_at_the_same_times_however_the_stack_is_polled() {
    every_way(a_link_key_nobody_gives);
}

#[cfg(feature = "router")]
fn ticks_out_of_step() -> Net {
    let (mut net, n, short) = joined();
    net.power_cycle(n);
    net.run(5_037);
    out_of_step(&mut net, short);
    net.run(100_011);
    net.coord.zcl_mfr(short, DIAGNOSTICS, 0x00, MFG, 0x00, &[0x00, 0x60]);
    net.run(70_000);
    let (coordinator, port) = (net.coord.id, net.nodes[n].id);
    net.link(coordinator, port, 0);
    let states = states_over(&mut net, n, 190, 1_000);
    assert!(states.contains(&State::Scan));
    net.link(coordinator, port, 255);
    net.run(150_000);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    net
}

#[cfg(feature = "router")]
#[test]
fn the_ticks_of_a_bulb_that_have_drifted_apart_each_come_at_the_same_time_however_it_is_polled() {
    every_way(ticks_out_of_step);
}

#[cfg(feature = "parent")]
fn a_mesh_of_three() -> Net {
    let mut net = Net::new();
    let a = net.add_node();
    net.run(10_000);
    let b = net.add_node();
    let c = net.add_node();
    let (pb, pc) = (net.nodes[b].id, net.nodes[c].id);
    net.link(0, pc, 0);
    net.link(pb, pc, 180);
    net.run(30_000);
    assert!([a, b, c].iter().all(|n| net.nodes[*n].stack.state() == State::Up));
    let far = net.nodes[c].short();
    net.coord.zcl(far, ON_OFF, 0x01, 0x01, &[]);
    net.run(8_000);
    net.set_power(c, false);
    net.coord.zcl(far, ON_OFF, 0x01, 0x00, &[]);
    net.run(20_000);
    net.set_power(c, true);
    net.power_cycle(c);
    net.coord.zcl(0xFFFD, ON_OFF, 0x01, 0x02, &[]);
    net.run(20_000);
    net.coord.many_to_one_route_request(false);
    net.run(20_000);
    net
}

#[cfg(feature = "parent")]
#[test]
fn routes_held_frames_and_rebroadcasts_of_a_mesh_are_the_same_however_the_stacks_are_polled() {
    every_way(a_mesh_of_three);
}

fn half_an_hour_of_nothing() -> Net {
    let mut net = Net::new();
    net.run(7);
    let n = net.add_node();
    net.run(10_000);
    let short = net.nodes[n].short();
    net.run(37);
    out_of_step(&mut net, short);
    let port = net.nodes[n].id;
    net.air.borrow_mut().ports[port].noise = None;
    net.run(67_000);
    net.air.borrow_mut().ports[port].noise = Some(-97);
    net.run(1_833_000);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    #[cfg(feature = "diagnostics")]
    assert!(net.air.borrow().ports[net.nodes[n].id].nv.contains_key(&(zigbee::hal::NvItem::Diagnostics as u8)), "the snapshot of the diagnostics after half an hour");
    net
}

#[test]
fn half_an_hour_of_an_idle_bulb_is_the_same_however_it_is_polled_and_all_but_one_poll_in_eight_hundred_is_left_out() {
    let (_, skipped) = every_way(half_an_hour_of_nothing);
    assert!(skipped > 1_907_000 && skipped < 1_910_000, "{skipped} polls left out of 1 910 000");
}

fn a_minute_joined() -> Net {
    let (mut net, _, _) = joined();
    net.run(50_000);
    net
}

#[test]
fn a_deadline_told_too_late_is_caught_by_the_watch_and_moves_frames_on_the_air() {
    let (polled, _) = under(Polling::Every, || outcome(&a_minute_joined()));
    for late in [1, 150] {
        let watched = std::panic::catch_unwind(|| with_deadlines_late_by(late, || under(Polling::Watched, || outcome(&a_minute_joined()))));
        let message = watched.err().and_then(|e| e.downcast::<String>().ok()).expect("the watch stops a stack whose deadline comes late");
        assert!(message.contains("before the deadline") || message.contains("the deadline moved"), "{message}");
    }
    let (leaping, skipped) = with_deadlines_late_by(150, || under(Polling::Leaping, || outcome(&a_minute_joined())));
    assert!(skipped > 0);
    assert!(difference(&polled, &leaping).is_some_and(|d| d.starts_with("frame ")), "frames leave late when the deadline is late");
}

fn commanded(net: &mut Net, n: usize, c: Command) -> u32 {
    let before = net.nodes[n].commands.len();
    for _ in 0..10_000 {
        net.run(1);
        if net.nodes[n].commands[before..].contains(&c) {
            return net.now();
        }
    }
    panic!("no {c:?} within ten seconds");
}

fn counts(net: &mut Net, n: usize) -> (u16, u16) {
    let s = net.nodes[n].stack.light_settings();
    (s.on_time, s.off_wait_time)
}

fn a_timed_off_and_its_guard() -> Net {
    let (mut net, n, short) = joined();
    net.coord.zcl(short, ON_OFF, 0x01, 0x42, &[0x00, 50, 0, 40, 0]);
    let on = commanded(&mut net, n, Command::On);
    net.run(1_050);
    net.coord.zcl(short, IDENTIFY, 0x01, 0x01, &[]);
    net.run(1_450);
    assert_eq!(counts(&mut net, n), (25, 40), "half the on time is left, a command in between keeps its tenths, and the off wait waits for the light to go off");
    net.run(2_499);
    assert_eq!(counts(&mut net, n), (1, 40));
    let off = commanded(&mut net, n, Command::Off);
    assert_eq!(off.wrapping_sub(on), 5_000, "off after 50 tenths to the millisecond");
    assert_eq!(counts(&mut net, n), (0, 0), "the end of the on time ends the off wait");
    net.coord.zcl(short, ON_OFF, 0x01, 0x42, &[0x00, 50, 0, 40, 0]);
    let on = commanded(&mut net, n, Command::On);
    net.run(1_234);
    net.coord.zcl(short, ON_OFF, 0x01, 0x00, &[]);
    let off = commanded(&mut net, n, Command::Off);
    assert_eq!(counts(&mut net, n), (0, 40));
    net.run(2_000);
    assert_eq!(counts(&mut net, n).1, 40 - (off.wrapping_sub(on) % 100 + 2_000) as u16 / 100, "the off wait counts in the tenths of the command");
    net.nodes[n].on = true;
    net.nodes[n].report();
    assert_eq!(counts(&mut net, n).1, 40 - (off.wrapping_sub(on) % 100 + 2_000) as u16 / 100, "a light switched on by itself stops the off wait where it was");
    net.nodes[n].on = false;
    net.nodes[n].report();
    let before = net.nodes[n].commands.len();
    net.coord.zcl(short, ON_OFF, 0x01, 0x42, &[0x00, 50, 0, 40, 0]);
    net.run(500);
    assert!(!net.nodes[n].commands[before..].contains(&Command::On), "the guard holds the light off");
    net.run(2_000);
    assert_eq!(counts(&mut net, n), (0, 0));
    net.coord.zcl(short, ON_OFF, 0x01, 0x42, &[0x00, 50, 0, 40, 0]);
    commanded(&mut net, n, Command::On);
    net
}

#[test]
fn a_timed_off_turns_off_on_the_tenth_and_its_guard_ends_the_same_however_the_stack_is_polled() {
    every_way(a_timed_off_and_its_guard);
}

fn reported_at(net: &mut Net, short: u16, cluster: u16) -> u32 {
    let count = |net: &Net| net.coord.zcl_rx.iter().filter(|(s, c, f)| *s == short && *c == cluster && f[2] == 0x0A).count();
    let before = count(net);
    for _ in 0..3_700_000 {
        net.run(1);
        if count(net) > before {
            return net.now();
        }
    }
    panic!("no report of {cluster:#06x} within an hour");
}

fn a_report_at_its_minimum_and_maximum_interval() -> Net {
    let (mut net, n, short) = joined();
    bind(&mut net, n, short, LEVEL);
    net.coord.zcl(short, LEVEL, 0x00, 0x06, &[0x00, 0x00, 0x00, 0x20, 1, 0, 60, 0, 1]);
    net.run(300);
    net.coord.zcl(short, LEVEL, 0x01, 0x00, &[100, 0, 0]);
    let first = reported_at(&mut net, short, LEVEL);
    net.run(200);
    net.coord.zcl(short, LEVEL, 0x01, 0x00, &[120, 0, 0]);
    let second = reported_at(&mut net, short, LEVEL);
    assert_eq!(second.wrapping_sub(first), 1_000, "a change 200 ms after a report is reported when the minimum interval is over");
    let third = reported_at(&mut net, short, LEVEL);
    assert_eq!(third.wrapping_sub(second), 60_000, "and without one the maximum interval after the last");
    net
}

#[test]
fn a_report_waits_for_its_minimum_interval_and_comes_at_its_maximum_however_the_stack_is_polled() {
    let (_, skipped) = every_way(a_report_at_its_minimum_and_maximum_interval);
    assert!(skipped > 70_000, "{skipped} polls left out of the 73 seconds of the run");
}

#[cfg(feature = "ota-client")]
#[cfg(feature = "diagnostics")]
fn a_bulb_asked_for_no_copy_of_its_diagnostics_and_no_noise() -> Net {
    let mut net = Net::new();
    let n = net.add_node();
    let id = net.nodes[n].id;
    let mut air = net.air.borrow_mut();
    (air.ports[id].retain_every, air.ports[id].measures_noise, air.ports[id].noise) = (None, false, None);
    drop(air);
    net.run(10_000);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    net.run(600_000);
    assert_eq!(net.air.borrow().ports[id].retains, 0, "ten minutes joined and not one copy in RAM");
    net.nodes[n].stack.keep_for_restart();
    assert_eq!(net.air.borrow().ports[id].retains, 1, "a copy before a restart the device makes");
    assert_eq!(net.air.borrow().ports[id].retained.as_ref().map(Vec::len), Some(zigbee::stack::RETAIN_MAX));
    let short = net.nodes[n].short();
    let image = make_image(3_000, 7);
    net.coord.ota_file = Some(OtaFile { manufacturer: MFG, image_type: IMAGE_TYPE, version: 0x0002_0000, data: make_ota_file(&image, MFG, IMAGE_TYPE, 0x0002_0000, 0, false) });
    net.coord.ota_notify(short);
    net.run(60_000);
    assert!(net.air.borrow().ports[id].activated);
    assert_eq!(net.air.borrow().ports[id].retains, 2, "and one before the new image starts");
    net
}

#[cfg(feature = "ota-client")]
#[cfg(feature = "diagnostics")]
#[test]
fn a_hal_without_a_period_gets_a_copy_of_the_diagnostics_only_before_a_restart_however_the_stack_is_polled() {
    every_way(a_bulb_asked_for_no_copy_of_its_diagnostics_and_no_noise);
}

#[cfg(feature = "diagnostics")]
#[test]
fn a_hal_that_asks_for_a_copy_every_quarter_second_gets_one_every_quarter_second() {
    let mut net = Net::new();
    let n = net.join_node();
    let id = net.nodes[n].id;
    net.run(1_000);
    let ram = |net: &Net| net.air.borrow().ports[id].retains;
    assert!(ram(&net) > 0, "the simulated bulb is copied every second, as the firmware asks");
    net.air.borrow_mut().ports[id].retain_every = Some(250);
    let before = ram(&net);
    net.run(10_000);
    assert!((40..=41).contains(&(ram(&net) - before)), "{} copies in ten seconds", ram(&net) - before);
    let now = net.now();
    assert!(net.nodes[n].stack.next_deadline(now).is_some_and(|at| at.wrapping_sub(now) <= 250));
}

#[cfg(feature = "diagnostics")]
fn idle_with_noise(measures: bool) -> u64 {
    let (_, skipped) = under(Polling::Leaping, || {
        let mut net = Net::new();
        let n = net.add_node();
        let id = net.nodes[n].id;
        let mut air = net.air.borrow_mut();
        (air.ports[id].measures_noise, air.ports[id].noise, air.ports[id].retain_every) = (measures, None, None);
        drop(air);
        net.run(10_000);
        assert_eq!(net.nodes[n].stack.state(), State::Up);
        net.run(120_000);
    });
    skipped
}

#[cfg(feature = "diagnostics")]
#[test]
fn a_hal_that_cannot_measure_the_noise_is_not_woken_to_try_again_every_second() {
    let (busy, none) = (idle_with_noise(true), idle_with_noise(false));
    assert!(none > busy + 60, "{busy} polls left out with a measurement that fails, {none} without any");
}

#[cfg(feature = "router")]
fn wakes_in(net: &mut Net, n: usize, ms: u32) -> Vec<u32> {
    let end = net.now().wrapping_add(ms);
    let mut wakes = vec![];
    while (end.wrapping_sub(net.now()) as i32) > 0 {
        let now = net.now();
        let gap = net.nodes[n].stack.next_deadline(now).map_or(ms, |at| at.wrapping_sub(now));
        wakes.push(gap);
        net.run(gap.clamp(1, end.wrapping_sub(net.now())));
    }
    wakes
}

#[cfg(feature = "router")]
#[test]
fn an_idle_joined_bulb_without_a_copy_in_ram_or_a_noise_floor_wakes_only_for_its_link_status_and_the_ageing_of_its_neighbours() {
    let mut net = Net::new();
    let n = net.add_node();
    let id = net.nodes[n].id;
    let mut air = net.air.borrow_mut();
    (air.ports[id].retain_every, air.ports[id].measures_noise) = (None, false);
    drop(air);
    net.run(10_000);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    net.run(30_000);
    let wakes = wakes_in(&mut net, n, 600_000);
    assert!(wakes.len() <= 2 * 600 / 14 + 4, "{} wakes in ten minutes, two timers of 14 to 15 s: {wakes:?}", wakes.len());
    assert!(wakes.iter().filter(|gap| **gap >= 5_000).count() * 2 >= wakes.len(), "most of them seconds apart: {wakes:?}");
}


fn joining_reporting_and_leaving_from(start: u32) -> Vec<(u32, usize, Vec<u8>)> {
    let mut net = Net::starting_at(start);
    let n = net.add_node();
    net.run(10_000);
    assert_eq!(net.nodes[n].stack.state(), State::Up, "joined from {start}");
    let short = net.nodes[n].short();
    bind(&mut net, n, short, ON_OFF);
    net.coord.zcl(short, ON_OFF, 0x01, 0x00, &[]);
    net.run(3_000);
    net.coord.zcl(short, ON_OFF, 0x01, 0x01, &[]);
    net.run(40_000);
    assert!(net.coord.last_zcl(short, ON_OFF, 0x0A).is_some(), "the change was reported from {start}");
    let log = net.air.borrow().log.iter().map(|(t, port, frame)| (t.wrapping_sub(start), *port, frame.clone())).collect();
    log
}

#[test]
fn a_bulb_whose_clock_wraps_five_seconds_after_its_start_joins_reports_and_asks_for_updates_as_one_that_starts_at_a_second() {
    let (from_one_second, before_the_wrap) = (joining_reporting_and_leaving_from(1_000), joining_reporting_and_leaving_from(u32::MAX - 5_000));
    let first = from_one_second.iter().zip(before_the_wrap.iter()).position(|(a, b)| a != b);
    assert_eq!(first, None, "the first frame that differs: {:?}", first.map(|i| (&from_one_second[i], &before_the_wrap[i])));
    assert_eq!(from_one_second.len(), before_the_wrap.len());
}

#[cfg(feature = "sleepy")]
fn a_sleeper_under_the_scripted_parent() -> Net {
    use zigbee::stack::{EndDeviceTimeout, PollRate};
    let mut net = Net::new();
    let p = net.add_parent(0x0000);
    net.parents[p].parent_info = Some(crate::sim::parent::KEEPALIVE_TIMEOUT_REQUEST);
    let n = net.add_end_device(zigbee::mac::Role::EndDevice { rx_on_when_idle: false });
    net.nodes[n].stack.set_poll(PollRate { long_ms: 10_000, short_ms: 500 });
    net.nodes[n].stack.set_end_device_timeout(EndDeviceTimeout::Minutes2);
    let (id, pid) = (net.nodes[n].id, net.parents[p].id);
    net.link(id, pid, 255);
    net.run(60_000);
    let short = net.nodes[n].short();
    for on in [0x01, 0x00, 0x01] {
        net.parents[p].zcl(short, 0x0006, 0x01, on, &[]);
        net.run(23_000);
    }
    net.air.borrow_mut().ports[id].powered = false;
    net.parents[p].zcl(short, 0x0006, 0x01, 0x00, &[]);
    net.run(200_000);
    assert!(!net.parents[p].forgotten.is_empty() && !net.parents[p].expired.is_empty(), "aged out, its frame expired");
    net.air.borrow_mut().ports[id].powered = true;
    net.run(300_000);
    assert_eq!(net.nodes[n].stack.state(), zigbee::stack::State::Up);
    assert!(net.parents[p].child_by_ext(net.air.borrow().ports[id].ext).is_some(), "taken back");
    net
}

#[cfg(feature = "sleepy")]
#[test]
fn a_sleeping_end_device_under_the_scripted_parent_holding_aging_and_taking_it_back_is_the_same_however_it_is_polled() {
    let (out, _) = every_way(a_sleeper_under_the_scripted_parent);
    assert!(out.commands[0].len() >= 3, "the toggles reached the light: {:?}", out.commands[0]);
}
