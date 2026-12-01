use crate::*;
use zigbee::hal::NvItem;
use zigbee::nwk;
use zigbee::stack::basic;
use zigbee_examples::plug::*;

const MGMT_LEAVE_REQ: u16 = 0x0034;
const MGMT_BIND_REQ: u16 = 0x0033;
const T_ENUM8: u8 = 0x30;
const SUCCESS: u8 = 0x00;
const NETWORK: u8 = NvItem::Network as u8;

fn nv(net: &Net, n: usize, item: u8) -> Option<Vec<u8>> {
    net.air.borrow().ports[net.nodes[n].id].nv.get(&item).cloned()
}

fn write_start_up(net: &mut Net, short: u16, value: u8) -> Vec<u8> {
    ask(net, short, ON_OFF, ZCL_GLOBAL, WRITE_ATTRIBUTES, &[0x03, 0x40, T_ENUM8, value])
}

fn bindings(net: &mut Net, short: u16) -> u8 {
    zdo(net, short, MGMT_BIND_REQ, &[0])[1]
}

fn turned_on(net: &mut Net, n: usize) {
    net.nodes[n].stack.with_app(|plug, cx| plug.switch(cx, true));
}

#[test]
fn reset_to_factory_defaults_puts_start_up_back_and_keeps_the_network_and_the_bindings() {
    let (mut net, n, short) = joined();
    turned_on(&mut net, n);
    assert_eq!(write_start_up(&mut net, short, START_UP_OFF), [0x18, WRITE_ATTRIBUTES_RSP, SUCCESS]);
    assert_eq!(write_start_up(&mut net, short, 0x03), [0x18, WRITE_ATTRIBUTES_RSP, 0x87, 0x03, 0x40], "reserved (ZCL8 3.8.2.2.5): INVALID_VALUE");
    assert_eq!(net.nodes[n].stack.app().start_up(), START_UP_OFF);
    assert_eq!(bind(&mut net, n, ON_OFF), SUCCESS);
    let rsp = ask(&mut net, short, basic::CLUSTER, ZCL_SPECIFIC, basic::RESET_TO_FACTORY_DEFAULTS, &[]);
    assert_eq!(rsp, [0x18, DEFAULT_RSP, basic::RESET_TO_FACTORY_DEFAULTS, SUCCESS]);
    let plug = net.nodes[n].stack.app();
    assert_eq!((plug.start_up(), plug.relay()), (START_UP_DEFAULT, true), "the attribute to its default, the relay as it was");
    assert_eq!(nv(&net, n, RECORD.get()), Some(vec![1, START_UP_DEFAULT]));
    assert!(up(&net, n));
    assert_eq!(bindings(&mut net, short), 1, "ZCL8 3.2.2.3.1: networking and bindings stay");
}

#[test]
fn a_local_factory_reset_leaves_forgets_the_network_and_joins_again_as_new() {
    let (mut net, n, short) = joined();
    turned_on(&mut net, n);
    write_start_up(&mut net, short, START_UP_ON);
    assert_eq!(bind(&mut net, n, ON_OFF), SUCCESS);
    let t = net.now();
    net.nodes[n].stack.factory_reset();
    net.run(200);
    let port = net.nodes[n].id;
    let left: Vec<(u16, Vec<u8>)> = net.nwk_sent_by(port, t).into_iter().filter(|(_, h, p)| h.frame_type == nwk::FRAME_CMD && p.first() == Some(&nwk::CMD_LEAVE)).map(|(_, h, p)| (h.src, p)).collect();
    assert_eq!(left.first(), Some(&(short, vec![nwk::CMD_LEAVE, 0x00])), "BDB 3.0.1 9.5: Leave, without rejoin");
    assert!(nv(&net, n, NETWORK).is_none(), "the network forgotten");
    assert_eq!(nv(&net, n, RECORD.get()), Some(vec![1, START_UP_DEFAULT]), "the plug's record written again after the erase, with the default start-up");
    assert!(net.nodes[n].stack.app().relay(), "the load stays on");
    net.run_until(30_000, "joined again", |net| up(net, n));
    net.run(5_000);
    let short = net.nodes[n].short();
    assert_eq!(bindings(&mut net, short), 0, "the bindings went with the network");
}

#[test]
fn mgmt_leave_is_the_same_reset() {
    let (mut net, n, short) = joined();
    write_start_up(&mut net, short, START_UP_OFF);
    let mut p = 0u64.to_le_bytes().to_vec();
    p.push(0x00);
    let seq = net.coord.zdo(short, MGMT_LEAVE_REQ, &p);
    net.run_until(10_000, "left", |net| !up(net, n));
    assert_eq!(net.coord.last_zdo(short, 0x8034), Some(vec![seq, SUCCESS]));
    assert_eq!(net.nodes[n].stack.app().start_up(), START_UP_DEFAULT, "BDB 3.0.1 9.4");
}
