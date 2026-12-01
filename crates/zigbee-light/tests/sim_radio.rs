use crate::sim::parent::{timeout_ms, Child, KEEPALIVE_POLL, KEEPALIVE_TIMEOUT_REQUEST, PARENT_PAN, PERSISTENCE_MS};
use crate::sim::*;
use zigbee::hal::{SleepyRadio, TxStatus};
use zigbee::mac::{self, Addr, Role};
use zigbee::nwk;
use zigbee::stack::State;

const ON_OFF: u16 = 0x0006;
const ROUTER_PARENT: u16 = 0x4D2E;

fn with_parent(short: u16) -> (Net, usize, Zed) {
    let mut net = Net::new();
    let p = net.add_parent(short);
    let mut zed = Zed::new(&net.air, true);
    zed.pan = PARENT_PAN;
    net.link(net.coord.id, zed.id, 0);
    assert!(zed.join(&mut net, short), "the end device gets its address and the network key from the parent");
    zed.rx.clear();
    (net, p, zed)
}

fn mac_headers_sent(net: &Net, port: usize, since: u32) -> Vec<mac::Header> {
    net.sent_by(port, since).iter().filter_map(|f| mac::Header::parse(f)).map(|(h, _)| h).collect()
}

fn timeout_request(net: &mut Net, zed: &mut Zed, value: u8) {
    let mut h = zed.header(nwk::FRAME_CMD, zed.parent);
    h.radius = 1;
    assert!(zed.nwk_send(h, &[nwk::CMD_TIMEOUT_REQUEST, value, 0x00]).delivered());
    net.run(2);
}

fn nwk_commands(zed: &Zed, cmd: u8) -> Vec<(nwk::Header, Vec<u8>)> {
    zed.rx.iter().filter(|(h, p)| h.frame_type == nwk::FRAME_CMD && p.first() == Some(&cmd)).cloned().collect()
}

