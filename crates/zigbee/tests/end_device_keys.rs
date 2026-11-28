use crate::sim::leap::{self, Polling};
use crate::sim::*;
use zigbee::aes::Aes128;
use zigbee::hal::{Hal, NvItem};
use zigbee::mac::{self, Role};
use zigbee::nwk;
use zigbee::stack::bdb::{LINK_KEY_SESSIONS_MAX, TC_LINK_KEY_EXCHANGE_TIMEOUT_MS, TRUST_CENTER_REJOIN_SESSIONS_MAX};
#[cfg(feature = "sleepy")]
use zigbee::stack::{Holder, PollRate};
use zigbee::stack::{Application, Attr, AttrInfo, Commissioning, CommissioningStatus, Cx, Endpoint, Event, JoinLinkKey, Mode, NodeInfo, Stack, State, Status, ZclCommand};
use zigbee::util::Long;

const EXT: u64 = 0x00124B00_0000_5EC5;
const AWAKE: Role = Role::EndDevice { rx_on_when_idle: true };
#[cfg(feature = "sleepy")]
const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };
#[cfg(feature = "sleepy")]
const ROLE: Role = SLEEPY;
#[cfg(not(feature = "sleepy"))]
const ROLE: Role = AWAKE;
const ON_OFF: u16 = 0x0006;
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: 1, profile: 0x0104, device_id: 0x0402, device_version: 0, in_clusters: &[0x0000], out_clusters: &[ON_OFF] }];
const CODE: [u8; 16] = [0x83, 0xFE, 0xD3, 0x40, 0x7A, 0x93, 0x97, 0x23, 0xA5, 0xC6, 0x39, 0xB2, 0x69, 0x16, 0xD5, 0x05];
const NEW_KEY: [u8; 16] = [0x5E, 0xC0, 0x5E, 0xC1, 0x5E, 0xC2, 0x5E, 0xC3, 0x5E, 0xC4, 0x5E, 0xC5, 0x5E, 0xC6, 0x5E, 0xC7];
const NEWER_KEY: [u8; 16] = [0x6E, 0xC0, 0x6E, 0xC1, 0x6E, 0xC2, 0x6E, 0xC3, 0x6E, 0xC4, 0x6E, 0xC5, 0x6E, 0xC6, 0x6E, 0xC7];
const KEY_WAIT_MS: u32 = 5_000;
const REJOIN_WAIT_MS: u32 = 2_000;
const SHORT_RETRIES: Commissioning = Commissioning { rejoin_interval_ms: 10_000, max_rejoin_interval_ms: 40_000, ..Commissioning::ON_REQUEST };
const DEVICE_ANNCE: u16 = 0x0013;
const NODE_DESC_REQ: u16 = 0x0002;
#[cfg(feature = "sleepy")]
const VERIFY_KEY: u8 = 0x0F;
const REMOVE_DEVICE: u8 = 0x07;
#[cfg(feature = "sleepy")]
const SLOW_MS: u32 = 5_000;
#[cfg(feature = "sleepy")]
const FAST_MS: u32 = 1_000;
#[cfg(feature = "sleepy")]
const RATE: PollRate = PollRate { long_ms: SLOW_MS, short_ms: FAST_MS };

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    Rejoined,
    Failed(u32),
    LinkKey(bool),
    Unpaired,
    Unanswered,
}

struct Sensor {
    config: Commissioning,
    told: Vec<(u32, Told)>,
    results: Vec<CommissioningStatus>,
}

impl Application for Sensor {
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

    fn event<H: Hal>(&mut self, cx: &mut Cx<'_, H>, event: Event<'_>) {
        let told = match event {
            Event::Rejoined => Told::Rejoined,
            Event::RejoinFailed { retry_in_ms } => Told::Failed(retry_in_ms),
            Event::LinkKeyExchange { ok } => Told::LinkKey(ok),
            Event::NeedsCommissioning => Told::Unpaired,
            Event::Unanswered { .. } => Told::Unanswered,
            _ => return,
        };
        self.told.push((cx.now(), told));
    }
}

#[derive(Debug, Clone)]
struct Sent {
    at: u32,
    nwk: nwk::Header,
    key_seq: Option<u8>,
    payload: Option<Vec<u8>>,
}

impl Sent {
    fn command(&self) -> Option<u8> {
        self.payload.as_ref().filter(|_| self.nwk.frame_type == nwk::FRAME_CMD).and_then(|p| p.first().copied())
    }

    fn zdo(&self) -> Option<u16> {
        let p = self.payload.as_ref().filter(|p| self.nwk.frame_type == nwk::FRAME_DATA && p.len() >= 8 && p[0] & 3 == 0 && p[1] == 0)?;
        (p[4..6] == [0, 0]).then(|| u16::from_le_bytes([p[2], p[3]]))
    }

    fn aps_command(&self) -> Option<Option<u8>> {
        let p = self.payload.as_ref().filter(|p| self.nwk.frame_type == nwk::FRAME_DATA && p.first().is_some_and(|fc| fc & 3 == 1))?;
        Some(if p[0] & 0x20 != 0 { None } else { p.get(2).copied() })
    }
}

type Built = Stack<SimHal, Sensor>;

struct Rig {
    net: Net,
    port: usize,
    node: NodeInfo,
    config: Commissioning,
    stack: Built,
}

impl Rig {
    fn new(node: NodeInfo, config: Commissioning) -> Rig {
        let mut net = Net::new();
        let port = net.air.borrow_mut().add_port(EXT);
        let coord = net.coord.id;
        net.link(port, coord, 255);
        net.coord.holds_for_sleepy = true;
        let stack = Rig::stack(&net, port, node, config);
        Rig { net, port, node, config, stack }
    }

    fn node(role: Role) -> NodeInfo {
        NodeInfo { role, mains_powered: role == AWAKE, ..IDENTITY.node() }
    }

