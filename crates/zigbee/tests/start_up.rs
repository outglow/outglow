use crate::sim::*;
use zigbee::hal::Hal;
use zigbee::mac::{self, Addr, Role};
use zigbee::nwk;
use zigbee::stack::{Application, Attr, AttrInfo, Commissioning, CommissioningStatus, Cx, Endpoint, Event, Link, Mode, NodeInfo, Stack, State, Status, ZclCommand};
use zigbee::util::Long;

const EXT: u64 = 0x00124B00_0000_5747;
const AWAKE: Role = Role::EndDevice { rx_on_when_idle: true };
#[cfg(feature = "sleepy")]
const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: 1, profile: 0x0104, device_id: 0x0402, device_version: 0, in_clusters: &[0x0000], out_clusters: &[] }];
const DEVICE_ANNCE: u16 = 0x0013;
const NODE_DESC_REQ: u16 = 0x0002;
const REJOIN_WAIT_MS: u32 = 2_000;
const SCAN_MS: u32 = 16 * 140;
const SHORT_RETRIES: Commissioning = Commissioning { rejoin_interval_ms: 10_000, max_rejoin_interval_ms: 40_000, ..Commissioning::ON_REQUEST };

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    Rejoined,
    Failed(u32),
    Link(Link),
}

struct Sensor {
    config: Commissioning,
    told: Vec<(u32, Told)>,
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

    fn event<H: Hal>(&mut self, cx: &mut Cx<'_, H>, event: Event<'_>) {
        let told = match event {
            Event::Rejoined => Told::Rejoined,
            Event::RejoinFailed { retry_in_ms } => Told::Failed(retry_in_ms),
            Event::Link(l) => Told::Link(l),
            _ => return,
        };
        self.told.push((cx.now(), told));
    }
}

struct Rig {
    net: Net,
    port: usize,
    role: Role,
    config: Commissioning,
    stack: Stack<SimHal, Sensor>,
}

impl Rig {
    fn new(role: Role, config: Commissioning) -> Rig {
        let net = Net::new();
        let port = net.air.borrow_mut().add_port(EXT);
        let coord = net.coord.id;
        net.air.borrow_mut().link(port, coord, 0);
        let stack = Rig::stack(&net, port, role, config);
        Rig { net, port, role, config, stack }
    }

    fn stack(net: &Net, port: usize, role: Role, config: Commissioning) -> Stack<SimHal, Sensor> {
        let hal = SimHal { air: net.air.clone(), id: port, bx: Box::new(zigbee::BlackBox::EMPTY) };
        let node = NodeInfo { role, mains_powered: role == AWAKE, ..IDENTITY.node() };
        Stack::with(hal, node, |_| Sensor { config, told: vec![] })
    }

    fn under(role: Role, parents: &[(u16, u8)]) -> Rig {
        let mut r = Rig::new(role, SHORT_RETRIES);
        for &(short, lqi) in parents {
            let p = r.net.add_parent(short);
            let id = r.net.parents[p].id;
            r.net.link(r.port, id, lqi);
        }
        r.stack.commission(Mode::Steering);
        r.run_until(60_000, "joined", |r| r.stack.commissioning_status() == CommissioningStatus::Success && r.stack.state() == State::Up);
        r.run(1_000);
        r
    }