fn child(net: &Net, p: usize, zed: &Zed) -> Child {
    net.parents[p].child(zed.short).cloned().expect("a child of the parent")
}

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
fn a_sleepy_simulated_end_device_listens_only_around_its_polls() {
    let (mut net, _, mut zed) = with_parent(0x0000);
    let before = net.air.borrow().ports[zed.id].listening(net.now());
    net.run(5_000);
    assert_eq!(net.air.borrow().ports[zed.id].listening(net.now()), before);
    zed.poll(&mut net, 20);
    zed.poll(&mut net, 20);
    let after = net.air.borrow().ports[zed.id].listening(net.now());
    assert_eq!(after, Listening { ms: before.ms + 40, switched_on: before.switched_on + 2 });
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

#[test]
fn the_simulated_parent_hands_over_one_frame_per_poll_and_marks_more() {
    let (mut net, p, mut zed) = with_parent(0x0000);
    let seqs: Vec<u8> = (0..3).map(|i| net.parents[p].zcl(zed.short, ON_OFF, 0x01, i, &[])).collect();
    net.run(2);
    assert_eq!(net.parents[p].held_for(Addr::Short(zed.short)), 3);
    let parent_port = net.parents[p].id;
    let mut marks = vec![];
    for expected_pending in [true, true, true] {
        let t = net.now();
        assert_eq!(zed.poll(&mut net, 5), TxStatus::Acked { frame_pending: expected_pending });
        let data: Vec<bool> = mac_headers_sent(&net, parent_port, t).iter().filter(|h| h.frame_type == mac::FRAME_DATA).map(|h| h.pending).collect();
        assert_eq!(data.len(), 1, "one frame per poll");
        marks.extend(data);
    }
    assert_eq!(marks, [true, true, false]);
    let got: Vec<u8> = zed.rx.iter().map(|(_, p)| p[9]).collect();
    assert_eq!(got, seqs, "in the order they were queued");
    assert_eq!(zed.poll(&mut net, 5), TxStatus::Acked { frame_pending: false });
    assert_eq!(zed.rx.len(), 3);
}

#[test]
fn the_simulated_parent_drops_a_frame_after_its_persistence_time() {
    let (mut net, p, mut zed) = with_parent(0x0000);
    assert_eq!(net.parents[p].persistence_ms, PERSISTENCE_MS);
    net.parents[p].zcl(zed.short, ON_OFF, 0x01, 0x00, &[]);
    net.run(PERSISTENCE_MS - 1);
    assert_eq!(net.parents[p].held.len(), 1, "held for the 7.5 s of BDB");
    net.run(1);
    assert!(net.parents[p].held.is_empty());
    assert_eq!(net.parents[p].expired.len(), 1);
    assert_eq!(zed.poll(&mut net, 5), TxStatus::Acked { frame_pending: false });
    assert!(zed.rx.is_empty());
    net.parents[p].persistence_ms = 300;
    net.parents[p].zcl(zed.short, ON_OFF, 0x01, 0x01, &[]);
    net.run(299);
    assert_eq!(zed.poll(&mut net, 5), TxStatus::Acked { frame_pending: true });
    assert_eq!(zed.rx.len(), 1, "polled in time");
    net.parents[p].zcl(zed.short, ON_OFF, 0x01, 0x01, &[]);
    net.run(300);
    assert_eq!(zed.poll(&mut net, 5), TxStatus::Acked { frame_pending: false });
    assert_eq!(zed.rx.len(), 1, "no longer than set");
}

#[test]
fn the_simulated_parent_hands_a_frame_over_only_after_its_delay() {
    let (mut net, p, mut zed) = with_parent(0x0000);
    net.parents[p].release_delay_ms = 8;
    net.parents[p].zcl(zed.short, ON_OFF, 0x01, 0x00, &[]);
    assert_eq!(zed.poll(&mut net, 6), TxStatus::Acked { frame_pending: true });
    assert!(zed.rx.is_empty(), "the receiver closed before the frame came");
    net.run(3);
    assert!(net.parents[p].held.is_empty());
    assert_eq!(net.parents[p].handed.last().map(|h| h.3), Some(TxStatus::NoAck));
    net.parents[p].zcl(zed.short, ON_OFF, 0x01, 0x00, &[]);
    assert_eq!(zed.poll(&mut net, 10), TxStatus::Acked { frame_pending: true });
    assert_eq!(zed.rx.len(), 1);
}

#[test]
fn the_simulated_parent_answers_a_timeout_request_as_configured() {
    let cases: [(Option<u8>, Option<u8>, u8, Option<(u8, u8)>, u32); 8] = [
        (Some(0), None, 3, Some((0x00, 0)), timeout_ms(3).unwrap()),
        (Some(KEEPALIVE_POLL), None, 3, Some((0x00, 1)), timeout_ms(3).unwrap()),
        (Some(KEEPALIVE_TIMEOUT_REQUEST), None, 0, Some((0x00, 2)), 10_000),
        (Some(3), None, 14, Some((0x00, 3)), 16_384 * 60_000),
        (Some(3), None, 15, Some((0x01, 3)), 256 * 60_000),
        (Some(3), Some(0x01), 3, Some((0x01, 3)), 256 * 60_000),
        (Some(3), Some(0x00), 1, Some((0x00, 3)), 2 * 60_000),
        (None, None, 3, None, 256 * 60_000),
    ];
    for (info, status, value, answer, timeout) in cases {
        let (mut net, p, mut zed) = with_parent(0x0000);
        net.parents[p].parent_info = info;
        net.parents[p].timeout_status = status;
        timeout_request(&mut net, &mut zed, value);
        assert_eq!(net.parents[p].timeout_requests, [(zed.short, value, 0)]);
        let pending = answer.is_some();
        assert_eq!(zed.poll(&mut net, 5), TxStatus::Acked { frame_pending: pending }, "{info:?} {status:?} {value}");
        let got: Vec<(u8, u8)> = nwk_commands(&zed, nwk::CMD_TIMEOUT_RESPONSE).iter().map(|(_, p)| (p[1], p[2])).collect();
        assert_eq!(got, answer.into_iter().collect::<Vec<_>>(), "{info:?} {status:?} {value}");
        assert_eq!(child(&net, p, &zed).timeout_ms, timeout, "{info:?} {status:?} {value}");
    }
}

#[test]
fn the_simulated_parent_forgets_a_child_after_its_timeout_unless_it_keeps_alive_as_the_parent_allows() {
    for (info, polls_keep_alive) in [(KEEPALIVE_POLL | KEEPALIVE_TIMEOUT_REQUEST, true), (KEEPALIVE_TIMEOUT_REQUEST, false)] {
        let (mut net, p, mut zed) = with_parent(0x0000);
        net.parents[p].parent_info = Some(info);
        timeout_request(&mut net, &mut zed, 0);
        zed.poll(&mut net, 5);
        for _ in 0..3 {
            net.run(6_000);
            zed.poll(&mut net, 5);
        }
        assert_eq!(net.parents[p].child(zed.short).is_some(), polls_keep_alive, "{info}");
        assert_eq!(net.parents[p].forgotten.len(), !polls_keep_alive as usize, "{info}");
    }
    let (mut net, p, mut zed) = with_parent(0x0000);
    net.parents[p].parent_info = None;
    net.run(30_000);
    assert!(net.parents[p].child(zed.short).is_some(), "a parent before R21 ages nobody");
    net.parents[p].child_timeout_ms = Some(20_000);
    net.run(1);
    assert!(net.parents[p].child(zed.short).is_none(), "unless told to");
    assert_eq!(zed.poll(&mut net, 5), TxStatus::Acked { frame_pending: true }, "a forgotten child is a stranger");
}

#[test]
fn the_simulated_parent_tells_a_stranger_that_polls_to_rejoin() {
    for form in [LeaveForm::Nwk, LeaveForm::Mgmt] {
        let (mut net, p, mut zed) = with_parent(0x0000);
        net.parents[p].leave = form;
        net.parents[p].children.clear();
        net.run(1);
        assert_eq!(zed.poll(&mut net, 5), TxStatus::Acked { frame_pending: true }, "{form:?}");
        assert_eq!(net.parents[p].leaves, [(zed.short, form)]);
        assert_eq!(zed.rx.len(), 1, "{form:?}");
        let (h, payload) = &zed.rx[0];
        assert!(h.security && h.dst == zed.short && h.dst_ext.is_none(), "{form:?}: {h:?}");
        match form {
            LeaveForm::Nwk => {
                assert_eq!(h.frame_type, nwk::FRAME_CMD);
                assert_eq!(payload[..], [nwk::CMD_LEAVE, 0x60], "request and rejoin, no children removed");
            }
            LeaveForm::Mgmt => {
                assert_eq!(h.frame_type, nwk::FRAME_DATA);
                assert_eq!(payload[..7], [0x00, 0x00, 0x34, 0x00, 0x00, 0x00, 0x00], "Mgmt_Leave_req to the ZDO");
                assert_eq!(payload[9..], [0, 0, 0, 0, 0, 0, 0, 0, 0x80], "no address and Rejoin");
            }
        }
        assert_eq!(zed.poll(&mut net, 5), TxStatus::Acked { frame_pending: true });
        assert_eq!(net.parents[p].leaves.len(), 2, "told again at every poll");
    }
}

#[test]
fn the_simulated_parent_answers_a_rejoin_with_the_address_it_is_set_to_or_refuses_it() {
    let (mut net, p, mut zed) = with_parent(0x0000);
    let short = zed.short;
    assert!(zed.rejoin_without_key(&mut net, 0x0000), "the same address and the key again");
    assert_eq!(net.parents[p].rejoins, [(short, zed.ext, false)]);
    assert_eq!(child(&net, p, &zed).short, short);

    let (mut net, p, mut zed) = with_parent(0x0000);
    net.parents[p].rejoin_address = Some(0x5A5A);
    assert!(!zed.rejoin_without_key(&mut net, 0x0000));
    let rsp = nwk_commands(&zed, nwk::CMD_REJOIN_RESPONSE);
    assert!(rsp.iter().all(|(h, p)| h.dst_ext == Some(zed.ext) && p[1..] == [0x5A, 0x5A, 0x00]) && !rsp.is_empty());
    assert_eq!(net.parents[p].child_by_ext(zed.ext).map(|c| c.short), Some(0x5A5A));

    let (mut net, p, mut zed) = with_parent(0x0000);
    net.parents[p].refuse_rejoin = true;
    assert!(!zed.rejoin_without_key(&mut net, 0x0000));
    let rsp = nwk_commands(&zed, nwk::CMD_REJOIN_RESPONSE);
    assert!(rsp.iter().all(|(_, p)| p[3] == 0x01) && !rsp.is_empty());
}

#[test]
fn the_simulated_parent_admits_nobody_while_it_ignores_associations() {
    let mut net = Net::new();
    let p = net.add_parent(0x0000);
    net.parents[p].ignore_associations = true;
    let mut zed = Zed::new(&net.air, true);
    zed.pan = PARENT_PAN;
    assert!(!zed.join(&mut net, 0x0000));
    assert!(net.parents[p].children.is_empty());
}

#[test]
fn the_simulated_parent_works_the_same_as_a_router_under_another_address() {
    let (mut net, p, mut zed) = with_parent(ROUTER_PARENT);
    assert_eq!(zed.parent, ROUTER_PARENT);
    net.parents[p].zcl(zed.short, ON_OFF, 0x01, 0x00, &[]);
    net.parents[p].zcl(zed.short, ON_OFF, 0x01, 0x01, &[]);
    assert_eq!(zed.poll(&mut net, 5), TxStatus::Acked { frame_pending: true });
    assert_eq!(zed.poll(&mut net, 5), TxStatus::Acked { frame_pending: true });
    assert!(zed.rx.iter().all(|(h, _)| h.src == ROUTER_PARENT) && zed.rx.len() == 2);
    let parent_port = net.parents[p].id;
    let beacon_req = [0x03, 0x08, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, mac::CMD_BEACON_REQ];
    let t = net.now();
    net.air.borrow_mut().transmit(zed.id, &beacon_req);
    net.run(1);
    let beacon = net.sent_by(parent_port, t).into_iter().find(|f| mac::Header::parse(f).is_some_and(|(h, _)| h.frame_type == mac::FRAME_BEACON)).expect("a beacon");
    let (h, off) = mac::Header::parse(&beacon).unwrap();
    let b = mac::Beacon::parse(&h, &beacon[off..]).expect("a beacon that parses");
    assert_eq!((b.short, b.pan_coordinator, b.depth), (ROUTER_PARENT, false, 1));
}

#[test]
fn our_stack_joins_the_simulated_parent_as_an_end_device_that_listens_and_gets_frames_directly() {
    let mut net = Net::new();
    let p = net.add_parent(0x0000);
    let role = Role::EndDevice { rx_on_when_idle: true };
    let n = net.join_end_device(p, role);
    let ext = net.air.borrow().ports[net.nodes[n].id].ext;
    let c = net.parents[p].child_by_ext(ext).cloned().unwrap();
    assert!(c.rx_on && c.short == net.nodes[n].short());
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    net.parents[p].zcl(c.short, ON_OFF, 0x01, 0x00, &[]);
    assert!(net.parents[p].held.is_empty(), "sent at once to a child that listens");
    net.run(50);
    assert!(!net.nodes[n].on);
    assert!(net.parents[p].rx.iter().any(|(src, h, _)| *src == c.short && h.frame_type == nwk::FRAME_DATA));
    assert!(net.coord.devices.is_empty(), "the coordinator of the other network never heard it");
}
