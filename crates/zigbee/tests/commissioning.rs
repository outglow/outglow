use crate::sim::*;
use std::num::NonZeroU8;
use zigbee::hal::Hal;
use zigbee::mac;
use zigbee::stack::bdb::MIN_COMMISSIONING_TIME_S;
use zigbee::stack::{Application, Attr, AttrInfo, Commissioning, CommissioningStatus, Cx, Endpoint, JoinLinkKey, Mode, Stack, Start, State, Status, ZclCommand};
use zigbee::util::Long;

const EXT: u64 = 0xA4C1_3800_0000_00B7;
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: 1, profile: 0x0104, device_id: 0x0000, device_version: 1, in_clusters: &[], out_clusters: &[0x0006] }];
const CODE: [u8; 16] = [0x83, 0xFE, 0xD3, 0x40, 0x7A, 0x93, 0x97, 0x23, 0xA5, 0xC6, 0x39, 0xB2, 0x69, 0x16, 0xD5, 0x05];
const ROUND_MS: u32 = 16 * 140 + 5_000;

struct Button {
    config: Commissioning,
    results: Vec<(u32, CommissioningStatus, bool)>,
}

impl Application for Button {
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

    fn commissioned<H: Hal>(&mut self, cx: &mut Cx<'_, H>, status: CommissioningStatus) {
        assert_eq!(cx.commissioning_status(), status);
        let on = cx.is_on_a_network();
        self.results.push((cx.now(), status, on));
    }
}

struct Rig {
    net: Net,
    port: usize,
    stack: Stack<SimHal, Button>,
    channels: Vec<u8>,
}

fn rounds(n: u8) -> Option<NonZeroU8> {
    NonZeroU8::new(n)
}

impl Rig {
    fn new(config: Commissioning, identity: zigbee::stack::Identity) -> Rig {
        let net = Net::new();
        let port = net.air.borrow_mut().add_port(EXT);
        let hal = SimHal { air: net.air.clone(), id: port, bx: Box::new(zigbee::BlackBox::EMPTY) };
        let stack = Stack::with(hal, identity.node(), |_| Button { config, results: vec![] });
        Rig { net, port, stack, channels: vec![] }
    }

    fn waiting() -> Rig {
        Rig::new(Commissioning::ON_REQUEST, IDENTITY)
    }

