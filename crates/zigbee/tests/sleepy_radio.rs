use crate::sim::*;
use zigbee::hal::{trace, Radio, SleepyRadio, TxStatus};
use zigbee::stack::State;
use zigbee::mac::{self, Addr};
use zigbee::util::Buf;

const ON_OFF: u16 = 0x0006;
const PARENT: u16 = 0x1000;
const CHILD: u16 = 0x2000;
const CHILD_EXT: u64 = 0x0015_8D00_0000_0042;

fn frame(frame_type: u8, ack_request: bool, src: Addr, payload: &[u8]) -> Vec<u8> {
    let mut f = Buf::new();
    mac::Header { frame_type, security: false, pending: false, ack_request, seq: 1, dst_pan: PAN, dst: Addr::Short(PARENT), src_pan: PAN, src }.write(&mut f);
    f.bytes(payload);
    f.as_slice().to_vec()
}

fn data_request(src: Addr) -> Vec<u8> {
    frame(mac::FRAME_CMD, true, src, &[mac::CMD_DATA_REQ])
}

fn parent_and_child() -> (Shared, usize, usize) {
    let air = Air::new();
    let parent = air.borrow_mut().add_port(0x00124B0000000009);
    let child = air.borrow_mut().add_port(CHILD_EXT);
    for (port, short) in [(parent, PARENT), (child, CHILD)] {
        let mut a = air.borrow_mut();
        a.ports[port].pan = PAN;
        a.ports[port].short = short;
    }
    (air, parent, child)
}

#[test]
fn a_frame_sent_or_acknowledged_with_or_without_a_frame_pending_is_delivered() {
    let cases = [
        (TxStatus::Sent, true, trace::TX_OK),
        (TxStatus::Acked { frame_pending: false }, true, trace::TX_OK),
        (TxStatus::Acked { frame_pending: true }, true, trace::TX_OK),
        (TxStatus::NoAck, false, trace::TX_NO_ACK),
        (TxStatus::ChannelBusy, false, trace::TX_BUSY),
    ];
    for (status, delivered, code) in cases {
        assert_eq!((status.delivered(), status.code()), (delivered, code), "{status:?}");
    }
    assert_eq!([trace::TX_OK, trace::TX_NO_ACK, trace::TX_BUSY], [0, 1, 2]);
}

#[test]
fn the_acknowledgement_of_a_data_request_says_whether_a_frame_waits() {
    let (air, parent, _) = parent_and_child();
    {
        let mut a = air.borrow_mut();
        a.ports[parent].pending = (vec![0x2001], vec![CHILD_EXT]);
        a.ports[parent].poll_children = Some(vec![0x2001, 0x2002]);
    }
    let cases: Vec<(&str, Vec<u8>, bool)> = vec![
        ("a child with a frame held", data_request(Addr::Short(0x2001)), true),
        ("a child with none", data_request(Addr::Short(0x2002)), false),
        ("a short address that is no child", data_request(Addr::Short(0x2003)), true),
        ("a long address with a frame held", data_request(Addr::Ext(CHILD_EXT)), true),
        ("a long address with none", data_request(Addr::Ext(CHILD_EXT + 1)), false),
        ("no source address", data_request(Addr::None), false),
        ("another command", frame(mac::FRAME_CMD, true, Addr::Short(0x2001), &[mac::CMD_ASSOC_REQ, 0x80]), false),
        ("a command without its identifier", frame(mac::FRAME_CMD, true, Addr::Short(0x2001), &[]), false),
        ("a data frame", frame(mac::FRAME_DATA, true, Addr::Short(0x2001), &[mac::CMD_DATA_REQ]), false),
        ("no frame at all", vec![0x63], false),
    ];
    for (what, mpdu, pending) in cases {
        assert_eq!(ack_frame_pending(&air.borrow().ports[parent], &mpdu), pending, "{what}");
    }
    air.borrow_mut().ports[parent].poll_children = None;
    assert!(ack_frame_pending(&air.borrow().ports[parent], &data_request(Addr::Short(0x2002))), "a parent that named no children knows none");
}

