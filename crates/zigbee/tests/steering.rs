use crate::sim::parent::PARENT_EXT_PAN;
use crate::sim::*;
use std::num::NonZeroU8;
use zigbee::hal::{Hal, NvItem};
use zigbee::mac::{self, Addr, Role, CAP_FFD};
use zigbee::nwk;
use zigbee::stack::{Application, Attr, AttrInfo, Commissioning, CommissioningStatus, Cx, Endpoint, JoinLinkKey, Mode, NodeInfo, Stack, State, Status, ZclCommand};
use zigbee::util::Long;

const EXT: u64 = 0x00124B00_0000_57EE;
const AWAKE: Role = Role::EndDevice { rx_on_when_idle: true };
#[cfg(feature = "sleepy")]
const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: 1, profile: 0x0104, device_id: 0x0006, device_version: 0, in_clusters: &[0x0000], out_clusters: &[0x0006] }];
const PAN_AT_CAPACITY: u8 = 0x01;
const KEY_WAIT_MS: u32 = 5_000;
const DEVICE_ANNCE: u16 = 0x0013;
const NODE_DESC_REQ: u16 = 0x0002;
const MGMT_PERMIT_JOINING_REQ: u16 = 0x0036;
const LEAVE_REJOIN: u8 = 0x20;
const OTHER_EXT_PAN: u64 = 0xBBBB_BBBB_BBBB_BBBB;
const OTHER_PAN: u16 = 0x1B1B;

struct Remote {
    config: Commissioning,
    results: Vec<CommissioningStatus>,
}

impl Application for Remote {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, _ep: u8, _cluster: u16, _mfr: Option<u16>, _each: &mut dyn FnMut(u16, AttrInfo)) {}

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _out: &mut Long) {}

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        None
    }

    fn commissioning(&self) -> Commissioning {
        self.config
    }

    fn commissioned<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, status: CommissioningStatus) {
        self.results.push(status);
    }
}

struct Rig {
    net: Net,
    port: usize,
    stack: Stack<SimHal, Remote>,
}

impl Rig {
    fn new(role: Role, config: Commissioning) -> Rig {
        let net = Net::new();
        let port = net.air.borrow_mut().add_port(EXT);
        let hal = SimHal { air: net.air.clone(), id: port, bx: Box::new(zigbee::BlackBox::EMPTY) };
        let node = NodeInfo { role, mains_powered: role == AWAKE, ..IDENTITY.node() };
        let stack = Stack::with(hal, node, |_| Remote { config, results: vec![] });
        Rig { net, port, stack }
    }

    fn away_from_the_coordinator(role: Role, config: Commissioning) -> Rig {
        let mut r = Rig::new(role, config);
        let coord = r.net.coord.id;
        r.net.link(r.port, coord, 0);
        r
    }

    fn run(&mut self, ms: u32) {
        for _ in 0..ms {
            self.net.run(1);
            self.stack.step();
        }
    }

    fn run_until(&mut self, max_ms: u32, what: &str, done: impl Fn(&Rig) -> bool) {
        for _ in 0..max_ms {
            if done(self) {
                return;
            }
            self.run(1);
        }
        assert!(done(self), "timed out waiting for: {what}");
    }

    fn steered(&mut self) {
        self.stack.commission(Mode::Steering);
        self.run_until(40_000, "joined, the link key exchanged and the network opened", |r| r.stack.app().results == [CommissioningStatus::Success]);
    }

    fn add_parent(&mut self, short: u16, lqi: u8) -> usize {
        let p = self.net.add_parent(short);
        let id = self.net.parents[p].id;
        self.net.link(self.port, id, lqi);
        p
    }

    fn mac_commands(&self, cmd: u8) -> Vec<(u32, mac::Header, Vec<u8>)> {
        let air = self.net.air.borrow();
        let ours = air.log.iter().filter(|e| e.1 == self.port);
        let parsed = ours.filter_map(|(at, _, f)| mac::Header::parse(f).map(|(h, off)| (*at, h, f[off..].to_vec())));
        parsed.filter(|(_, h, p)| h.frame_type == mac::FRAME_CMD && p.first() == Some(&cmd)).collect()
    }

