use crate::*;
use zigbee_examples::plug::*;

const T_ENUM8: u8 = 0x30;
const GROUP: u16 = 0x0777;
const SUCCESS: u8 = 0x00;

fn relay(net: &Net, n: usize) -> bool {
    net.nodes[n].stack.app().relay()
}

fn restarted(net: &mut Net, n: usize) {
    let associations = net.coord.devices.len();
    net.power_cycle(n);
    assert!(up(net, n), "resumed from NV at once");
    net.run(3_000);
    assert_eq!(net.coord.devices.len(), associations, "without joining again");
}

#[test]
fn after_a_restart_the_plug_is_on_its_network_with_its_relay_bindings_and_groups() {
    let (mut net, n, short) = joined();
    net.nodes[n].stack.with_app(|plug, cx| plug.switch(cx, true));
    assert_eq!(bind(&mut net, n, ON_OFF), SUCCESS);
    let g = GROUP.to_le_bytes();
    ask(&mut net, short, GROUPS, ZCL_SPECIFIC, ADD_GROUP, &[g[0], g[1], 0]);
    net.run(2_000);
    restarted(&mut net, n);
    assert_eq!(net.nodes[n].short(), short);
    assert!(relay(&net, n), "StartUpOnOff 0xFF: the previous value (ZCL8 3.8.2.2.5)");
    let since = net.coord.zcl_rx.len();
    net.coord.zcl_group(GROUP, ON_OFF, OFF, &[]);
    net.run(1_000);
    assert!(!relay(&net, n), "still in the group");
    assert_eq!(reports(&net, short, ON_OFF, since), [vec![0x00, 0x00, 0x10, 0]], "and reporting to the binding");
}

#[test]
fn the_start_up_attribute_decides_the_relay_after_a_restart() {
    let (mut net, n, short) = joined();
    let mut cases = vec![];
    for (start_up, on_before) in [(START_UP_OFF, true), (START_UP_ON, false), (START_UP_TOGGLE, true), (START_UP_TOGGLE, false), (START_UP_PREVIOUS, true)] {
        ask(&mut net, short, ON_OFF, ZCL_GLOBAL, WRITE_ATTRIBUTES, &[0x03, 0x40, T_ENUM8, start_up]);
        net.nodes[n].stack.with_app(|plug, cx| plug.switch(cx, on_before));
        restarted(&mut net, n);
        assert_eq!(net.nodes[n].stack.app().start_up(), start_up, "kept in NV");
        cases.push(relay(&net, n));
    }
    assert_eq!(cases, [false, true, false, true, true]);
}

#[test]
fn a_plug_never_joined_starts_off_and_stores_nothing() {
    let mut net = Net::new();
    let n = net.add_node();
    assert!(!relay(&net, n));
    assert!(!net.air.borrow().ports[net.nodes[n].id].nv.contains_key(&RECORD.get()));
}