#[test]
fn a_transmission_ends_sent_acknowledged_with_the_pending_bit_or_unacknowledged() {
    let (air, parent, child) = parent_and_child();
    air.borrow_mut().ports[parent].poll_children = Some(vec![CHILD]);
    let poll = data_request(Addr::Short(CHILD));
    assert_eq!(air.borrow_mut().transmit(child, &poll), TxStatus::Acked { frame_pending: false });
    air.borrow_mut().ports[parent].pending = (vec![CHILD], vec![]);
    assert_eq!(air.borrow_mut().transmit(child, &poll), TxStatus::Acked { frame_pending: true });
    let data = frame(mac::FRAME_DATA, true, Addr::Short(CHILD), &[0x00]);
    assert_eq!(air.borrow_mut().transmit(child, &data), TxStatus::Acked { frame_pending: false }, "only a data request is told");
    let unconfirmed = frame(mac::FRAME_CMD, false, Addr::Short(CHILD), &[mac::CMD_DATA_REQ]);
    assert_eq!(air.borrow_mut().transmit(child, &unconfirmed), TxStatus::Sent);
    assert_eq!(air.borrow_mut().transmit(child, &[0x63]), TxStatus::Sent);
    assert_eq!(air.borrow().ports[parent].queue.len(), 4);
    air.borrow_mut().link(parent, child, 0);
    assert_eq!(air.borrow_mut().transmit(child, &poll), TxStatus::NoAck);
    assert_eq!(air.borrow().ports[parent].queue.len(), 4);
}

#[test]
fn the_pending_bit_comes_with_the_acknowledgement_that_got_through_a_lossy_link() {
    let (air, parent, child) = parent_and_child();
    air.borrow_mut().ports[parent].pending = (vec![CHILD], vec![]);
    air.borrow_mut().lossy(parent, child, 60);
    let poll = data_request(Addr::Short(CHILD));
    let mut seen = std::collections::HashSet::new();
    for _ in 0..200 {
        let status = air.borrow_mut().transmit(child, &poll);
        seen.insert(format!("{status:?}"));
    }
    let mut seen: Vec<String> = seen.into_iter().collect();
    seen.sort();
    assert_eq!(seen, ["Acked { frame_pending: true }", "NoAck"]);
}

fn hal(air: &Shared, id: usize) -> SimHal {
    SimHal { air: air.clone(), id, bx: Box::new(zigbee::BlackBox::EMPTY) }
}

fn heard(h: &mut SimHal) -> usize {
    let mut buf = [0u8; 127];
    let mut n = 0;
    while h.receive(&mut buf).is_some() {
        n += 1;
    }
    n
}

fn to_child(dst: Addr) -> Vec<u8> {
    let mut f = Buf::new();
    let ack_request = dst != Addr::Short(0xFFFF);
    mac::Header { frame_type: mac::FRAME_DATA, security: false, pending: false, ack_request, seq: 7, dst_pan: PAN, dst, src_pan: PAN, src: Addr::Short(PARENT) }.write(&mut f);
    f.u8(0x00);
    f.as_slice().to_vec()
}

#[test]
fn a_receiver_that_is_off_hears_and_acknowledges_nothing() {
    let (air, parent, child) = parent_and_child();
    let mut h = hal(&air, child);
    assert!(air.borrow().ports[child].rx_on, "a radio listens until it is told not to");
    h.receiver(false);
    assert_eq!(air.borrow_mut().transmit(parent, &to_child(Addr::Short(CHILD))), TxStatus::NoAck);
    assert_eq!(air.borrow_mut().transmit(parent, &to_child(Addr::Ext(CHILD_EXT))), TxStatus::NoAck);
    assert_eq!(air.borrow_mut().transmit(parent, &to_child(Addr::Short(0xFFFF))), TxStatus::Sent);
    assert_eq!(heard(&mut h), 0);
    h.receiver(true);
    assert_eq!(heard(&mut h), 0, "what was sent meanwhile is gone");
    assert_eq!(air.borrow_mut().transmit(parent, &to_child(Addr::Short(CHILD))), TxStatus::Acked { frame_pending: false });
    assert_eq!(air.borrow_mut().transmit(parent, &to_child(Addr::Short(0xFFFF))), TxStatus::Sent);
    assert_eq!(heard(&mut h), 2);
}

#[test]
fn frames_heard_before_the_receiver_went_off_are_still_handed_over() {
    let (air, parent, child) = parent_and_child();
    let mut h = hal(&air, child);
    air.borrow_mut().transmit(parent, &to_child(Addr::Short(CHILD)));
    h.receiver(false);
    air.borrow_mut().transmit(parent, &to_child(Addr::Short(CHILD)));
    assert_eq!(heard(&mut h), 1);
}

#[test]
fn a_frame_is_sent_and_its_ack_heard_with_the_receiver_off_and_the_receiver_stays_off() {
    let (air, parent, child) = parent_and_child();
    air.borrow_mut().ports[parent].poll_children = Some(vec![CHILD]);
    let mut h = hal(&air, child);
    h.receiver(false);
    let poll = data_request(Addr::Short(CHILD));
    assert_eq!(h.transmit(&poll), TxStatus::Acked { frame_pending: false });
    assert!(!air.borrow().ports[child].rx_on);
    assert_eq!(air.borrow().log.len(), 1);
    air.borrow_mut().ports[parent].pending = (vec![CHILD], vec![]);
    assert_eq!(h.transmit(&poll), TxStatus::Acked { frame_pending: true });
    assert!(!air.borrow().ports[child].rx_on, "the stack opens the window, not the radio");
    h.receiver(true);
    assert_eq!(air.borrow_mut().transmit(parent, &to_child(Addr::Short(CHILD))), TxStatus::Acked { frame_pending: false });
    h.receiver(false);
    assert_eq!(heard(&mut h), 1, "the frame the parent held, heard in the window");
    air.borrow_mut().link(parent, child, 0);
    assert_eq!(h.transmit(&poll), TxStatus::NoAck);
    assert!(!air.borrow().ports[child].rx_on);
}