    fn associations(&self) -> Vec<(u16, u8)> {
        let to = |h: &mac::Header| match h.dst {
            Addr::Short(s) => s,
            _ => 0xFFFF,
        };
        self.mac_commands(mac::CMD_ASSOC_REQ).iter().map(|(_, h, p)| (to(h), p[1])).collect()
    }

    fn sent_at(&self, since: u32) -> Vec<u32> {
        self.net.air.borrow().log.iter().filter(|e| e.1 == self.port && e.0 >= since).map(|e| e.0).collect()
    }

    fn zdo_sent(&self, cluster: u16) -> Vec<(u32, u16, Vec<u8>)> {
        let frames = self.net.timed_nwk_sent_by(self.port, 0);
        let zdo = frames.into_iter().filter(|e| e.2.frame_type == nwk::FRAME_DATA && e.3.len() >= 8 && e.3[0] & 3 != 1 && e.3[2..6] == [cluster as u8, (cluster >> 8) as u8, 0, 0]);
        zdo.map(|e| (e.0, e.2.dst, e.3[8..].to_vec())).collect()
    }

    fn aps_commands(&self) -> usize {
        self.net.nwk_sent_by(self.port, 0).iter().filter(|(_, h, p)| h.frame_type == nwk::FRAME_DATA && p.first().is_some_and(|fc| fc & 3 == 1)).count()
    }

    fn beacon_request_from_a_stranger(&mut self) {
        let stranger = self.net.air.borrow_mut().add_port(0x00124B00_0000_0BAD);
        let mut f = zigbee::util::Buf::new();
        mac::Header { frame_type: mac::FRAME_CMD, security: false, pending: false, ack_request: false, seq: 1, dst_pan: 0xFFFF, dst: Addr::Short(0xFFFF), src_pan: 0, src: Addr::None }.write(&mut f);
        f.u8(mac::CMD_BEACON_REQ);
        let channel = self.stack.channel();
        self.net.air.borrow_mut().ports[stranger].channel = channel;
        self.net.air.borrow_mut().transmit(stranger, f.as_slice());
    }

    fn beacons(&self, since: u32) -> usize {
        let sent = self.net.sent_by(self.port, since);
        sent.iter().filter(|f| mac::Header::parse(f).is_some_and(|(h, _)| h.frame_type == mac::FRAME_BEACON)).count()
    }
}

fn the_device_is_known_to_the_coordinator(r: &Rig) -> bool {
    r.net.coord.devices.iter().any(|d| d.ext == EXT && d.announced)
}

#[test]
fn an_end_device_joins_a_centralized_network_and_ends_with_success() {
    let mut r = Rig::new(AWAKE, Commissioning::ON_REQUEST);
    r.steered();
    assert!(the_device_is_known_to_the_coordinator(&r), "BDB 8.2 step 11, R22 2.5.4.5.5: the Device_annce reached the Trust Center");
    assert_eq!(r.associations(), [(0x0000, 0x8C)], "BDB 8.2 step 7: allocate address, receiver on when idle, mains, no FFD bit");
    assert_eq!(r.associations()[0].1 & CAP_FFD, 0);
    assert_eq!(r.stack.join_link_key_type(), Some(JoinLinkKey::DefaultGlobal), "BDB 8.2 step 9");
    let announced = r.zdo_sent(DEVICE_ANNCE);
    let node_desc = r.zdo_sent(NODE_DESC_REQ);
    assert_eq!(announced.len(), 1);
    assert!(node_desc.first().is_some_and(|n| n.0 > announced[0].0 && n.1 == 0x0000), "BDB 8.2 step 12 after step 11: {announced:?} {node_desc:?}");
    assert!(r.net.coord.devices.iter().any(|d| d.ext == EXT && d.verified), "the link key exchanged (BDB 10.2.5)");
    assert_eq!((r.stack.state(), r.stack.commissioning_status()), (State::Up, CommissioningStatus::Success), "BDB 8.2 step 16");
}