    fn restart(&mut self) -> u32 {
        self.net.air.borrow_mut().ports[self.port].queue.clear();
        self.stack = Rig::stack(&self.net, self.port, self.role, self.config);
        self.net.now()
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

    fn frames(&self, since: u32) -> Vec<(u32, Vec<u8>)> {
        self.net.air.borrow().log.iter().filter(|e| e.1 == self.port && e.0 >= since).map(|e| (e.0, e.2.clone())).collect()
    }

    fn rejoin_requests(&self, since: u32) -> Vec<(u32, mac::Header, nwk::Header, Vec<u8>)> {
        let frames = self.net.timed_nwk_sent_by(self.port, since);
        frames.into_iter().filter(|e| e.2.frame_type == nwk::FRAME_CMD && e.3.first() == Some(&nwk::CMD_REJOIN_REQUEST)).collect()
    }

    fn zdo_sent(&self, since: u32, cluster: u16) -> Vec<u32> {
        let frames = self.net.timed_nwk_sent_by(self.port, since);
        let zdo = frames.into_iter().filter(|e| e.2.frame_type == nwk::FRAME_DATA && e.3.len() >= 8 && e.3[0] & 3 != 1 && e.3[2..6] == [cluster as u8, (cluster >> 8) as u8, 0, 0]);
        zdo.map(|e| e.0).collect()
    }

    fn aps_commands(&self, since: u32) -> Vec<u32> {
        let frames = self.net.timed_nwk_sent_by(self.port, since);
        frames.into_iter().filter(|e| e.2.frame_type == nwk::FRAME_DATA && e.3.first().is_some_and(|fc| fc & 3 == 1)).map(|e| e.0).collect()
    }

    fn beacon_requests(&self, since: u32) -> Vec<u32> {
        let frames = self.frames(since);
        let request = |f: &[u8]| mac::Header::parse(f).is_some_and(|(h, at)| h.frame_type == mac::FRAME_CMD && f.get(at) == Some(&mac::CMD_BEACON_REQ));
        frames.into_iter().filter(|f| request(&f.1)).map(|f| f.0).collect()
    }

    fn told(&self, since: u32) -> Vec<Told> {
        self.stack.app().told.iter().filter(|t| t.0 >= since).map(|t| t.1).collect()
    }

    fn power_off(&mut self, parent: usize) {
        let id = self.net.parents[parent].id;
        self.net.air.borrow_mut().ports[id].powered = false;
    }
}

fn the_first_frame_is_a_secured_rejoin_request(role: Role) {
    let mut r = Rig::under(role, &[(0x0000, 255)]);
    let (short, channel) = (r.stack.short_address(), r.stack.channel());
    let t = r.restart();
    assert_eq!(r.stack.state(), State::Rejoin, "BDB 7.1 step 4: not up before the rejoin");
    assert!(r.stack.is_on_a_network(), "bdbNodeIsOnANetwork stays TRUE");
    r.run_until(5_000, "up", |r| r.stack.state() == State::Up);
    let frames = r.frames(t);
    let (mh, off) = mac::Header::parse(&frames[0].1).unwrap();
    let (h, _) = nwk::Header::parse(&frames[0].1[off..]).unwrap();
    let first = r.rejoin_requests(t);
    assert_eq!((mh.frame_type, h.frame_type, h.security), (mac::FRAME_DATA, nwk::FRAME_CMD, true), "{role:?}: the first frame after the start is secured (BDB 7.1 step 4: SecurityEnable TRUE)");
    assert_eq!(first[0].0, frames[0].0);
    let capability = zigbee::mac::capability(role, role == AWAKE) & !mac::CAPABILITY_ALLOCATE_ADDRESS;
    assert_eq!(first[0].3, [nwk::CMD_REJOIN_REQUEST, capability], "{role:?}: the capability of an end device (R22 3.6.1.4.2)");
    assert_eq!((first[0].1.dst, h.src, h.dst, r.net.air.borrow().ports[r.port].channel), (Addr::Short(0x0000), short, 0x0000, channel), "to the parent kept in NV, on the channel kept, without a scan");
    assert!(r.beacon_requests(t).is_empty());
    assert_eq!(r.stack.short_address(), short);
}

#[test]
fn a_cold_start_on_a_network_rejoins_secured_before_anything_else() {
    the_first_frame_is_a_secured_rejoin_request(AWAKE);
}

#[cfg(feature = "sleepy")]
#[test]
fn a_cold_start_of_a_sleepy_end_device_rejoins_and_polls_for_the_response() {
    the_first_frame_is_a_secured_rejoin_request(SLEEPY);
}

#[test]
fn a_successful_rejoin_is_followed_by_one_device_announce() {
    let mut r = Rig::under(AWAKE, &[(0x0000, 255)]);
    let t = r.restart();
    r.run(10_000);
    let rejoined = r.rejoin_requests(t);
    let announced = r.zdo_sent(t, DEVICE_ANNCE);
    assert_eq!(rejoined.len(), 1);
    assert_eq!(announced.len(), 1, "BDB 7.1 step 5, R22 2.5.4.5.5");
    assert!(announced[0] > rejoined[0].0, "after the Rejoin Response");
    assert_eq!(r.told(t), [Told::Rejoined, Told::Link(Link::Up)], "the application hears it is back");
    assert_eq!(r.stack.state(), State::Up);
}

#[test]
fn a_parent_that_is_gone_makes_the_device_scan_and_rejoin_through_another() {
    let mut r = Rig::under(AWAKE, &[(0x0000, 255), (0x4D2E, 200)]);
    assert!(r.net.parents[0].child_by_ext(EXT).is_some(), "joined the better one");
    let short = r.stack.short_address();
    r.power_off(0);
    let t = r.restart();
    r.run_until(20_000, "up again", |r| r.stack.state() == State::Up);
    let asked: Vec<(u32, Addr)> = r.rejoin_requests(t).iter().map(|e| (e.0, e.1.dst)).collect();
    assert_eq!(asked.iter().map(|a| a.1).collect::<Vec<_>>(), [Addr::Short(0x0000), Addr::Short(0x4D2E)], "the parent kept, then the one the scan found");
    let scan = r.beacon_requests(t);
    assert_eq!(scan[0], asked[0].0 + REJOIN_WAIT_MS, "the scan after aResponseWaitTime without an answer");
    assert!(scan.iter().all(|&s| s < asked[1].0));
    assert!(r.net.parents[1].child_by_ext(EXT).is_some_and(|c| c.short == short), "a new parent, the same short address");
    assert_eq!(r.stack.short_address(), short);
    assert_eq!(r.told(t), [Told::Rejoined, Told::Link(Link::Up)]);
    let t = r.restart();
    r.run(5_000);
    assert_eq!(r.rejoin_requests(t).first().map(|e| e.1.dst), Some(Addr::Short(0x4D2E)), "the new parent is the one kept (R22 3.6.8)");
}

#[test]
fn with_no_network_in_range_rejoin_sessions_back_off_and_the_record_survives() {
    let mut r = Rig::under(AWAKE, &[(0x0000, 255)]);
    r.power_off(0);
    let t = r.restart();
    let waits = [10_000, 20_000, 40_000, 40_000];
    let session = REJOIN_WAIT_MS + SCAN_MS;
    r.run(waits.iter().sum::<u32>() + 5 * session + 100);
    let asked: Vec<u32> = r.rejoin_requests(t).iter().map(|e| e.0).collect();
    assert_eq!(asked.len(), 5, "{asked:?}");
    assert_eq!(asked[0], t + 1, "the first at once, in the first step");
    let gaps: Vec<u32> = asked.windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!(gaps, waits.map(|w| session + w), "R22 2.5.4.5.5: each wait twice the last, up to :Config_Max_Rejoin_Interval");
    for (k, &at) in asked.iter().enumerate() {
        let scan: Vec<u32> = r.beacon_requests(at).into_iter().filter(|&s| s < at + session).collect();
        assert_eq!(scan.len(), 16, "session {k}: the parent, then every channel");
        assert_eq!(scan[0], at + REJOIN_WAIT_MS);
    }
    let failed: Vec<Told> = waits.iter().map(|&w| Told::Failed(w)).chain([Told::Failed(40_000)]).collect();
    assert_eq!(r.told(t), failed, "the application hears when the next attempt comes");
    assert_eq!(r.stack.state(), State::Rejoin);
    let now = r.net.now();
    let last_failed = asked[4] + session;
    assert_eq!(r.stack.next_deadline(now), Some(last_failed + 40_000), "between sessions the next one is the deadline");
    assert!(r.frames(last_failed + 1).is_empty(), "and nothing is sent until then");
    assert!(r.stack.is_on_a_network(), "the Network record is not erased (BDB 6.9)");
    let t = r.restart();
    assert!(r.stack.is_on_a_network());
    assert_eq!(r.stack.state(), State::Rejoin);
    r.run(10);
    assert_eq!(r.rejoin_requests(t).len(), 1, "and the next start rejoins again");
}

#[test]
fn the_link_key_exchange_resumes_only_after_the_rejoin() {
    let mut r = Rig::new(AWAKE, Commissioning { tclk_attempts_max: 10, ..SHORT_RETRIES });
    let coord = r.net.coord.id;
    r.net.link(r.port, coord, 255);
    r.net.coord.mute_key_exchange = true;
    r.stack.commission(Mode::Steering);
    r.run_until(10_000, "up", |r| r.stack.state() == State::Up);
    r.run_until(10_000, "the exchange began", |r| !r.zdo_sent(0, NODE_DESC_REQ).is_empty());
    r.run(2_000);
    let t = r.restart();
    r.run(5_000);
    let rejoined = r.rejoin_requests(t);
    let announced = r.zdo_sent(t, DEVICE_ANNCE);
    let exchange: Vec<u32> = r.zdo_sent(t, NODE_DESC_REQ).into_iter().chain(r.aps_commands(t)).collect();
    assert_eq!((rejoined.len(), announced.len()), (1, 1));
    assert!(!exchange.is_empty(), "the exchange goes on after the start (SEC-03)");
    assert!(exchange.iter().all(|&at| at > announced[0] && announced[0] > rejoined[0].0), "the rejoin, the Device_annce, then the exchange: {:?} {announced:?} {exchange:?}", rejoined[0].0);
}

#[cfg(feature = "router")]
#[test]
fn a_router_resumes_at_once_without_a_rejoin() {
    let mut net = Net::new();
    let n = net.join_node();
    let t = net.now();
    net.power_cycle(n);
    assert_eq!(net.nodes[n].stack.state(), State::Up, "BDB 7.1 step 3: only an end device rejoins");
    net.run(5_000);
    let id = net.nodes[n].id;
    let rejoins = net.nwk_sent_by(id, t).into_iter().filter(|(_, h, p)| h.frame_type == nwk::FRAME_CMD && p.first() == Some(&nwk::CMD_REJOIN_REQUEST)).count();
    assert_eq!(rejoins, 0);
}
