use crate::*;
use zigbee_examples::plug::*;

const IDENTIFY_CMD: u8 = 0x00;
const UNSUP_COMMAND: u8 = 0x81;
const SUCCESS: u8 = 0x00;
const GROUP: u16 = 0x4242;
const ON_WITH_TIMED_OFF: u8 = 0x42;

fn relay(net: &Net, n: usize) -> bool {
    net.nodes[n].stack.app().relay()
}

fn command(net: &mut Net, short: u16, cluster: u16, cmd: u8, payload: &[u8]) -> Vec<u8> {
    ask(net, short, cluster, ZCL_SPECIFIC, cmd, payload)
}

#[test]
fn on_off_and_toggle_drive_the_relay_and_are_answered() {
    let (mut net, n, short) = joined();
    assert!(!relay(&net, n), "off out of the box");
    assert_eq!(command(&mut net, short, ON_OFF, ON, &[]), [0x18, DEFAULT_RSP, ON, SUCCESS]);
    assert!(relay(&net, n));
    assert_eq!(read(&mut net, short, ON_OFF, &[ATTR_ON_OFF]), [0x00, 0x00, 0x00, 0x10, 1]);
    command(&mut net, short, ON_OFF, TOGGLE, &[]);
    assert!(!relay(&net, n));
    command(&mut net, short, ON_OFF, TOGGLE, &[]);
    assert!(relay(&net, n));
    command(&mut net, short, ON_OFF, OFF, &[]);
    assert!(!relay(&net, n));
    assert_eq!(command(&mut net, short, ON_OFF, ON_WITH_TIMED_OFF, &[0, 10, 0, 0, 0]), [0x18, DEFAULT_RSP, ON_WITH_TIMED_OFF, UNSUP_COMMAND], "the plug has no timed on (ZCL8 3.8.2.3: optional)");
    assert!(!relay(&net, n));
}

#[test]
fn a_change_of_the_relay_is_reported_at_once_and_the_power_after_its_minimum_interval() {
    let (mut net, n, short) = joined();
    measure(&mut net, n, KETTLE);
    assert_eq!(bind(&mut net, n, ON_OFF), SUCCESS);
    assert_eq!(bind(&mut net, n, ELECTRICAL_MEASUREMENT), SUCCESS);
    net.run(3_000);
    let since = net.coord.zcl_rx.len();
    net.coord.zcl(short, ON_OFF, ZCL_SPECIFIC | 0x10, ON, &[]);
    net.run(200);
    assert_eq!(reports(&net, short, ON_OFF, since), [vec![0x00, 0x00, 0x10, 1]], "OnOff, its minimum interval 0");
    assert_eq!(power_reports(&net, short, since), [vec![0x0B, 0x05, 0x29, 0x20, 0x4E]], "ActivePower 2000.0 W, its minimum interval long past");
    let since = net.coord.zcl_rx.len();
    measure(&mut net, n, Reading { deciwatts: 15_000, ..KETTLE });
    net.run(200);
    measure(&mut net, n, Reading { deciwatts: 12_000, ..KETTLE });
    net.run(200);
    assert!(power_reports(&net, short, since).is_empty(), "within the minimum interval of 1 s after the last report");
    net.run(1_000);
    assert_eq!(power_reports(&net, short, since), [vec![0x0B, 0x05, 0x29, 0xE0, 0x2E]], "one report at its end, of the value then: 1200.0 W (ZCL8 2.5.11.2.3)");
    let since = net.coord.zcl_rx.len();
    measure(&mut net, n, Reading { deciwatts: 12_005, ..KETTLE });
    net.run(2_000);
    assert!(power_reports(&net, short, since).is_empty(), "half a watt is below the reportable change of 1 W");
    let since = net.coord.zcl_rx.len();
    net.nodes[n].stack.with_app(|plug, cx| plug.switch(cx, false));
    net.run(2_000);
    assert_eq!(reports(&net, short, ON_OFF, since), [vec![0x00, 0x00, 0x10, 0]], "the button of the plug is reported as a command is");
    assert_eq!(power_reports(&net, short, since), [vec![0x0B, 0x05, 0x29, 0, 0]], "no power through an open relay");
}