#[cfg(feature = "parent")]
#[test]
fn an_end_device_joins_through_our_router_and_ends_with_success() {
    let mut r = Rig::new(AWAKE, Commissioning::ON_REQUEST);
    let router = r.net.join_node();
    let (coord, router_port) = (r.net.coord.id, r.net.nodes[router].id);
    r.net.link(r.port, coord, 0);
    r.net.link(r.port, router_port, 255);
    r.run(600);
    r.steered();
    assert_eq!(r.associations(), [(r.net.nodes[router].short(), 0x8C)], "BDB 8.2 step 7 through a router of ours");
    assert!(r.net.coord.devices.iter().any(|d| d.ext == EXT && d.announced && d.verified), "the key tunnelled, announced, the link key exchanged");
    assert_eq!(r.net.nodes[router].stack.child_count(), 1);
}

#[cfg(feature = "sleepy")]
#[test]
fn a_sleepy_end_device_fetches_the_network_key_from_its_parent_by_polling() {
    let mut r = Rig::away_from_the_coordinator(SLEEPY, Commissioning::ON_REQUEST);
    let p = r.add_parent(0x0000, 255);
    r.stack.commission(Mode::Steering);
    r.run_until(10_000, "associated", |r| r.stack.state() == State::WaitKey);
    let short = r.stack.short_address();
    r.run_until(KEY_WAIT_MS, "up", |r| r.stack.state() == State::Up);
    let handed: Vec<(u32, Addr)> = r.net.parents[p].handed.iter().map(|h| (h.0, h.1)).collect();
    assert_eq!(handed.iter().map(|h| h.1).collect::<Vec<_>>()[..2], [Addr::Ext(EXT), Addr::Short(short)], "the Association Response, then the Transport Key, each handed out on a poll");
    let polls: Vec<Addr> = r.mac_commands(mac::CMD_DATA_REQ).iter().map(|(_, h, _)| h.src).collect();
    assert!(polls.contains(&Addr::Short(short)), "the key fetched with a poll from the short address: {polls:?}");
    assert!(r.net.parents[p].child_by_ext(EXT).is_some_and(|c| !c.rx_on));
    r.run_until(40_000, "the procedure ended", |r| !r.stack.app().results.is_empty());
    assert_eq!(r.stack.app().results, [CommissioningStatus::Success], "BDB 8.2 steps 9 to 16 through the parent's indirect queue (BDB 6.8)");
    assert!(r.net.parents[p].child_by_ext(EXT).is_some_and(|c| c.announced));
}

#[test]
fn an_end_device_joins_a_distributed_network_without_a_key_exchange() {
    let mut r = Rig::new(AWAKE, Commissioning::ON_REQUEST);
    r.net.coord.tc_ext = u64::MAX;
    r.net.coord.join_key = DISTRIBUTED_LINK_KEY;
    r.steered();
    r.run(3 * zigbee::stack::bdb::TC_LINK_KEY_EXCHANGE_TIMEOUT_MS);
    assert_eq!(r.stack.join_link_key_type(), Some(JoinLinkKey::Distributed), "BDB 8.2 step 9");
    assert_eq!(r.zdo_sent(DEVICE_ANNCE).len(), 1, "BDB 8.2 step 11");
    assert!(r.zdo_sent(NODE_DESC_REQ).is_empty(), "apsTrustCenterAddress 0xFFFFFFFFFFFFFFFF: no Node_Desc_req (BDB 8.2 step 11 to step 14)");
    assert_eq!(r.aps_commands(), 0, "nor any APS command of the exchange");
    assert_eq!(r.zdo_sent(MGMT_PERMIT_JOINING_REQ).len(), 1, "but step 14");
    assert_eq!(r.stack.commissioning_status(), CommissioningStatus::Success);
}

fn a_network_that_refuses_and_one_that_does_not(r: &mut Rig) -> (Vec<u16>, usize) {
    let refusing: Vec<u16> = (1..=4).map(|i| 0x1000 * i).collect();
    for &short in &refusing {
        let p = r.add_parent(short, 250);
        r.net.parents[p].association_status = PAN_AT_CAPACITY;
    }
    let b = r.add_parent(0x0000, 200);
    let id = r.net.parents[b].id;
    (r.net.parents[b].ext_pan, r.net.parents[b].pan) = (OTHER_EXT_PAN, OTHER_PAN);
    r.net.air.borrow_mut().ports[id].pan = OTHER_PAN;
    assert_ne!(PARENT_EXT_PAN, OTHER_EXT_PAN);
    (refusing, b)
}

