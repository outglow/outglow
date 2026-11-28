use crate::sim::sleep::input;
use crate::sim::*;
use zigbee::hal::{Hal, NvItem, Wake};
use zigbee::mac::{self, Addr, Role};
use zigbee::nwk;
use zigbee::stack::{run_once, Application, Attr, AttrInfo, Commissioning, Cx, Endpoint, Event, Link, Mode, NodeInfo, PollRate, Stack, State, Status, ZclCommand};
use zigbee::util::Long;

const EXT: u64 = 0x00124B00_0000_FAC7;
const RESET_BUTTON: u8 = 3;
const POLLS: PollRate = PollRate { long_ms: 7_500, short_ms: 500 };
const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: 1, profile: 0x0104, device_id: 0x0302, device_version: 0, in_clusters: &[0x0000], out_clusters: &[] }];
const COUNTERS: u8 = NvItem::Counters as u8;
const NETWORK: u8 = NvItem::Network as u8;
const MGMT_LEAVE_REQ: u16 = 0x0034;

struct Device {
    on_request: bool,
    resets: u32,
    links: Vec<Link>,
}

impl Application for Device {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, _ep: u8, _cluster: u16, _mfr: Option<u16>, _each: &mut dyn FnMut(u16, AttrInfo)) {}

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _out: &mut Long) {}

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }

    fn commissioning(&self) -> Commissioning {
        match self.on_request {
            true => Commissioning::ON_REQUEST,
            false => Commissioning::AUTO,
        }
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, _joined: bool) {
        cx.set_poll(POLLS);
    }

    fn factory_reset<H: Hal>(&mut self, _cx: &mut Cx<'_, H>) {
        self.resets += 1;
    }

    fn event<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, event: Event<'_>) {
        if let Event::Link(link) = event {
            self.links.push(link);
        }
    }

    fn woke<H: Hal>(&mut self, cx: &mut Cx<'_, H>, why: Wake) {
        if why == Wake::Input(RESET_BUTTON) {
            cx.factory_reset();
        }
    }
}

struct Rig {
    net: Net,
    port: usize,
    stack: Stack<SimHal, Device>,
}

impl Rig {
    fn new(on_request: bool) -> Rig {
        let mut net = Net::new();
        net.coord.holds_for_sleepy = cfg!(feature = "sleepy");
        let port = net.air.borrow_mut().add_port(EXT);
        let hal = SimHal { air: net.air.clone(), id: port, bx: Box::new(zigbee::BlackBox::EMPTY) };
        let node = NodeInfo { role: SLEEPY, mains_powered: false, ..IDENTITY.node() };
        let stack = Stack::with(hal, node, |_| Device { on_request, resets: 0, links: vec![] });
        Rig { net, port, stack }
    }

    fn joined(on_request: bool) -> Rig {
        let mut rig = Rig::new(on_request);
        if on_request {
            rig.stack.commission(Mode::Steering);
        }
        for _ in 0..30_000 {
            rig.run(1);
            if rig.stack.state() == State::Up && rig.net.coord.devices.iter().any(|d| d.ext == EXT && d.announced && d.verified) {
                rig.run(5_000);
                return rig;
            }
        }
        panic!("the device did not join");
    }

    fn run(&mut self, ms: u32) {
        for _ in 0..ms {
            self.net.run(1);
            self.stack.step();
        }
    }

    fn now(&self) -> u32 {
        self.net.now()
    }

    fn secured_counters(&self, since: u32) -> Vec<u32> {
        let sent = self.net.sent_by(self.port, since);
        sent.iter()
            .filter_map(|mpdu| {
                let (mh, off) = mac::Header::parse(mpdu)?;
                let payload = &mpdu[off..];
                let (h, hl) = nwk::Header::parse(payload).filter(|_| mh.frame_type == mac::FRAME_DATA)?;
                nwk::parse_aux(payload, hl).filter(|_| h.security).map(|aux| aux.counter)
            })
            .collect()
    }

    fn leaves(&self, since: u32) -> Vec<(u32, mac::Header, Vec<u8>)> {
        let sent = self.net.timed_nwk_sent_by(self.port, since);
        sent.into_iter().filter(|e| e.2.frame_type == nwk::FRAME_CMD && e.3.first() == Some(&nwk::CMD_LEAVE)).map(|(at, mh, _, p)| (at, mh, p)).collect()
    }

    fn nv_has(&self, item: u8) -> bool {
        self.net.air.borrow().ports[self.port].nv.contains_key(&item)
    }
}

#[test]
fn a_local_reset_sends_leave_then_forgets_the_network_but_not_the_counter() {
    let mut rig = Rig::joined(false);
    let last = *rig.secured_counters(0).iter().max().unwrap();
    let pressed = rig.now() + 1_000;
    input(rig.port, pressed, Wake::Input(RESET_BUTTON));
    for _ in 0..100 {
        if rig.stack.app().resets != 0 {
            break;
        }
        run_once(&mut rig.stack);
        rig.net.coord.poll();
    }
    let left = rig.leaves(pressed);
    assert_eq!(left.len(), 1, "BDB 9.5: the node leaves");
    let (at, mh, p) = &left[0];
    assert_eq!(*at, pressed, "at the press itself, without waiting for a poll");
    assert_eq!((mh.dst, mh.ack_request), (Addr::Short(0x0000), true), "to its parent, acknowledged");
    assert_eq!(p.as_slice(), [nwk::CMD_LEAVE, 0x00], "no request, no rejoin, no remove children");
    assert_eq!(rig.stack.state(), State::Down);
    assert!(!rig.stack.is_on_a_network() && !rig.nv_has(NETWORK), "the network forgotten");
    assert!(rig.nv_has(COUNTERS), "BDB 9, R22 4.3.4: the frame counters kept");
    let t = rig.now();
    for _ in 0..30_000 {
        rig.run(1);
        if rig.stack.state() == State::Up {
            break;
        }
    }
    rig.run(2_000);
    assert_eq!(rig.stack.state(), State::Up, "Commissioning::AUTO steers again");
    assert!(rig.secured_counters(t).first().is_some_and(|c| *c > last), "the first secured frame after the reset counts on from {last}");
}

