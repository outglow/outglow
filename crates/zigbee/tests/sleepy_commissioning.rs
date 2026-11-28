use crate::sim::*;
use zigbee::hal::Hal;
use zigbee::mac::Role;
#[cfg(feature = "sleepy")]
use zigbee::stack::PollRate;
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, NodeInfo, Stack, State, Status, ZclCommand};
use zigbee::util::Long;

const EXT: u64 = 0x00124B00_0000_C0DE;
const BASIC: u16 = 0x0000;
const ANSWER_WITHIN_MS: u32 = 5_000 + 50;
#[cfg(feature = "sleepy")]
const AT_THE_NEXT_POLL_MS: u32 = 500 + 50;
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: 1, profile: 0x0104, device_id: 0x0302, device_version: 0, in_clusters: &[BASIC], out_clusters: &[] }];
#[cfg(feature = "sleepy")]
const WINDOW_MS: u32 = 180_000;
#[cfg(feature = "sleepy")]
const EXTEND_MS: u32 = 15_000;
#[cfg(feature = "sleepy")]
const LIMIT_MS: u32 = 600_000;

struct Sensor;

impl Application for Sensor {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, _ep: u8, _cluster: u16, _mfr: Option<u16>, _each: &mut dyn FnMut(u16, AttrInfo)) {}

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _out: &mut Long) {}

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }
}

struct Rig {
    net: Net,
    stack: Stack<SimHal, Sensor>,
    joined_at: u32,
}

impl Rig {
    fn joined(role: Role) -> Rig {
        let mut net = Net::new();
        net.coord.holds_for_sleepy = cfg!(feature = "sleepy");
        let port = net.air.borrow_mut().add_port(EXT);
        let hal = SimHal { air: net.air.clone(), id: port, bx: Box::new(zigbee::BlackBox::EMPTY) };
        let node = NodeInfo { role, mains_powered: false, ..IDENTITY.node() };
        let mut rig = Rig { net, stack: Stack::with(hal, node, |_| Sensor), joined_at: 0 };
        for _ in 0..20_000 {
            rig.run(1);
            if rig.stack.state() == State::Up {
                rig.joined_at = rig.net.now();
                return rig;
            }
        }
        panic!("the sensor did not join");
    }

    fn run(&mut self, ms: u32) {
        for _ in 0..ms {
            self.net.run(1);
            self.stack.step();
        }
    }

    #[cfg(feature = "sleepy")]
    fn run_to(&mut self, since_join: u32) {
        while self.net.now().wrapping_sub(self.joined_at) < since_join {
            self.run(1);
        }
    }

    fn read(&mut self) -> bool {
        let short = self.stack.short_address();
        let seq = self.net.coord.zcl(short, BASIC, 0x00, 0x00, &[0x00, 0x00]);
        let answered = |net: &Net| net.coord.last_zcl(short, BASIC, 0x01).is_some_and(|f| f.get(1) == Some(&seq));
        for _ in 0..ANSWER_WITHIN_MS {
            if answered(&self.net) {
                break;
            }
            self.run(1);
        }
        answered(&self.net)
    }

    #[cfg(feature = "sleepy")]
    fn active_endpoints(&mut self) -> bool {
        let short = self.stack.short_address();
        let seq = self.net.coord.zdo(short, 0x0005, &short.to_le_bytes());
        let answered = |net: &Net| net.coord.last_zdo(short, 0x8005).is_some_and(|f| f.first() == Some(&seq));
        for _ in 0..ANSWER_WITHIN_MS {
            if answered(&self.net) {
                break;
            }
            self.run(1);
        }
        answered(&self.net)
    }

    fn fast_until(&self) -> Option<u32> {
        self.stack.fast_poll_until(self.net.now()).map(|t| t.wrapping_sub(self.joined_at))
    }

    fn interval(&self) -> Option<u32> {
        self.stack.poll_interval(self.net.now())
    }
}

#[cfg(feature = "sleepy")]
#[test]
fn the_coordinator_reaches_a_new_sleepy_device_for_the_whole_window() {
    let mut rig = Rig::joined(Role::EndDevice { rx_on_when_idle: false });
    assert_eq!(rig.fast_until(), Some(WINDOW_MS), "the window opens when the device joins");
    let mut until = WINDOW_MS;
    for at in [5_000, 60_000, 170_000] {
        rig.run_to(at);
        assert_eq!(rig.interval(), Some(PollRate::DEFAULT.short_ms), "at {at} ms the device polls fast");
        assert!(rig.read(), "and answers at {at} ms");
        until = until.max(at + EXTEND_MS);
        assert!(rig.fast_until().is_some_and(|u| u.abs_diff(until) <= AT_THE_NEXT_POLL_MS), "{:?} {until}", rig.fast_until());
    }
    let end = rig.fast_until().unwrap();
    rig.run_to(end - 1);
    assert_eq!(rig.interval(), Some(PollRate::DEFAULT.short_ms), "1 ms before the end of the window");
    rig.run(1);
    assert_eq!((rig.fast_until(), rig.interval()), (None, Some(PollRate::DEFAULT.long_ms)), "at its end");
    rig.run(1_000);
    assert!(rig.read(), "a second later it still answers");
    assert_eq!((rig.fast_until(), rig.interval()), (None, Some(PollRate::DEFAULT.long_ms)), "but a command opens no window");
}

#[cfg(feature = "sleepy")]
#[test]
fn every_command_in_the_window_extends_it_up_to_the_limit() {
    let mut rig = Rig::joined(Role::EndDevice { rx_on_when_idle: false });
    let mut at = 170_000;
    while at < LIMIT_MS + 60_000 {
        rig.run_to(at);
        let open = rig.fast_until().is_some();
        assert!(rig.read());
        let have = rig.fast_until();
        match (at < LIMIT_MS).then(|| (at + EXTEND_MS).min(LIMIT_MS)) {
            Some(want) => assert!(have.is_some_and(|h| h.abs_diff(want) <= AT_THE_NEXT_POLL_MS), "at {at} ms: {have:?}, not {want}"),
            None => assert_eq!(have, None, "at {at} ms, past the limit"),
        }
        assert!(open || have.is_none(), "a closed window stays closed");
        at += 10_000;
    }
    assert_eq!(rig.fast_until(), None);
}

#[cfg(feature = "sleepy")]
#[test]
fn a_zdo_request_in_the_window_extends_it_as_a_command_does() {
    let mut rig = Rig::joined(Role::EndDevice { rx_on_when_idle: false });
    rig.run_to(170_000);
    assert!(rig.active_endpoints(), "Active_EP_rsp");
    let want = 170_000 + EXTEND_MS;
    assert!(rig.fast_until().is_some_and(|u| u.abs_diff(want) <= AT_THE_NEXT_POLL_MS), "{:?}, not {want}", rig.fast_until());
}

#[cfg(feature = "router")]
#[cfg(feature = "sleepy")]
#[test]
fn a_device_that_listens_has_no_window() {
    for role in [Role::Router, Role::EndDevice { rx_on_when_idle: true }] {
        let rig = Rig::joined(role);
        assert_eq!(rig.fast_until(), None, "{role:?}");
    }
}

#[cfg(not(feature = "sleepy"))]
#[test]
fn without_sleepy_there_is_no_window() {
    let mut rig = Rig::joined(Role::EndDevice { rx_on_when_idle: false });
    assert!(rig.read());
    assert_eq!((rig.fast_until(), rig.interval()), (None, None));
}