#[test]
fn a_network_that_fails_three_times_is_left_alone_for_the_session() {
    let mut r = Rig::away_from_the_coordinator(AWAKE, Commissioning::ON_REQUEST);
    let (refusing, b) = a_network_that_refuses_and_one_that_does_not(&mut r);
    r.steered();
    let asked: Vec<u16> = r.associations().into_iter().map(|a| a.0).collect();
    let a = asked.iter().filter(|s| refusing.contains(s)).count();
    assert_eq!(a, zigbee::stack::bdb::REC_SAME_NETWORK_RETRY_ATTEMPTS as usize, "BDB 8.2 steps 8 and 10: {asked:x?}");
    assert_eq!(asked.last(), Some(&0x0000), "then the other network: {asked:x?}");
    assert_eq!(asked.len(), a + 1);
    assert_eq!(r.stack.pan_id(), OTHER_PAN);
    assert!(r.net.parents[b].child_by_ext(EXT).is_some());
}

#[test]
fn without_a_limit_the_same_network_is_tried_again_and_again() {
    let mut r = Rig::away_from_the_coordinator(AWAKE, Commissioning { same_network_attempts: None, ..Commissioning::ON_REQUEST });
    let (refusing, _) = a_network_that_refuses_and_one_that_does_not(&mut r);
    r.stack.commission(Mode::Steering);
    r.run_until(60_000, "the procedure ended", |r| !r.stack.app().results.is_empty());
    assert_eq!(r.stack.app().results, [CommissioningStatus::NoNetwork]);
    let asked: Vec<u16> = r.associations().into_iter().map(|a| a.0).collect();
    assert_eq!(asked.len(), 3 * refusing.len(), "every parent of the first network in each of the three rounds: {asked:x?}");
    assert!(asked.iter().all(|s| refusing.contains(s)));
}

#[test]
fn the_limit_is_bdbc_max_same_network_retry_attempts_at_most() {
    let ten = Commissioning { same_network_attempts: NonZeroU8::new(200), scan_rounds: NonZeroU8::new(4), ..Commissioning::ON_REQUEST };
    let mut r = Rig::away_from_the_coordinator(AWAKE, ten);
    let (refusing, _) = a_network_that_refuses_and_one_that_does_not(&mut r);
    r.steered();
    let a = r.associations().iter().filter(|s| refusing.contains(&s.0)).count();
    assert_eq!(a, zigbee::stack::bdb::MAX_SAME_NETWORK_RETRY_ATTEMPTS as usize, "BDB 8.2 step 8: SHALL NOT more than 10 in succession");
}

#[test]
fn after_joining_an_end_device_asks_the_network_to_stay_open_but_opens_nothing_itself() {
    let mut r = Rig::new(AWAKE, Commissioning::ON_REQUEST);
    r.steered();
    let announced = r.zdo_sent(DEVICE_ANNCE);
    let opened = r.zdo_sent(MGMT_PERMIT_JOINING_REQ);
    assert_eq!(opened.len(), 1, "BDB 8.2 step 14");
    assert!(opened[0].0 > announced[0].0, "after the Device_annce of step 11");
    assert_eq!((opened[0].1, opened[0].2[1], opened[0].2[2]), (0xFFFC, 180, 0x01), "to all routers, bdbcMinCommissioningTime, TC_Significance 1");
    let t = r.net.now();
    r.beacon_request_from_a_stranger();
    r.run(100);
    assert_eq!(r.beacons(t), 0, "BDB 8.2 step 15 is only for a node that can take children");
    r.stack.commission(Mode::Steering);
    r.run(1_000);
    let opened = r.zdo_sent(MGMT_PERMIT_JOINING_REQ);
    assert_eq!(opened.len(), 2, "BDB 8.1 step 3: the broadcast on a network too");
    assert_eq!((opened[1].2[1], opened[1].2[2]), (180, 0x01));
    assert_eq!(r.stack.app().results, [CommissioningStatus::Success, CommissioningStatus::Success], "BDB 8.1 step 5");
    let t = r.net.now();
    r.beacon_request_from_a_stranger();
    r.run(100);
    assert_eq!(r.beacons(t), 0, "BDB 8.1 step 4 is only for a coordinator or a router");
}