    fn run(&mut self, ms: u32) {
        for _ in 0..ms {
            self.net.run(1);
            let before = self.net.air.borrow().log.len();
            self.stack.step();
            let air = self.net.air.borrow();
            let channel = air.ports[self.port].channel;
            self.channels.extend(air.log[before..].iter().filter(|e| e.1 == self.port && beacon_request(&e.2)).map(|_| channel));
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

    fn joined(&mut self) {
        self.run_until(30_000, "joined and opened", |r| r.stack.state() == State::Up && r.stack.commissioning_status() == CommissioningStatus::Success);
    }

    fn sent(&self, since: u32) -> Vec<Vec<u8>> {
        self.net.sent_by(self.port, since)
    }

    fn results(&self) -> Vec<CommissioningStatus> {
        self.stack.app().results.iter().map(|r| r.1).collect()
    }

    fn opened(&self, since: u32) -> Vec<(u8, u8)> {
        let requests: std::collections::BTreeMap<u8, (u8, u8)> = self
            .net
            .nwk_sent_by(self.port, since)
            .into_iter()
            .filter(|(_, h, p)| h.frame_type == zigbee::nwk::FRAME_DATA && h.dst == 0xFFFC && p.len() >= 11 && p[2..4] == [0x36, 0x00])
            .map(|(_, h, p)| (h.seq, (p[9], p[10])))
            .collect();
        requests.into_values().collect()
    }
}

fn beacon_request(m: &[u8]) -> bool {
    mac::Header::parse(m).is_some_and(|(h, at)| h.frame_type == mac::FRAME_CMD && m.get(at) == Some(&mac::CMD_BEACON_REQ))
}

#[test]
fn a_node_told_to_wait_does_not_scan_until_asked() {
    let mut r = Rig::waiting();
    assert_eq!((r.stack.state(), r.stack.commissioning_status()), (State::Down, CommissioningStatus::Success), "Table 3: SUCCESS by default");
    r.run(60_000);
    assert!(r.sent(0).is_empty(), "60 s without a frame");
    assert_eq!(r.stack.next_deadline(r.net.now()), Some(r.net.now().wrapping_add(zigbee::stack::MAX_SLEEP_MS)), "and nothing to wake up for but the longest sleep");
    assert!(!r.stack.wants_poll());
    let asked = r.net.now();
    r.stack.commission(Mode::Steering);
    assert_eq!(r.stack.commissioning_status(), CommissioningStatus::InProgress);
    assert_eq!(r.stack.next_deadline(asked), Some(asked), "the scan starts at the next step");
    r.run(1);
    let sent = r.sent(asked);
    assert_eq!(sent.len(), 1);
    assert!(beacon_request(&sent[0]), "the first frame is a Beacon Request");
    assert_eq!(r.channels, [11]);
    r.joined();
    assert!(r.stack.is_on_a_network());
    assert_eq!(r.results(), [CommissioningStatus::Success]);
    assert!(r.stack.app().results[0].2, "on a network when told of the success");
    assert_eq!(r.opened(asked), [(MIN_COMMISSIONING_TIME_S, 1)], "BDB 8.2 step 14");
}

#[test]
fn steering_with_no_open_network_ends_with_no_network_after_the_configured_rounds() {
    let mut r = Rig::new(Commissioning { scan_rounds: rounds(2), ..Commissioning::ON_REQUEST }, IDENTITY);
    r.net.coord.permit_join = false;
    r.stack.commission(Mode::Steering);
    r.run(ROUND_MS);
    assert_eq!(r.stack.commissioning_status(), CommissioningStatus::InProgress, "still in the second round");
    assert!(r.results().is_empty());
    r.run_until(2 * ROUND_MS, "the procedure ended", |r| !r.results().is_empty());
    assert_eq!(r.stack.commissioning_status(), CommissioningStatus::NoNetwork);
    assert_eq!(r.results(), [CommissioningStatus::NoNetwork]);
    assert!(!r.stack.app().results[0].2);
    let ended = r.net.now();
    let requests = r.sent(0).iter().filter(|m| beacon_request(m)).count();
    assert_eq!(requests, 2 * 16, "two rounds of the sixteen channels");
    assert_eq!(r.sent(0).len(), requests, "and nothing else");
    assert_eq!(r.channels[..16], r.channels[16..], "each round scans the same channels");
    assert_eq!(r.stack.state(), State::Down);
    r.run(60_000);
    assert!(r.sent(ended).is_empty(), "then silence");
    assert_eq!(r.stack.next_deadline(r.net.now()), Some(r.net.now().wrapping_add(zigbee::stack::MAX_SLEEP_MS)));
    assert_eq!(r.results().len(), 1);
}

#[test]
fn asking_again_while_scanning_counts_the_rounds_anew() {
    let mut r = Rig::new(Commissioning { scan_rounds: rounds(1), ..Commissioning::ON_REQUEST }, IDENTITY);
    r.net.coord.permit_join = false;
    r.stack.commission(Mode::Steering);
    r.run(16 * 140 / 2);
    r.stack.commission(Mode::Steering);
    assert_eq!(r.stack.state(), State::Scan);
    r.run_until(3 * ROUND_MS, "the procedure ended", |r| !r.results().is_empty());
    let requests = r.sent(0).iter().filter(|m| beacon_request(m)).count();
    assert_eq!(requests, 2 * 16, "the round under way, then the one asked for: {:?}", r.channels);
    assert_eq!(r.results(), [CommissioningStatus::NoNetwork]);
}

#[cfg(feature = "parent")]
#[test]
fn steering_while_already_joined_follows_the_on_network_procedure() {
    let mut r = Rig::waiting();
    r.stack.commission(Mode::Steering);
    r.joined();
    r.run(5_000);
    let asked = r.net.now();
    assert!(r.stack.is_on_a_network(), "BDB 8.2 step 1: bdbNodeIsOnANetwork is TRUE");
    r.stack.commission(Mode::Steering);
    assert_eq!(r.stack.commissioning_status(), CommissioningStatus::InProgress, "BDB 8.1 step 2");
    r.run(1_000);
    assert_eq!(r.opened(asked), [(MIN_COMMISSIONING_TIME_S, 1)], "BDB 8.1 step 3: Mgmt_Permit_Joining_req, at least bdbcMinCommissioningTime, TC significance");
    assert_eq!(r.stack.commissioning_status(), CommissioningStatus::Success, "BDB 8.1 step 5");
    assert_eq!(r.results(), [CommissioningStatus::Success, CommissioningStatus::Success]);
    assert!(r.sent(asked).iter().all(|m| !beacon_request(m)), "no scan: the node stays on its network");
    assert!(permits_joining(&mut r), "BDB 8.1 step 4: the router lets others in");
    r.run(MIN_COMMISSIONING_TIME_S as u32 * 1000 - 2_000);
    assert!(permits_joining(&mut r));
    r.run(2_000);
    assert!(!permits_joining(&mut r), "for bdbcMinCommissioningTime");
}

#[cfg(feature = "parent")]
fn permits_joining(r: &mut Rig) -> bool {
    let probe = r.net.air.borrow_mut().add_port(0x00AB_CDEF_0000_0001);
    let channel = r.stack.channel();
    r.net.air.borrow_mut().ports[probe].channel = channel;
    let since = r.net.now();
    r.net.air.borrow_mut().transmit(probe, &[0x03, 0x08, 0x5A, 0xFF, 0xFF, 0xFF, 0xFF, 0x07]);
    r.run(50);
    r.net.air.borrow_mut().ports[probe].powered = false;
    let beacons: Vec<Vec<u8>> = r.sent(since).into_iter().filter(|m| m[0] & 7 == 0).collect();
    assert_eq!(beacons.len(), 1);
    let (h, at) = mac::Header::parse(&beacons[0]).unwrap();
    mac::Beacon::parse(&h, &beacons[0][at..]).unwrap().permit_join
}

#[test]
fn a_failed_link_key_exchange_ends_with_tclk_ex_failure_and_off_the_network() {
    let mut fails_at = vec![];
    for max in [1u8, 3] {
        let mut r = Rig::new(Commissioning { tclk_attempts_max: max, ..Commissioning::ON_REQUEST }, IDENTITY);
        r.net.coord.mute_key_exchange = true;
        r.stack.commission(Mode::Steering);
        r.run_until(10_000, "up", |r| r.stack.state() == State::Up);
        let up = r.net.now();
        assert!(r.stack.is_on_a_network(), "BDB 8.2 step 11");
        r.run_until(40_000, "the exchange failed", |r| !r.results().is_empty());
        assert_eq!(r.results(), [CommissioningStatus::TclkExFailure], "BDB 8.2 step 12");
        assert_eq!(r.stack.tclk_attempts(), max);
        r.run(100);
        assert!(!r.stack.is_on_a_network(), "the node left: bdbNodeIsOnANetwork is FALSE");
        assert_eq!((r.stack.state(), r.stack.commissioning_status()), (State::Down, CommissioningStatus::TclkExFailure));
        fails_at.push(r.net.now() - up);
        let left = r.net.now();
        r.run(30_000);
        assert!(r.sent(left).is_empty(), "and it waits to be asked again");
    }
    let wait = zigbee::stack::bdb::TC_LINK_KEY_EXCHANGE_TIMEOUT_MS;
    assert!(fails_at[0] < 2 * wait && fails_at[1] >= 3 * wait, "one request key, then three, each waited for bdbcTCLinkKeyExchangeTimeout: {fails_at:?}");
}

#[test]
fn the_join_link_key_type_tells_default_distributed_and_install_code_apart() {
    let installed = zigbee::stack::Identity { install_code: Some(CODE), ..IDENTITY };
    for (identity, key, kind) in [
        (IDENTITY, TCLK, JoinLinkKey::DefaultGlobal),
        (IDENTITY, DISTRIBUTED_LINK_KEY, JoinLinkKey::Distributed),
        (installed, zigbee::crypto::install_code_key(&CODE), JoinLinkKey::InstallCode),
    ] {
        let mut r = Rig::new(Commissioning::ON_REQUEST, identity);
        r.net.coord.join_key = key;
        assert_eq!(r.stack.join_link_key_type(), None);
        r.stack.commission(Mode::Steering);
        r.run_until(20_000, "up", |r| r.stack.state() == State::Up);
        assert_eq!(r.stack.join_link_key_type(), Some(kind), "BDB 8.2 step 9, Table 6");
        r.run(10_000);
        assert_eq!(r.stack.join_link_key_type(), Some(kind), "the APS frames after the join change nothing");
        r.stack.leave();
        r.run(100);
        assert_eq!((r.stack.state(), r.stack.join_link_key_type()), (State::Down, None), "forgotten with the network");
    }
}

#[cfg(feature = "router")]
#[test]
fn being_on_a_network_outlives_a_restart_but_the_join_link_key_type_does_not() {
    let mut r = Rig::waiting();
    r.stack.commission(Mode::Steering);
    r.joined();
    assert_eq!(r.stack.join_link_key_type(), Some(JoinLinkKey::DefaultGlobal));
    let hal = SimHal { air: r.net.air.clone(), id: r.port, bx: Box::new(zigbee::BlackBox::EMPTY) };
    r.stack = Stack::with(hal, IDENTITY.node(), |_| Button { config: Commissioning::ON_REQUEST, results: vec![] });
    assert_eq!((r.stack.state(), r.stack.join_link_key_type()), (State::Up, None));
    assert!(r.stack.is_on_a_network(), "BDB 6.9: bdbNodeIsOnANetwork survives the reset");
}

#[test]
fn in_the_install_code_mode_a_network_key_under_the_default_key_is_refused() {
    let installed = zigbee::stack::Identity { install_code: Some(CODE), ..IDENTITY };
    let only = Commissioning { install_code_only: true, scan_rounds: rounds(1), ..Commissioning::ON_REQUEST };
    for (key, joins) in [(TCLK, false), (DISTRIBUTED_LINK_KEY, false), (zigbee::crypto::install_code_key(&CODE), true)] {
        let mut r = Rig::new(only, installed);
        r.net.coord.join_key = key;
        r.stack.commission(Mode::Steering);
        r.run_until(30_000, "the procedure ended", |r| !r.results().is_empty());
        let want = if joins { CommissioningStatus::Success } else { CommissioningStatus::NoNetwork };
        assert_eq!(r.results(), [want], "BDB 6.4: only networks that require the install code");
    }
    let mut r = Rig::new(Commissioning { install_code_only: false, ..only }, installed);
    r.stack.commission(Mode::Steering);
    r.joined();
    assert_eq!(r.stack.join_link_key_type(), Some(JoinLinkKey::DefaultGlobal), "by default any network that gives a key (BDB 6.4)");
}

#[test]
fn a_channel_set_of_the_application_is_scanned_primary_channels_first() {
    let sets = Commissioning { primary_channels: 1 << 25 | 1 << 15, secondary_channels: 1 << 26 | 1 << 12 | 1 << 15, scan_rounds: rounds(1), ..Commissioning::ON_REQUEST };
    let mut r = Rig::new(sets, IDENTITY);
    r.net.coord.permit_join = false;
    r.stack.commission(Mode::Steering);
    r.run_until(ROUND_MS, "the procedure ended", |r| !r.results().is_empty());
    assert_eq!(r.channels, [15, 25, 12, 26]);
    assert_eq!(r.stack.channel(), 15, "down on the first channel of the sets");
}

#[test]
fn a_network_on_a_primary_channel_is_joined_before_the_others_are_scanned() {
    let mut r = Rig::new(Commissioning { primary_channels: 1 << 11, secondary_channels: 1 << 12 | 1 << 13, ..Commissioning::ON_REQUEST }, IDENTITY);
    r.stack.commission(Mode::Steering);
    r.joined();
    assert_eq!(r.channels, [11]);
}

#[test]
fn the_bulb_policy_keeps_scanning_as_before() {
    let mut net = Net::new();
    net.coord.permit_join = false;
    let n = net.add_node();
    let id = net.nodes[n].id;
    assert_eq!(net.nodes[n].stack.app().commissioning(), Commissioning::AUTO);
    assert_eq!((Commissioning::AUTO.start, Commissioning::AUTO.scan_rounds), (Start::Auto, None));
    assert_eq!(net.nodes[n].stack.commissioning_status(), CommissioningStatus::InProgress, "steering from the start");
    net.run(12 * ROUND_MS);
    let requests = net.sent_by(id, 0).iter().filter(|m| beacon_request(m)).count();
    assert!(requests > 10 * 16, "more rounds than any limit: {requests}");
    assert_eq!(net.nodes[n].stack.commissioning_status(), CommissioningStatus::InProgress);
    net.coord.permit_join = true;
    net.run_until(2 * ROUND_MS, "joined", |net| net.nodes[n].stack.state() == State::Up);
    net.run(1_000);
    assert_eq!(net.nodes[n].stack.commissioning_status(), CommissioningStatus::Success);
    assert_eq!(net.nodes[n].stack.join_link_key_type(), Some(JoinLinkKey::DefaultGlobal));
    net.nodes[n].stack.leave();
    net.run(1);
    assert_eq!(net.nodes[n].stack.commissioning_status(), CommissioningStatus::InProgress, "after leaving it steers again by itself");
    let left = net.now();
    net.run(ROUND_MS);
    assert!(net.sent_by(id, left).iter().any(|m| beacon_request(m)));
}

#[test]
fn under_auto_a_limit_of_rounds_ends_steering_too() {
    let mut r = Rig::new(Commissioning { scan_rounds: rounds(1), ..Commissioning::AUTO }, IDENTITY);
    r.net.coord.permit_join = false;
    assert_eq!(r.stack.commissioning_status(), CommissioningStatus::InProgress, "steering from the start");
    r.run_until(ROUND_MS, "the procedure ended", |r| !r.results().is_empty());
    assert_eq!(r.results(), [CommissioningStatus::NoNetwork]);
    let ended = r.net.now();
    r.run(30_000);
    assert!(r.sent(ended).is_empty(), "no round after the last, under Auto too");
    assert_eq!((r.stack.commissioning_status(), r.results().len()), (CommissioningStatus::NoNetwork, 1));
}

#[test]
fn a_rejoin_without_the_network_key_keeps_the_join_link_key_type_of_the_join() {
    let mut net = Net::new();
    net.identity = zigbee::stack::Identity { install_code: Some(CODE), ..IDENTITY };
    net.coord.join_key = zigbee::crypto::install_code_key(&CODE);
    let n = net.join_node();
    let short = net.nodes[n].short();
    net.run(1_000);
    assert_eq!(net.nodes[n].stack.join_link_key_type(), Some(JoinLinkKey::InstallCode));
    net.coord.key = [0x6A; 16];
    net.coord.key_seq = 7;
    for _ in 0..6 {
        net.coord.zcl(short, 0x0006, 0x00, 0x00, &[0x00, 0x00]);
        net.run(100);
    }
    net.run_until(60_000, "rejoined under the new key", |net| !net.coord.rejoins.is_empty() && net.nodes[n].stack.state() == State::Up);
    net.run(1_000);
    assert_eq!(net.coord.rejoins.iter().map(|r| r.1).collect::<Vec<bool>>(), [false], "a Trust Center rejoin: the key came under the link key of the exchange");
    let seq = net.coord.zcl(short, 0x0006, 0x01, 0x01, &[]);
    net.run(100);
    assert_eq!(net.coord.last_zcl(short, 0x0006, 0x0B).unwrap(), vec![0x18, seq, 0x0B, 0x01, 0x00], "back on the network");
    assert_eq!(net.nodes[n].stack.join_link_key_type(), Some(JoinLinkKey::InstallCode), "BDB 5.3.7: the key of the join");
}