    fn with_code(role: Role) -> NodeInfo {
        NodeInfo { install_code: Some(CODE), ..Rig::node(role) }
    }

    fn stack(net: &Net, port: usize, node: NodeInfo, config: Commissioning) -> Built {
        let hal = SimHal { air: net.air.clone(), id: port, bx: Box::new(zigbee::BlackBox::EMPTY) };
        Stack::with(hal, node, |_| Sensor { config, told: vec![], results: vec![] })
    }

    fn joined(node: NodeInfo, config: Commissioning, setup: impl FnOnce(&mut Net)) -> Rig {
        let mut r = Rig::new(node, config);
        setup(&mut r.net);
        r.steer();
        r.run_until(60_000, "joined", |r| !r.stack.app().results.is_empty());
        assert_eq!(r.stack.app().results, [CommissioningStatus::Success]);
        r.run(1_000);
        r
    }

    fn steer(&mut self) {
        self.stack.commission(Mode::Steering);
    }

    fn restart(&mut self) -> u32 {
        self.net.air.borrow_mut().ports[self.port].queue.clear();
        self.stack = Rig::stack(&self.net, self.port, self.node, self.config);
        self.net.now() + 1
    }

    fn idle(&self, now: u32) -> bool {
        let queued = !self.net.air.borrow().ports[self.port].queue.is_empty();
        !queued && !self.stack.wants_poll() && self.stack.next_deadline(now) != Some(now)
    }

    fn seen(&self) -> (String, usize, u32) {
        let mut state = String::new();
        self.stack.dump_state(&mut state).unwrap();
        let air = self.net.air.borrow();
        (state, air.log.iter().filter(|e| e.1 == self.port).count(), air.ports[self.port].nv_writes)
    }