#[test]
fn a_key_that_never_comes_resets_the_join_within_the_security_timeout() {
    let mut r = Rig::away_from_the_coordinator(AWAKE, Commissioning::ON_REQUEST);
    let p = r.add_parent(0x0000, 255);
    r.net.parents[p].withhold_key = true;
    r.stack.commission(Mode::Steering);
    r.run_until(10_000, "associated", |r| r.stack.state() == State::WaitKey);
    let handed = r.net.parents[p].handed.iter().find(|h| h.1 == Addr::Ext(EXT)).map(|h| h.0).unwrap();
    assert_eq!(r.net.now(), handed, "the Association Response taken in the millisecond it was handed over");
    r.run(KEY_WAIT_MS - 1);
    assert_eq!(r.stack.state(), State::WaitKey, "R22 4.6.3.2.3 and BDB 8.2 step 9: waited for apsSecurityTimeOutPeriod");
    assert!(r.sent_at(handed + 1).is_empty(), "without a frame");
    r.run(1);
    assert_ne!(r.stack.state(), State::WaitKey, "and not a millisecond longer (BDB 8.2 step 10)");
    assert_eq!(r.sent_at(handed + 1), [handed + KEY_WAIT_MS], "it went on at once with the next channel");
    assert!(!r.stack.is_on_a_network(), "nothing stored");
}

#[test]
fn a_refusal_no_answer_and_no_key_each_count_as_a_failed_join_of_the_network() {
    let four_rounds = Commissioning { scan_rounds: NonZeroU8::new(4), ..Commissioning::ON_REQUEST };
    let kinds: [fn(&mut crate::sim::parent::Parent); 3] = [|p| p.association_status = PAN_AT_CAPACITY, |p| p.ignore_associations = true, |p| p.withhold_key = true];
    for (i, kind) in kinds.into_iter().enumerate() {
        let mut r = Rig::away_from_the_coordinator(AWAKE, four_rounds);
        let p = r.add_parent(0x0000, 255);
        kind(&mut r.net.parents[p]);
        r.stack.commission(Mode::Steering);
        r.run_until(90_000, "the procedure ended", |r| !r.stack.app().results.is_empty());
        assert_eq!(r.stack.app().results, [CommissioningStatus::NoNetwork], "kind {i}");
        let asked = r.associations().len();
        assert_eq!(asked, zigbee::stack::bdb::REC_SAME_NETWORK_RETRY_ATTEMPTS as usize, "kind {i}: three of four rounds, BDB 8.2 steps 8 and 10");
    }
}

#[test]
fn a_failed_link_key_exchange_leaves_and_reports_tclk_ex_failure() {
    let mut r = Rig::new(AWAKE, Commissioning::ON_REQUEST);
    r.net.coord.mute_key_exchange = true;
    r.stack.commission(Mode::Steering);
    r.run_until(10_000, "up", |r| r.stack.state() == State::Up);
    assert!(r.stack.is_on_a_network());
    r.run_until(40_000, "the procedure ended", |r| !r.stack.app().results.is_empty());
    r.run(100);
    assert_eq!(r.stack.app().results, [CommissioningStatus::TclkExFailure], "BDB 8.2 step 12");
    let leaves: Vec<(nwk::Header, Vec<u8>)> = r.net.nwk_sent_by(r.port, 0).into_iter().filter(|(_, h, p)| h.frame_type == nwk::FRAME_CMD && p.first() == Some(&nwk::CMD_LEAVE)).map(|(_, h, p)| (h, p)).collect();
    assert_eq!(leaves.len(), 1);
    assert_eq!(leaves[0].1[1] & LEAVE_REJOIN, 0, "NLME-LEAVE.request with Rejoin FALSE");
    assert!(!r.stack.is_on_a_network(), "bdbNodeIsOnANetwork FALSE");
    let records: Vec<u8> = r.net.air.borrow().ports[r.port].nv.keys().copied().collect();
    for gone in [NvItem::Network, NvItem::Tables] {
        assert!(!records.contains(&gone.id().get()), "the network parameters reset: {gone:?} in {records:?}");
    }
    assert_eq!((r.stack.state(), r.stack.commissioning_status()), (State::Down, CommissioningStatus::TclkExFailure));
}