#[test]
fn a_local_reset_calls_the_application_once() {
    let mut rig = Rig::joined(true);
    assert_eq!(rig.stack.app().resets, 0);
    rig.stack.factory_reset();
    rig.run(100);
    assert_eq!(rig.stack.app().resets, 1);
    assert_eq!(rig.stack.app().links.last(), Some(&Link::Down), "the application hears it is off the network");
    rig.stack.factory_reset();
    rig.run(100);
    assert_eq!(rig.stack.app().resets, 2, "a second reset off the network is one more call, not two");
}

#[test]
fn a_reset_while_not_on_a_network_sends_nothing() {
    let mut rig = Rig::new(true);
    rig.run(1_000);
    let t = rig.now();
    rig.stack.factory_reset();
    rig.run(60_000);
    assert!(rig.net.sent_by(rig.port, t).is_empty(), "no Leave, nobody to tell, and no scan under ON_REQUEST");
    assert_eq!((rig.stack.state(), rig.stack.app().resets), (State::Down, 1));
    assert!(rig.nv_has(COUNTERS), "the counters stored again");
}

#[cfg(feature = "sleepy")]
#[test]
fn a_reset_during_a_rejoin_session_ends_the_session() {
    let mut rig = Rig::joined(true);
    let coord = rig.net.coord.id;
    rig.net.air.borrow_mut().lossy(rig.port, coord, 100);
    for _ in 0..120_000 {
        rig.run(1);
        if matches!(rig.stack.state(), State::Rejoin | State::Scan) {
            break;
        }
    }
    assert!(matches!(rig.stack.state(), State::Rejoin | State::Scan), "its parent lost, a rejoin session: {:?}", rig.stack.state());
    let t = rig.now() + 1;
    rig.stack.factory_reset();
    rig.run(1);
    assert_eq!((rig.stack.state(), rig.stack.app().resets), (State::Down, 1));
    rig.run(10 * 60_000);
    assert!(rig.net.sent_by(rig.port, t).is_empty(), "no Leave to a parent it lost, no rejoin, no scan");
    assert!(!rig.stack.is_on_a_network());
}

#[test]
fn after_a_reset_a_device_told_to_wait_stays_silent() {
    let mut rig = Rig::joined(true);
    let t = rig.now();
    rig.stack.factory_reset();
    rig.run(10 * 60_000);
    let sent = rig.net.sent_by(rig.port, t);
    let left = rig.leaves(t);
    assert_eq!(left.len(), 1);
    assert!(sent.iter().all(|m| mac::Header::parse(m).is_some_and(|(h, _)| h.frame_type == mac::FRAME_DATA)), "the Leave only, no beacon request: {}", sent.len());
    assert_eq!(rig.stack.state(), State::Down);
    rig.stack.commission(Mode::Steering);
    rig.run(30_000);
    assert_eq!(rig.stack.state(), State::Up, "until it is asked to steer");
}

#[test]
fn a_reset_ends_a_steering_in_progress() {
    let mut rig = Rig::new(true);
    rig.net.coord.permit_join = false;
    rig.stack.commission(Mode::Steering);
    rig.run(2_000);
    assert_eq!(rig.stack.commissioning_status(), zigbee::stack::CommissioningStatus::InProgress, "steering, with nobody to join");
    rig.stack.factory_reset();
    rig.run(1);
    let t = rig.now() + 1;
    rig.run(5 * 60_000);
    assert!(rig.net.sent_by(rig.port, t).is_empty(), "the reset ends the steering: no further scan under ON_REQUEST");
    assert_eq!((rig.stack.state(), rig.stack.app().resets), (State::Down, 1));
}

#[test]
fn mgmt_leave_answers_before_leaving() {
    let mut rig = Rig::joined(false);
    let short = rig.stack.short_address();
    let t = rig.now();
    let mut p = 0u64.to_le_bytes().to_vec();
    p.push(0x00);
    let seq = rig.net.coord.zdo(short, MGMT_LEAVE_REQ, &p);
    for _ in 0..30_000 {
        rig.run(1);
        if rig.stack.state() == State::Down {
            break;
        }
    }
    rig.run(100);
    assert_eq!(rig.net.coord.last_zdo(short, 0x8034), Some(vec![seq, 0x00]), "R22 2.4.3.3.5: SUCCESS");
    let answered = rig.net.timed_nwk_sent_by(rig.port, t).into_iter().find(|e| e.2.frame_type == nwk::FRAME_DATA && e.3.get(2..4) == Some(&[0x34, 0x80])).map(|e| e.0);
    let left = rig.leaves(t);
    assert_eq!(left.len(), 1);
    assert!(answered.is_some_and(|a| a <= left[0].0), "the response out before the Leave: {answered:?} {}", left[0].0);
    assert_eq!(rig.stack.app().resets, 1, "BDB 9.4: the same reset as a local one");
}