    fn run(&mut self, ms: u32) {
        for _ in 0..ms {
            self.net.run(1);
            let now = self.net.now();
            match leap::polling() {
                Polling::Every => self.stack.step(),
                Polling::Leaping | Polling::Jumping if self.idle(now) => {}
                Polling::Leaping | Polling::Jumping => self.stack.step(),
                Polling::Watched if self.idle(now) => {
                    let (before, deadline) = (self.seen(), self.stack.next_deadline(now));
                    self.stack.step();
                    assert!(self.seen() == before, "a step at {now} before the deadline {deadline:?} changed the stack");
                    assert_eq!(self.stack.next_deadline(now), deadline, "a step at {now} moved the deadline");
                }
                Polling::Watched => self.stack.step(),
            }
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

    fn sent(&self, since: u32) -> Vec<Sent> {
        let air = self.net.air.borrow();
        let mut out = vec![];
        for (at, _, mpdu) in air.log.iter().filter(|e| e.1 == self.port && e.0 >= since) {
            let Some((mh, off)) = mac::Header::parse(mpdu).filter(|(h, _)| h.frame_type == mac::FRAME_DATA) else {
                continue;
            };
            let p = &mpdu[off..];
            let Some((h, hl)) = nwk::Header::parse(p) else {
                continue;
            };
            let _ = mh;
            if !h.security {
                out.push(Sent { at: *at, nwk: h, key_seq: None, payload: Some(p[hl..].to_vec()) });
                continue;
            }
            let Some(aux) = nwk::parse_aux(p, hl) else {
                continue;
            };
            let payload = [NWK_KEY, NEW_KEY, NEWER_KEY].iter().find_map(|key| {
                let mut frame = p.to_vec();
                nwk::unsecure(&Aes128::new(key), &aux, &mut frame, hl).map(|len| frame[hl + nwk::AUX_LEN..hl + nwk::AUX_LEN + len].to_vec())
            });
            out.push(Sent { at: *at, nwk: h, key_seq: Some(aux.key_seq), payload });
        }
        out
    }

    fn rejoin_requests(&self, since: u32) -> Vec<(u32, bool)> {
        self.sent(since).into_iter().filter(|s| s.command() == Some(nwk::CMD_REJOIN_REQUEST)).map(|s| (s.at, s.nwk.security)).collect()
    }

    fn zdo_sent(&self, since: u32, cluster: u16) -> Vec<Sent> {
        self.sent(since).into_iter().filter(|s| s.zdo() == Some(cluster)).collect()
    }

    fn aps_commands(&self, since: u32) -> Vec<(u32, Option<u8>)> {
        self.sent(since).into_iter().filter_map(|s| s.aps_command().map(|c| (s.at, c))).collect()
    }

    #[cfg(feature = "sleepy")]
    fn polls(&self, since: u32) -> Vec<u32> {
        let air = self.net.air.borrow();
        let ours = air.log.iter().filter(|e| e.1 == self.port && e.0 >= since);
        let request = |f: &[u8]| mac::Header::parse(f).is_some_and(|(h, at)| h.frame_type == mac::FRAME_CMD && f.get(at) == Some(&mac::CMD_DATA_REQ));
        ours.filter(|e| request(&e.2)).map(|e| e.0).collect()
    }

    fn told(&self, since: u32) -> Vec<Told> {
        self.stack.app().told.iter().filter(|t| t.0 >= since).map(|t| t.1).collect()
    }

    fn network_record(&self) -> Vec<u8> {
        self.net.air.borrow().ports[self.port].nv[&NvItem::Network.id().get()].clone()
    }

    fn device(&mut self) -> &mut Device {
        self.net.coord.devices.iter_mut().find(|d| d.ext == EXT).unwrap()
    }

    fn remove_device_under(&mut self, link: [u8; 16]) {
        let mut body = vec![REMOVE_DEVICE];
        body.extend_from_slice(&EXT.to_le_bytes());
        let aps = self.net.coord.aps_command(&link, 0, &body);
        let short = self.stack.short_address();
        self.net.coord.nwk_data(short, &aps);
    }

    fn missed_key_change(&mut self, key: [u8; 16], seq: u8) {
        self.net.coord.use_key(&key, seq, false);
    }
}

#[test]
fn the_printed_install_code_matches_the_published_example() {
    let printed = zigbee::crypto::install_code_with_crc(&CODE);
    assert_eq!(printed[..16], CODE, "BDB 10.1.1: the 128-bit code first");
    assert_eq!(printed[16..], [0xC3, 0xB5], "then its CRC-16, as the groups of four digits print it: ...D505 C3B5");
}

#[test]
fn an_end_device_with_an_install_code_joins_a_trust_center_that_requires_it() {
    let key = zigbee::crypto::install_code_key(&CODE);
    let mut r = Rig::joined(Rig::with_code(ROLE), Commissioning::ON_REQUEST, |net| net.coord.join_key = key);
    assert_eq!(r.stack.join_link_key_type(), Some(JoinLinkKey::InstallCode), "BDB 8.2 step 9, 5.3.7: bdbNodeJoinLinkKeyType 0x02");
    let d = r.device();
    assert!(d.verified && d.tclk != key, "BDB 10.2.5: the exchange ran with the code's key as key A and ended with key B");
}

#[test]
fn an_end_device_with_an_install_code_still_joins_a_network_using_the_default_key() {
    let r = Rig::joined(Rig::with_code(ROLE), Commissioning::ON_REQUEST, |_| {});
    assert_eq!(r.stack.join_link_key_type(), Some(JoinLinkKey::DefaultGlobal), "BDB 6.4: a node without a switch of modes joins any network");
}

#[test]
fn with_install_codes_required_the_default_key_is_not_tried() {
    let only = Commissioning { install_code_only: true, scan_rounds: core::num::NonZeroU8::new(1), ..Commissioning::ON_REQUEST };
    let mut r = Rig::new(Rig::with_code(ROLE), only);
    r.steer();
    r.run_until(10_000, "associated", |r| r.stack.state() == State::WaitKey);
    let associated = r.net.now();
    r.run_until(KEY_WAIT_MS + 10, "the key given up", |r| r.stack.state() != State::WaitKey);
    assert_eq!(r.net.now() - associated, KEY_WAIT_MS, "the Transport Key under the default key stays unread and the join ends in apsSecurityTimeOutPeriod (BDB 8.2 step 10)");
    r.run_until(60_000, "the procedure ended", |r| !r.stack.app().results.is_empty());
    assert_eq!(r.stack.app().results, [CommissioningStatus::NoNetwork], "BDB 6.4: only a network that requires the install code");
}

fn cold_start_after_a_missed_key(r: &mut Rig, key: [u8; 16], seq: u8) -> u32 {
    r.missed_key_change(key, seq);
    r.restart()
}

#[test]
fn a_trust_center_rejoin_before_the_link_key_exchange_uses_the_install_code_key() {
    let key = zigbee::crypto::install_code_key(&CODE);
    let mut r = Rig::joined(Rig::with_code(ROLE), SHORT_RETRIES, |net| {
        net.coord.join_key = key;
        net.coord.stack_revision = 20;
    });
    assert_eq!(r.device().tclk, key, "no exchange with a Trust Center of r20: the code's key is key A");
    let t = cold_start_after_a_missed_key(&mut r, NEW_KEY, 1);
    r.run_until(30_000, "up again", |r| r.stack.state() == State::Up);
    r.run(1_000);
    assert!(r.rejoin_requests(t).iter().any(|q| !q.1), "a Trust Center rejoin");
    let announced = r.zdo_sent(t, DEVICE_ANNCE);
    assert_eq!(announced.iter().map(|s| s.key_seq).collect::<Vec<_>>(), [Some(1)], "the network key taken under the key of the install code");
}

#[test]
fn after_the_exchange_a_key_under_the_install_code_is_refused() {
    let key = zigbee::crypto::install_code_key(&CODE);
    let mut r = Rig::joined(Rig::with_code(ROLE), SHORT_RETRIES, |net| net.coord.join_key = key);
    let b = r.device().tclk;
    assert_ne!(b, key);
    r.device().tclk = key;
    let record = r.network_record();
    let t = cold_start_after_a_missed_key(&mut r, NEW_KEY, 1);
    r.run_until(30_000, "a session ended", |r| !r.told(t).is_empty());
    assert_eq!(r.told(t), [Told::Failed(10_000)], "BDB 10.2.3: after the exchange only key B is taken from the Trust Center");
    assert!(r.rejoin_requests(t).iter().any(|q| !q.1), "the Trust Center rejoin was answered under the code's key");
    assert_eq!((r.stack.state(), r.network_record()), (State::Rejoin, record), "the key under the install code changed nothing");
    r.device().tclk = b;
    r.run_until(20_000, "up under key B", |r| r.stack.state() == State::Up);
}

#[cfg(feature = "sleepy")]
fn sleepy_joined(config: Commissioning, setup: impl FnOnce(&mut Net)) -> Rig {
    let mut r = Rig::new(Rig::node(SLEEPY), config);
    r.stack.set_poll(RATE);
    setup(&mut r.net);
    r.steer();
    r.run_until(60_000, "joined", |r| !r.stack.app().results.is_empty());
    r
}

#[cfg(feature = "sleepy")]
#[test]
fn a_sleepy_device_polls_fast_from_the_node_descriptor_request_to_the_confirm_key() {
    let mut r = Rig::new(Rig::node(SLEEPY), Commissioning::ON_REQUEST);
    r.stack.set_poll(RATE);
    r.steer();
    r.run_until(10_000, "up", |r| r.stack.state() == State::Up);
    r.stack.release(Holder::Commissioning);
    r.run_until(30_000, "the exchange ended", |r| !r.stack.app().results.is_empty());
    let confirmed = r.net.now();
    assert_eq!(r.stack.app().results, [CommissioningStatus::Success]);
    assert!(r.net.coord.devices.iter().any(|d| d.ext == EXT && d.verified));
    let asked = r.zdo_sent(0, NODE_DESC_REQ)[0].at;
    let polls = r.polls(asked);
    let during: Vec<u32> = polls.iter().copied().filter(|&at| at <= confirmed).collect();
    let gaps: Vec<u32> = [asked].iter().chain(&during).collect::<Vec<_>>().windows(2).map(|w| w[1] - w[0]).collect();
    assert!(during.len() >= 3 && gaps.iter().all(|&g| g <= FAST_MS), "BDB 6.8: fast polls while the Node_Desc_rsp, the Transport Key and the Confirm Key are awaited: {gaps:?}");
    r.run(4 * SLOW_MS);
    let after: Vec<u32> = r.polls(confirmed + FAST_MS + 1);
    let gaps: Vec<u32> = after.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(!gaps.is_empty() && gaps.iter().all(|&g| g == SLOW_MS), "and slow again after the Confirm Key: {gaps:?}");
}

#[cfg(feature = "sleepy")]
#[test]
fn an_answer_is_polled_for_at_least_every_three_seconds_whatever_the_fast_rate() {
    let mut r = Rig::new(Rig::node(SLEEPY), Commissioning::ON_REQUEST);
    r.stack.set_poll(PollRate { long_ms: 20_000, short_ms: 7_000 });
    r.steer();
    r.run_until(10_000, "up", |r| r.stack.state() == State::Up);
    r.stack.release(Holder::Commissioning);
    r.run_until(30_000, "the exchange ended", |r| !r.stack.app().results.is_empty());
    assert_eq!(r.stack.app().results, [CommissioningStatus::Success], "BDB 6.8: the answers fetched before the parent drops them after 7.68 s");
    let asked = r.zdo_sent(0, NODE_DESC_REQ)[0].at;
    let polls = r.polls(asked);
    let during: Vec<u32> = polls.iter().copied().filter(|&at| at <= r.net.now()).collect();
    let gaps: Vec<u32> = [asked].iter().chain(&during).collect::<Vec<_>>().windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.iter().all(|&g| g <= 3_000), "at least every 3 s while it waits, though the application's fast rate is 7 s: {gaps:?}");
}

#[cfg(feature = "sleepy")]
#[test]
fn each_stage_is_tried_three_times_five_seconds_apart_then_fails() {
    type Stage = (&'static str, fn(&mut Net), fn(&Rig) -> Vec<u32>);
    let stages: [Stage; 3] = [
        ("Node_Desc_req", |net| net.coord.mute_node_desc = true, |r| r.zdo_sent(0, NODE_DESC_REQ).iter().map(|s| s.at).collect()),
        ("Request Key", |net| net.coord.mute_key_exchange = true, |r| r.aps_commands(0).iter().filter(|c| c.1.is_none()).map(|c| c.0).collect()),
        ("Verify Key", |net| net.coord.mute_verify_key = true, |r| r.aps_commands(0).iter().filter(|c| c.1 == Some(VERIFY_KEY)).map(|c| c.0).collect()),
    ];
    for (name, mute, sends) in stages {
        let mut r = sleepy_joined(Commissioning::ON_REQUEST, mute);
        let at = sends(&r);
        assert_eq!(r.stack.app().results, [CommissioningStatus::TclkExFailure], "{name}: BDB 8.2 step 12");
        assert_eq!(at.len(), 3, "{name}: bdbTCLinkKeyExchangeAttemptsMax (BDB 10.2.5)");
        assert_eq!(at.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>(), [TC_LINK_KEY_EXCHANGE_TIMEOUT_MS; 2], "{name}: bdbcTCLinkKeyExchangeTimeout between the tries");
        let failed = r.stack.app().told.iter().len();
        assert_eq!(failed, 0, "{name}: in the steering the result is the commissioning status, no event");
        r.run(100);
        assert!(!r.stack.is_on_a_network(), "{name}: left after the last try");
    }
}

#[cfg(feature = "sleepy")]
#[test]
fn a_trust_center_before_revision_21_needs_no_new_key() {
    let r = sleepy_joined(Commissioning::ON_REQUEST, |net| net.coord.stack_revision = 20);
    assert_eq!(r.stack.app().results, [CommissioningStatus::Success], "BDB 10.2.5 step 5");
    assert_eq!(r.zdo_sent(0, NODE_DESC_REQ).len(), 1);
    assert!(r.aps_commands(0).is_empty(), "no Request Key to a Trust Center of r20");
}

#[cfg(feature = "sleepy")]
#[test]
fn a_battery_swap_between_the_new_key_and_its_confirmation_resumes_with_verify_key() {
    let long = Commissioning { tclk_attempts_max: 10, ..SHORT_RETRIES };
    let mut r = Rig::new(Rig::node(SLEEPY), long);
    r.stack.set_poll(RATE);
    r.net.coord.mute_verify_key = true;
    r.steer();
    r.run_until(30_000, "the first Verify Key", |r| r.aps_commands(0).iter().any(|c| c.1 == Some(VERIFY_KEY)));
    let t = r.restart();
    r.net.coord.mute_verify_key = false;
    r.run_until(20_000, "the exchange ended", |r| !r.told(t).iter().all(|&t| t == Told::Rejoined));
    let commands = r.aps_commands(t);
    assert_eq!(commands.first().map(|c| c.1), Some(Some(VERIFY_KEY)), "the key B kept in NV is verified first, no new Request Key: {commands:?}");
    assert!(commands[0].0 > r.rejoin_requests(t)[0].0, "after the rejoin (SEC-04)");
    assert_eq!(r.told(t), [Told::Rejoined, Told::LinkKey(true)], "the Confirm Key under key B taken, told to the application");
    assert!(r.device().verified);
}

#[cfg(feature = "sleepy")]
fn waiting_for_the_confirmation() -> Rig {
    let long = Commissioning { tclk_attempts_max: 10, ..SHORT_RETRIES };
    let mut r = Rig::new(Rig::node(SLEEPY), long);
    r.stack.set_poll(RATE);
    r.net.coord.mute_verify_key = true;
    r.steer();
    r.run_until(30_000, "the first Verify Key", |r| r.aps_commands(0).iter().any(|c| c.1 == Some(VERIFY_KEY)));
    r
}

#[cfg(feature = "sleepy")]
#[test]
fn the_old_link_key_still_decrypts_until_the_new_one_is_confirmed() {
    let mut r = waiting_for_the_confirmation();
    r.remove_device_under(TCLK);
    r.run_until(2 * FAST_MS, "the node removed", |r| r.stack.state() == State::Down);
    assert!(!r.stack.is_on_a_network(), "BDB 10.2.5 step 11: key A is valid until key B is verified");
}

#[cfg(feature = "sleepy")]
#[test]
fn after_confirmation_the_old_link_key_is_refused() {
    let mut r = sleepy_joined(Commissioning::ON_REQUEST, |_| {});
    let b = r.device().tclk;
    assert_ne!(b, TCLK);
    r.remove_device_under(TCLK);
    r.run(3 * SLOW_MS);
    assert_eq!(r.stack.state(), State::Up, "BDB 10.2.3: an APS command of the Trust Center under key A is ignored");
    r.remove_device_under(b);
    r.run_until(2 * SLOW_MS, "the node removed", |r| r.stack.state() == State::Down);
}

#[cfg(feature = "sleepy")]
#[test]
fn a_confirm_key_with_a_restarted_counter_is_accepted() {
    let mut r = sleepy_joined(Commissioning::ON_REQUEST, |net| {
        net.coord.aps_fc = 1_000;
        net.coord.restart_link_key_counter = true;
    });
    assert_eq!(r.stack.app().results, [CommissioningStatus::Success], "BDB 10.2.5 step 9: the incoming counter of the entry starts again");
    let b = r.device().tclk;
    r.remove_device_under(b);
    r.run_until(2 * SLOW_MS, "the node removed", |r| r.stack.state() == State::Down);
}

#[cfg(feature = "sleepy")]
#[test]
fn an_identical_new_key_fails_the_exchange() {
    let r = sleepy_joined(Commissioning::ON_REQUEST, |net| net.coord.same_link_key = true);
    assert_eq!(r.stack.app().results, [CommissioningStatus::TclkExFailure], "BDB 10.2.5 step 9: key B the same as key A");
}

#[test]
fn an_unsolicited_link_key_of_the_trust_center_is_not_taken() {
    let mut r = Rig::joined(Rig::node(ROLE), Commissioning::ON_REQUEST, |_| {});
    let b = r.device().tclk;
    let mut body = vec![0x05, 0x04];
    body.extend_from_slice(&NEW_KEY);
    body.extend_from_slice(&EXT.to_le_bytes());
    body.extend_from_slice(&COORD_EXT.to_le_bytes());
    let aps = r.net.coord.aps_command(&b, 2, &body);
    let short = r.stack.short_address();
    r.net.coord.nwk_data(short, &aps);
    let t = r.net.now();
    r.run(10_000);
    assert!(r.aps_commands(t).is_empty(), "BDB 10.2.6: outside the exchange no Verify Key for a key nobody asked for");
    r.remove_device_under(b);
    r.run_until(12_000, "the node removed", |r| r.stack.state() == State::Down);
}

#[test]
fn a_link_key_exchange_that_fails_after_each_start_is_given_up() {
    let mut r = Rig::new(Rig::node(ROLE), SHORT_RETRIES);
    r.net.coord.mute_key_exchange = true;
    r.steer();
    r.run_until(20_000, "the first Request Key", |r| !r.aps_commands(0).is_empty());
    let (mut slot, mut tries) = (None, vec![]);
    for _ in 0..=LINK_KEY_SESSIONS_MAX {
        let t = r.net.now() + 1;
        r.net.air.borrow_mut().ports[r.port].queue.clear();
        let hal = SimHal { air: r.net.air.clone(), id: r.port, bx: Box::new(zigbee::BlackBox::EMPTY) };
        let s = Stack::with_in(&mut slot, hal, r.node, |_| Sensor { config: SHORT_RETRIES, told: vec![], results: vec![] });
        for _ in 0..(5_000 + 3 * TC_LINK_KEY_EXCHANGE_TIMEOUT_MS) {
            r.net.run(1);
            s.step();
        }
        let asked = r.sent(t).iter().filter(|s| s.aps_command() == Some(None) || s.zdo() == Some(NODE_DESC_REQ)).count();
        let told: Vec<Told> = s.app().told.iter().filter(|e| e.0 >= t).map(|e| e.1).collect();
        tries.push((asked, told));
    }
    let failed = (4, vec![Told::Rejoined, Told::LinkKey(false)]);
    let sessions = LINK_KEY_SESSIONS_MAX as usize;
    assert_eq!(tries[..sessions], vec![failed; sessions], "each start the Node_Desc_req and three Request Keys, then the application is told");
    assert_eq!(tries[sessions], (0, vec![Told::Rejoined]), "until the count of sessions in RAM gives the exchange up until the power is lost; the node stays with key A (BDB 10.2.5, SEC-03)");
}

#[cfg(feature = "sleepy")]
fn sleepy_up(config: Commissioning) -> Rig {
    let r = sleepy_joined(config, |_| {});
    assert_eq!(r.stack.app().results, [CommissioningStatus::Success]);
    r
}

#[cfg(feature = "sleepy")]
#[test]
fn a_lost_parent_is_answered_with_a_secured_rejoin_first() {
    let mut r = sleepy_up(SHORT_RETRIES);
    r.stack.release(Holder::Commissioning);
    let coord = r.net.coord.id;
    r.net.air.borrow_mut().ports[coord].powered = false;
    let t = r.net.now();
    r.run_until(20 * SLOW_MS, "two sessions ended", |r| r.told(t).len() == 2);
    assert_eq!(r.told(t), [Told::Failed(10_000), Told::Failed(20_000)]);
    let asked = r.rejoin_requests(t);
    assert!(!asked.is_empty() && asked.iter().all(|q| q.1), "R22 4.6.3.3.1, BDB 7.1: secured first, and with nobody found by the scan no Trust Center rejoin: {asked:?}");
    r.net.air.borrow_mut().ports[coord].powered = true;
    r.run_until(60_000, "up again", |r| r.stack.state() == State::Up);
    assert!(r.rejoin_requests(t).iter().all(|q| q.1));
}

#[test]
fn when_no_secured_rejoin_is_answered_a_trust_center_rejoin_follows_in_a_centralized_network() {
    let mut r = Rig::joined(Rig::node(ROLE), SHORT_RETRIES, |_| {});
    let short = r.stack.short_address();
    let t = cold_start_after_a_missed_key(&mut r, NEW_KEY, 1);
    r.run_until(30_000, "up again", |r| r.stack.state() == State::Up);
    r.run(1_000);
    let asked = r.rejoin_requests(t);
    let secured = asked.iter().take_while(|q| q.1).count();
    assert!(secured >= 2 && asked[secured..].iter().all(|q| !q.1) && asked.len() > secured, "R22 4.7.3.10.2: the parent kept and the scan's, secured, then through the Trust Center: {asked:?}");
    let first = asked[secured].0;
    assert_eq!(first, asked[secured - 1].0 + REJOIN_WAIT_MS, "the Trust Center rejoin follows in the same session");
    let announced = r.zdo_sent(t, DEVICE_ANNCE);
    assert_eq!(announced.iter().map(|s| (s.key_seq, s.nwk.src)).collect::<Vec<_>>(), [(Some(1), short)], "R22 4.6.3.3.4: secured with the new network key in apsSecurityTimeOutPeriod");
    assert!(announced[0].at - first < KEY_WAIT_MS);
    assert_eq!(r.told(t), [Told::Rejoined]);
    assert!(r.sent(announced[0].at).iter().all(|s| s.key_seq == Some(1)), "and nothing under the old key after");
}

#[test]
fn in_a_distributed_network_no_unsecured_rejoin_is_ever_sent() {
    let mut r = Rig::joined(Rig::node(ROLE), SHORT_RETRIES, |net| {
        net.coord.tc_ext = u64::MAX;
        net.coord.join_key = DISTRIBUTED_LINK_KEY;
    });
    let t = cold_start_after_a_missed_key(&mut r, NEW_KEY, 1);
    r.run_until(60_000, "three sessions", |r| r.told(t).len() >= 3);
    let asked = r.rejoin_requests(t);
    assert!(asked.len() >= 6 && asked.iter().all(|q| q.1), "R22 4.6.3.3.2: a Trust Center rejoin only in a centralized network: {asked:?}");
}

#[test]
fn a_network_key_without_aps_encryption_after_a_rejoin_is_refused() {
    let mut r = Rig::joined(Rig::node(ROLE), SHORT_RETRIES, |_| {});
    let record = r.network_record();
    r.net.coord.send_key_in_the_clear = true;
    let t = cold_start_after_a_missed_key(&mut r, NEW_KEY, 1);
    r.run_until(30_000, "a session ended", |r| !r.told(t).is_empty());
    assert_eq!(r.told(t), [Told::Failed(10_000)], "R22 4.6.3.3.4: no network key without APS security");
    assert_eq!(r.network_record(), record);
}

#[test]
fn a_trust_center_that_stays_silent_ends_the_session_and_keeps_the_network_record() {
    let mut r = Rig::joined(Rig::node(ROLE), SHORT_RETRIES, |_| {});
    let record = r.network_record();
    r.net.coord.refuse_tc_rejoins = true;
    let t = cold_start_after_a_missed_key(&mut r, NEW_KEY, 1);
    r.run_until(30_000, "waiting for the key", |r| r.stack.state() == State::WaitKey);
    let answered = r.net.now();
    r.run_until(KEY_WAIT_MS + 1, "the wait ended", |r| r.stack.state() != State::WaitKey);
    let ended = r.net.now();
    assert_eq!(ended - answered, KEY_WAIT_MS, "R22 4.7.3.4: nothing comes, apsSecurityTimeOutPeriod ends the wait");
    assert_eq!((r.stack.state(), r.told(t)), (State::Rejoin, vec![Told::Failed(10_000)]), "and the session");
    assert_eq!(r.network_record(), record, "BDB 6.9: the Network record is kept");
    assert!(r.stack.is_on_a_network());
    r.run_until(20_000, "the next session", |r| r.rejoin_requests(ended).len() == 1);
    assert_eq!(r.rejoin_requests(ended)[0].0, ended + 10_000, "not before :Config_Rejoin_Interval");
}

#[test]
fn a_secured_rejoin_response_is_not_taken_while_a_trust_center_rejoin_waits() {
    let mut r = Rig::joined(Rig::node(ROLE), SHORT_RETRIES, |_| {});
    let short = r.stack.short_address();
    r.net.coord.ignore_rejoin = true;
    let t = cold_start_after_a_missed_key(&mut r, NEW_KEY, 1);
    r.run_until(30_000, "the Trust Center rejoin", |r| r.rejoin_requests(t).iter().any(|q| !q.1));
    r.net.coord.use_key(&NWK_KEY, 0, false);
    let mut h = r.net.coord.header(nwk::FRAME_CMD, short, 1);
    h.dst_ext = Some(EXT);
    let s = short.to_le_bytes();
    r.net.coord.nwk_send(h, &[nwk::CMD_REJOIN_RESPONSE, s[0], s[1], 0x00], None);
    r.net.coord.use_key(&NEW_KEY, 1, false);
    r.run(1_000);
    assert_eq!(r.stack.state(), State::Rejoin, "an answer under the old key to the unsecured request is no answer to it");
}

#[test]
fn sessions_back_off_and_reset_after_a_success() {
    let mut r = Rig::joined(Rig::node(ROLE), SHORT_RETRIES, |_| {});
    r.net.coord.refuse_tc_rejoins = true;
    let t = cold_start_after_a_missed_key(&mut r, NEW_KEY, 1);
    r.run_until(120_000, "three sessions failed", |r| r.told(t).len() == 3);
    assert_eq!(r.told(t), [Told::Failed(10_000), Told::Failed(20_000), Told::Failed(40_000)], "R22 2.5.4.5.5");
    r.net.coord.refuse_tc_rejoins = false;
    r.run_until(60_000, "up again", |r| r.stack.state() == State::Up);
    r.run(1_000);
    assert_eq!(r.told(t)[3..], [Told::Rejoined]);
    r.net.coord.refuse_tc_rejoins = true;
    r.missed_key_change(NEWER_KEY, 2);
    let t = r.net.now();
    for _ in 0..2 {
        send_to_the_device(&mut r);
        r.run(6_000);
    }
    r.run_until(120_000, "a session failed", |r| !r.told(t).is_empty());
    assert_eq!(r.told(t), [Told::Failed(10_000)], "after a success the wait starts over");
}

#[test]
fn no_verify_key_is_sent_after_a_rejoin() {
    let mut r = Rig::joined(Rig::node(ROLE), SHORT_RETRIES, |_| {});
    let t = cold_start_after_a_missed_key(&mut r, NEW_KEY, 1);
    r.run_until(30_000, "up again", |r| r.stack.state() == State::Up);
    r.run(3 * TC_LINK_KEY_EXCHANGE_TIMEOUT_MS);
    assert!(r.aps_commands(t).is_empty(), "R22 4.6.3.3: the verified link key needs no Verify Key after a Trust Center rejoin");
    assert!(r.zdo_sent(t, NODE_DESC_REQ).is_empty());
}

#[test]
fn trust_center_rejoins_with_a_key_never_verified_end_in_asking_for_commissioning() {
    let mut r = Rig::joined(Rig::node(ROLE), SHORT_RETRIES, |net| net.coord.stack_revision = 20);
    r.net.coord.refuse_tc_rejoins = true;
    let t = cold_start_after_a_missed_key(&mut r, NEW_KEY, 1);
    let sessions = TRUST_CENTER_REJOIN_SESSIONS_MAX as usize;
    r.run_until(200_000, "the sessions with a Trust Center rejoin", |r| r.told(t).iter().filter(|t| matches!(t, Told::Failed(_))).count() == sessions);
    let told = r.told(t);
    assert_eq!(told.last(), Some(&Told::Unpaired), "R22 Table 4-33: a Trust Center with allowRejoins FALSE never takes the default key back; the application is told once: {told:?}");
    assert_eq!(told.iter().filter(|t| **t == Told::Unpaired).count(), 1);
    let given_up = r.net.now() + 1;
    r.run_until(100_000, "two more sessions", |r| r.told(given_up).len() == 2);
    assert!(!r.rejoin_requests(given_up).is_empty() && r.rejoin_requests(given_up).iter().all(|q| q.1), "then secured rejoins only, with their back-off");
    assert!(!r.told(given_up).contains(&Told::Unpaired));
}

fn send_to_the_device(r: &mut Rig) {
    let short = r.stack.short_address();
    r.net.coord.zcl(short, ON_OFF, 0x01, 0x00, &[]);
}

#[cfg(feature = "sleepy")]
fn next_poll(r: &mut Rig) -> u32 {
    let before = r.polls(0).len();
    r.run_until(SLOW_MS + 1, "a poll", |r| r.polls(0).len() > before);
    r.net.now()
}

#[cfg(feature = "sleepy")]
fn slow_and_up(config: Commissioning) -> Rig {
    let mut r = sleepy_up(config);
    r.stack.release(Holder::Commissioning);
    r.run(2 * SLOW_MS);
    r
}

#[cfg(feature = "sleepy")]
#[test]
fn a_key_delivered_in_time_and_a_missed_switch_are_healed_by_the_first_frame_under_the_new_key() {
    let mut r = slow_and_up(SHORT_RETRIES);
    let short = r.stack.short_address();
    r.net.coord.transport_network_key(short, EXT, &NEW_KEY, 1, true);
    next_poll(&mut r);
    r.run(100);
    r.missed_key_change(NEW_KEY, 1);
    let t = r.net.now();
    send_to_the_device(&mut r);
    let fetched = next_poll(&mut r);
    r.run(3 * SLOW_MS);
    assert!(r.rejoin_requests(t).is_empty(), "R22 4.7.3.10.5: the key held switches without a rejoin");
    let sent = r.sent(fetched);
    assert!(!sent.is_empty() && sent.iter().all(|s| s.key_seq == Some(1)), "R22 4.7.3.10.6: after the switch nothing under the old key: {:?}", sent.iter().map(|s| s.key_seq).collect::<Vec<_>>());
}

#[cfg(feature = "sleepy")]
#[test]
fn a_missed_key_and_switch_end_in_a_trust_center_rejoin_within_two_polls() {
    let rare = Commissioning { rejoin_interval_ms: 60_000, max_rejoin_interval_ms: 120_000, ..Commissioning::ON_REQUEST };
    let mut r = slow_and_up(rare);
    for (key, seq) in [(NEW_KEY, 1), (NEWER_KEY, 2)] {
        r.missed_key_change(key, seq);
        let t = r.net.now();
        send_to_the_device(&mut r);
        let first = next_poll(&mut r);
        r.run(100);
        assert!(r.rejoin_requests(t).is_empty(), "one frame under an unknown key is not enough");
        send_to_the_device(&mut r);
        let second = next_poll(&mut r);
        assert_ne!(first, second);
        r.run_until(30_000, "up again", |r| r.stack.state() == State::Up && !r.rejoin_requests(t).is_empty());
        let asked = r.rejoin_requests(t);
        assert!(asked[0].0 > second && asked[0].0 < second + 100, "key {seq}: R22 4.7.3.10.2, at the second poll with a frame under a newer key, also soon after a session that brought a new key: {asked:?} {second}");
        assert!(asked.iter().any(|q| !q.1), "a Trust Center rejoin brings the key");
        let up = r.net.now();
        r.run(2 * SLOW_MS);
        assert!(r.sent(up).iter().all(|s| s.key_seq == Some(seq)));
    }
}

#[cfg(feature = "sleepy")]
#[test]
fn two_missed_key_changes_drop_the_stale_alternate_key() {
    let mut r = slow_and_up(SHORT_RETRIES);
    let short = r.stack.short_address();
    r.net.coord.transport_network_key(short, EXT, &NEW_KEY, 1, true);
    next_poll(&mut r);
    r.run(100);
    r.missed_key_change(NEWER_KEY, 2);
    let t = r.net.now();
    for _ in 0..2 {
        send_to_the_device(&mut r);
        next_poll(&mut r);
    }
    r.run_until(30_000, "up again", |r| r.stack.state() == State::Up && !r.rejoin_requests(t).is_empty());
    r.run(100);
    r.net.coord.use_key(&NEW_KEY, 1, false);
    send_to_the_device(&mut r);
    next_poll(&mut r);
    r.run(100);
    r.net.coord.use_key(&NEWER_KEY, 2, false);
    let before = r.net.now();
    r.stack.with_app(|_, cx| cx.aps_data(0x0000, 1, ON_OFF, 0x0104, 1, &[0x01, 0x01, 0x00]));
    r.run(100);
    let sent = r.sent(before);
    assert!(!sent.is_empty() && sent.iter().all(|s| s.key_seq == Some(2)), "R22 4.3.4.1: a key of number old + 1 is no longer held after a rejoin to old + 2, so its frame switches nothing: {:?}", sent.iter().map(|s| s.key_seq).collect::<Vec<_>>());
}

#[cfg(feature = "sleepy")]
#[test]
fn an_unknown_older_key_number_never_starts_a_rejoin() {
    let mut r = slow_and_up(SHORT_RETRIES);
    r.missed_key_change(NEW_KEY, 0xF0);
    let t = r.net.now();
    for _ in 0..4 {
        send_to_the_device(&mut r);
        next_poll(&mut r);
    }
    r.run(2 * SLOW_MS);
    assert!(r.rejoin_requests(t).is_empty(), "a key number behind the active one mod 256 is no newer key");
    assert_eq!(r.stack.state(), State::Up);
}

#[cfg(feature = "sleepy")]
#[test]
fn forged_frames_with_a_newer_key_number_cost_at_most_one_session_per_period() {
    let mut r = slow_and_up(SHORT_RETRIES);
    let t = r.net.now();
    let forge = |r: &mut Rig| {
        r.net.coord.use_key(&NEWER_KEY, 7, false);
        send_to_the_device(r);
        r.net.coord.use_key(&NWK_KEY, 0, false);
    };
    let periods = [10_000, 20_000, 40_000, 40_000];
    while r.net.now() < t + periods.iter().sum::<u32>() + 3 * SLOW_MS {
        forge(&mut r);
        next_poll(&mut r);
        r.run(200);
    }
    let sessions = r.rejoin_requests(t);
    let at: Vec<u32> = sessions.iter().map(|q| q.0).collect();
    assert!((3..=5).contains(&at.len()), "the key number of the header is not authenticated (R22 4.3.1.2): {at:?}");
    for (k, w) in at.windows(2).enumerate() {
        assert!(w[1] - w[0] >= periods[k], "session {k}: not before the period, which doubles as for the rejoin sessions (SEC-04) while no new key comes: {at:?}");
    }
    assert!(sessions.iter().all(|q| q.1), "the parent answers the secured rejoin, so no Trust Center rejoin");
    assert_eq!(r.stack.state(), State::Up);
}

#[cfg(all(feature = "sleepy", feature = "zcl-client"))]
#[test]
fn acks_without_answers_trigger_a_rejoin_after_the_threshold() {
    use zigbee::stack::{Dest, SendOptions};
    let mut r = slow_and_up(SHORT_RETRIES);
    let t = r.net.now();
    let ask = |r: &mut Rig| {
        let sent = r.stack.with_app(|_, cx| cx.send(1, Dest::Node { short: 0x0000, ep: 1 }, ON_OFF, 0x02, &[], SendOptions { await_ms: 1_000, ..SendOptions::default() }));
        assert!(sent.is_ok());
        let before = r.told(0).len();
        r.run_until(3_000, "no answer", |r| r.told(0).len() > before);
        assert_eq!(r.told(0).last(), Some(&Told::Unanswered));
    };
    ask(&mut r);
    ask(&mut r);
    r.run(500);
    assert!(r.rejoin_requests(t).is_empty(), "two exchanges without an answer are not yet the threshold");
    ask(&mut r);
    r.run(100);
    let asked = r.rejoin_requests(t);
    let unanswered: Vec<u32> = r.stack.app().told.iter().filter(|e| e.1 == Told::Unanswered && e.0 >= t).map(|e| e.0).collect();
    assert_eq!(unanswered.len(), 3);
    assert_eq!(asked.first().map(|q| (q.0, q.1)), Some((unanswered[2] + 1, true)), "R22 4.7.3.10.2: acknowledged by the MAC, never answered: a rejoin at the third, secured first");
    r.run_until(10_000, "up again", |r| r.stack.state() == State::Up);
}
