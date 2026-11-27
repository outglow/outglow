use crate::sim::*;
use zigbee::hal::{SleepyRadio, TxStatus};
use zigbee::mac::{self, Addr};
use zigbee::stack::State;

const ON_OFF: u16 = 0x0006;

#[test]
fn a_receiver_counts_the_time_it_listened_and_how_often_it_was_switched_on() {
    let air = Air::new();
    let id = air.borrow_mut().add_port(0x0015_8D00_0000_0077);
    let mut hal = SimHal { air: air.clone(), id, bx: Box::new(zigbee::BlackBox::EMPTY) };
    let at = |air: &Shared| air.borrow().ports[id].listening(air.borrow().now);
    let pass = |air: &Shared, ms: u32| air.borrow_mut().now += ms;
    pass(&air, 40);
    assert_eq!(at(&air), Listening { ms: 40, switched_on: 0 }, "a radio listens from the start");
    hal.receiver(false);
    pass(&air, 1_000);
    assert_eq!(at(&air), Listening { ms: 40, switched_on: 0 });
    hal.receiver(true);
    hal.receiver(true);
    pass(&air, 7);
    assert_eq!(at(&air), Listening { ms: 47, switched_on: 1 }, "a second switch-on of a listening radio is no switch");
    hal.receiver(false);
    hal.receiver(false);
    pass(&air, 500);
    hal.receiver(true);
    pass(&air, 3);
    hal.receiver(false);
    assert_eq!(at(&air), Listening { ms: 50, switched_on: 2 });
}


#[test]
fn a_node_that_leaps_is_polled_only_when_its_deadline_comes_and_still_keeps_its_network() {
    let mut net = Net::new();
    let n = net.join_node();
    let port = net.nodes[n].id;
    net.nodes[n].leaps = true;
    let (t, woken) = (net.now(), net.nodes[n].woken);
    net.run(60_000);
    let polled = net.nodes[n].woken - woken;
    assert!(polled > 0 && polled < 2_000, "polled {polled} times in 60 s");
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    assert!(!net.sent_by(port, t).is_empty(), "its timers ran and it sent its link status");
    let seq = net.coord.zcl(net.nodes[n].short(), ON_OFF, 0x01, 0x00, &[]);
    net.run(500);
    assert!(!net.nodes[n].on, "a frame that arrives wakes it");
    assert!(net.coord.last_zcl(net.nodes[n].short(), ON_OFF, 0x0B).is_some_and(|z| z[1] == seq));
    net.nodes[n].leaps = false;
    let woken = net.nodes[n].woken;
    net.run(1_000);
    if leap::polling() == leap::Polling::Every {
        assert_eq!(net.nodes[n].woken - woken, 1_000, "without leaps every millisecond");
    }
}


fn mac_frame(frame_type: u8, ack_request: bool, seq: u8, dst: u16, src: u16, payload: &[u8]) -> Vec<u8> {
    let mut f = zigbee::util::Buf::new();
    mac::Header { frame_type, security: false, pending: false, ack_request, seq, dst_pan: PAN, dst: Addr::Short(dst), src_pan: PAN, src: Addr::Short(src) }.write(&mut f);
    f.bytes(payload);
    f.as_slice().to_vec()
}


#[test]
fn acknowledgements_go_into_the_capture_only_when_asked_for() {
    let air = Air::new();
    let parent = air.borrow_mut().add_port(0x0012_4B00_0000_0009);
    let bulb = air.borrow_mut().add_port(0xA4C1_3800_0000_0001);
    for (port, short) in [(parent, 0x1000), (bulb, 0x2000)] {
        let mut a = air.borrow_mut();
        a.ports[port].pan = PAN;
        a.ports[port].short = short;
    }
    air.borrow_mut().ports[parent].pending = (vec![0x2000], vec![]);
    let poll = mac_frame(mac::FRAME_CMD, true, 11, 0x1000, 0x2000, &[mac::CMD_DATA_REQ]);
    let broadcast = mac_frame(mac::FRAME_DATA, false, 12, 0xFFFF, 0x1000, &[0x00]);
    let unicast = mac_frame(mac::FRAME_DATA, true, 13, 0x2000, 0x1000, &[0x00]);
    let statuses: Vec<TxStatus> = [(bulb, &poll), (parent, &broadcast), (parent, &unicast)].into_iter().map(|(from, f)| air.borrow_mut().transmit(from, f)).collect();
    air.borrow_mut().link(parent, bulb, 0);
    let unheard = air.borrow_mut().transmit(parent, &unicast);
    assert_eq!(statuses, [TxStatus::Acked { frame_pending: true }, TxStatus::Sent, TxStatus::Acked { frame_pending: false }]);
    assert_eq!(unheard, TxStatus::NoAck);
    let air = air.borrow();
    assert_eq!(
        air.acks,
        [Ack { after: 0, from: parent, seq: 11, frame_pending: true }, Ack { after: 2, from: bulb, seq: 13, frame_pending: false }]
    );
    assert_eq!(air.acks.iter().map(Ack::mpdu).collect::<Vec<_>>(), [[0x12, 0x00, 11], [0x02, 0x00, 13]]);
    let (plain, plain_senders) = air.pcap(false);
    let (with_acks, senders) = air.pcap(true);
    assert_eq!(plain_senders, "B\nT\nT\nT\n");
    assert_eq!(senders, "B\nT\nT\nT\nB\nT\n");
    assert_eq!(with_acks.len(), plain.len() + 2 * (16 + 3));
    let first_record = 24 + 16 + poll.len();
    assert_eq!(with_acks[..first_record], plain[..first_record]);
    assert_eq!(with_acks[first_record + 8..first_record + 16], [3, 0, 0, 0, 3, 0, 0, 0]);
    assert_eq!(with_acks[first_record + 16..first_record + 19], [0x12, 0x00, 11]);
}