#[test]
fn without_a_change_the_reports_come_at_their_maximum_interval() {
    let (mut net, n, short) = joined();
    assert_eq!(bind(&mut net, n, ON_OFF), SUCCESS);
    net.run(2_000);
    let since = net.coord.zcl_rx.len();
    net.run(601_000);
    assert_eq!(reports(&net, short, ON_OFF, since), [vec![0x00, 0x00, 0x10, 0]], "one report in 600 s (BDB 3.0.1 6.7)");
    assert!(power_reports(&net, short, since).is_empty(), "nothing of an unbound cluster");
}

#[test]
fn groups_are_served_by_the_plug_over_the_group_table_of_the_core() {
    let (mut net, n, short) = joined();
    let g = GROUP.to_le_bytes();
    assert_eq!(command(&mut net, short, GROUPS, ADD_GROUP, &[g[0], g[1], 0]), [0x19, ADD_GROUP, SUCCESS, g[0], g[1]]);
    assert_eq!(command(&mut net, short, GROUPS, VIEW_GROUP, &[g[0], g[1]]), [0x19, VIEW_GROUP, SUCCESS, g[0], g[1], 0]);
    let free = command(&mut net, short, GROUPS, GET_GROUP_MEMBERSHIP, &[0])[2];
    assert_eq!(command(&mut net, short, GROUPS, GET_GROUP_MEMBERSHIP, &[0]), [0x19, GET_GROUP_MEMBERSHIP, free, 1, g[0], g[1]]);
    assert_eq!(command(&mut net, short, GROUPS, GET_GROUP_MEMBERSHIP, &[1, 0x01, 0x00]), [0x19, GET_GROUP_MEMBERSHIP, free, 0]);
    net.coord.zcl_group(GROUP, ON_OFF, ON, &[]);
    net.run(500);
    assert!(relay(&net, n), "On to the group");
    net.coord.zcl_group(0x0999, ON_OFF, OFF, &[]);
    net.run(500);
    assert!(relay(&net, n), "not to another group");
    assert_eq!(command(&mut net, short, GROUPS, REMOVE_GROUP, &[g[0], g[1]]), [0x19, REMOVE_GROUP, SUCCESS, g[0], g[1]]);
    assert_eq!(command(&mut net, short, GROUPS, REMOVE_GROUP, &[g[0], g[1]]), [0x19, REMOVE_GROUP, 0x8B, g[0], g[1]], "NOT_FOUND");
    net.coord.zcl_group(GROUP, ON_OFF, OFF, &[]);
    net.run(500);
    assert!(relay(&net, n), "out of the group");
    assert_eq!(command(&mut net, short, GROUPS, ADD_GROUP, &[0x00, 0x00, 0]), [0x19, ADD_GROUP, 0x87, 0, 0], "INVALID_VALUE for group 0");
}

#[test]
fn identify_is_the_cores_and_the_plug_shows_it_and_adds_a_group_only_while_identifying() {
    let (mut net, n, short) = joined();
    let g = GROUP.to_le_bytes();
    assert_eq!(command(&mut net, short, GROUPS, ADD_GROUP_IF_IDENTIFYING, &[g[0], g[1], 0]), [0x18, DEFAULT_RSP, ADD_GROUP_IF_IDENTIFYING, SUCCESS]);
    assert!(!net.nodes[n].stack.with_app(|_, cx| cx.in_group(GROUP)));
    command(&mut net, short, IDENTIFY, IDENTIFY_CMD, &[3, 0]);
    assert!(net.nodes[n].stack.app().identifying());
    command(&mut net, short, GROUPS, ADD_GROUP_IF_IDENTIFYING, &[g[0], g[1], 0]);
    assert!(net.nodes[n].stack.with_app(|_, cx| cx.in_group(GROUP)));
    net.run(3_500);
    assert!(!net.nodes[n].stack.app().identifying(), "the end of the identification is told as well");
}