#[test]
fn a_change_of_channel_leaves_the_receiver_as_it_was() {
    let (air, parent, child) = parent_and_child();
    let mut h = hal(&air, child);
    h.receiver(false);
    h.set_channel(15);
    assert_eq!((air.borrow().ports[child].channel, air.borrow().ports[child].rx_on), (15, false));
    air.borrow_mut().ports[parent].channel = 15;
    assert_eq!(air.borrow_mut().transmit(parent, &to_child(Addr::Short(CHILD))), TxStatus::NoAck);
    assert_eq!(h.transmit(&data_request(Addr::Short(CHILD))), TxStatus::Acked { frame_pending: true }, "sent on the new channel");
    h.receiver(true);
    h.set_channel(11);
    assert_eq!((air.borrow().ports[child].channel, air.borrow().ports[child].rx_on), (11, true));
}

#[test]
fn a_receiver_that_is_off_is_not_a_node_without_power() {
    let (air, parent, child) = parent_and_child();
    air.borrow_mut().ports[child].powered = false;
    assert_eq!(air.borrow_mut().transmit(parent, &to_child(Addr::Short(CHILD))), TxStatus::NoAck);
    let mut h = hal(&air, child);
    h.receiver(true);
    assert_eq!(air.borrow_mut().transmit(parent, &to_child(Addr::Short(CHILD))), TxStatus::NoAck, "the receiver of a dead node hears nothing");
    air.borrow_mut().ports[child].powered = true;
    assert_eq!(air.borrow_mut().transmit(parent, &to_child(Addr::Short(CHILD))), TxStatus::Acked { frame_pending: false });
}

#[test]
fn a_node_with_its_receiver_off_still_runs() {
    let mut net = Net::new();
    let n = net.join_node();
    let port = net.nodes[n].id;
    net.nodes[n].stack.hal.receiver(false);
    let t = net.now();
    let seq = net.coord.zcl(net.nodes[n].short(), ON_OFF, 0x01, 0x00, &[]);
    net.run(20_000);
    assert!(net.nodes[n].stack.app().commands.is_empty(), "the command did not reach it");
    assert!(net.coord.last_zcl(net.nodes[n].short(), ON_OFF, 0x0B).is_none_or(|z| z[1] != seq));
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    assert!(!net.sent_by(port, t).is_empty(), "its timers ran and it sent its link status");
    assert!(net.air.borrow().ports[port].queue.is_empty());
}

#[cfg(feature = "parent")]
fn with_sleepy_child() -> (Net, Zed) {
    let mut net = Net::new();
    let a = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let mut zed = Zed::new(&net.air, true);
    net.link(0, zed.id, 0);
    let sa = net.nodes[a].short();
    assert!(zed.join(&mut net, sa), "the end device gets its address and the network key");
    net.run(200);
    zed.poll(&mut net, 20);
    (net, zed)
}

#[cfg(feature = "parent")]
#[test]
fn the_simulated_end_device_listens_with_its_receiver_and_keeps_its_power() {
    let (mut net, mut zed) = with_sleepy_child();
    assert_eq!((net.air.borrow().ports[zed.id].powered, net.air.borrow().ports[zed.id].rx_on), (true, false));
    zed.poll(&mut net, 20);
    assert!(!net.air.borrow().ports[zed.id].rx_on, "asleep again after the poll");
    let awake = Zed::new(&net.air, false);
    assert!(net.air.borrow().ports[awake.id].rx_on);
}

#[cfg(feature = "parent")]
#[test]
fn a_parent_acknowledges_a_poll_with_the_pending_bit_only_while_it_holds_a_frame_for_the_child() {
    let (mut net, mut zed) = with_sleepy_child();
    zed.rx.clear();
    assert_eq!(zed.poll(&mut net, 20), TxStatus::Acked { frame_pending: false });
    assert!(zed.rx.is_empty());
    net.coord.zcl(zed.short, ON_OFF, 0x11, 0x02, &[]);
    net.run(1_000);
    assert_eq!(zed.poll(&mut net, 20), TxStatus::Acked { frame_pending: true });
    assert_eq!(zed.rx.len(), 1, "the frame the bit promised");
    assert_eq!(zed.poll(&mut net, 20), TxStatus::Acked { frame_pending: false });
    assert_eq!(zed.rx.len(), 1);
}
