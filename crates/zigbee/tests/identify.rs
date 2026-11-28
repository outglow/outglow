use crate::sim::sleep::slept;
use crate::sim::*;
use zigbee::hal::{Depth, Hal, Wake};
use zigbee::mac::Role;
use zigbee::stack::{run_once, Application, Attr, AttrInfo, Cx, Endpoint, Event, NodeInfo, PollRate, Stack, State, Status, ZclCommand};
use zigbee::util::Long;

const EXT: u64 = 0x00124B00_0000_1D01;
const EP: u8 = 1;
const BASIC: u16 = 0x0000;
const IDENTIFY: u16 = 0x0003;
const TEMPERATURE: u16 = 0x0402;
const CLUSTER_REVISION: u16 = 0xFFFD;
const T_U16: u8 = 0x21;
const SPECIFIC: u8 = 0x01;
const GLOBAL: u8 = 0x00;
const IDENTIFY_CMD: u8 = 0x00;
const IDENTIFY_QUERY: u8 = 0x01;
const TRIGGER_EFFECT: u8 = 0x40;
const QUERY_RESPONSE: u8 = 0x00;
const READ_ATTRIBUTES: u8 = 0x00;
const WRITE_ATTRIBUTES: u8 = 0x02;
const DEFAULT_RSP: u8 = 0x0B;
const RESET_TO_FACTORY_DEFAULTS: u8 = 0x00;
const HOUR_MS: u32 = 3_600_000;
const POLLS: PollRate = PollRate { long_ms: 2 * HOUR_MS, short_ms: 500 };
const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };
const OTHER: u8 = 2;
const ENDPOINTS: [Endpoint; 2] = [
    Endpoint { id: EP, profile: 0x0104, device_id: 0x0302, device_version: 0, in_clusters: &[BASIC, IDENTIFY, TEMPERATURE], out_clusters: &[] },
    Endpoint { id: OTHER, profile: 0x0104, device_id: 0x0302, device_version: 0, in_clusters: &[IDENTIFY], out_clusters: &[] },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    Identify(u8, u16),
    Effect(u8, u8, u8),
}

#[derive(Default)]
struct NoLight {
    told: Vec<(u32, Told)>,
    commands: Vec<(u16, u8)>,
}

impl Application for NoLight {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, _ep: u8, _cluster: u16, _mfr: Option<u16>, _each: &mut dyn FnMut(u16, AttrInfo)) {}

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _out: &mut Long) {}

    fn check(&self, _at: Attr, _value: &[u8]) -> Status {
        Status::READ_ONLY
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        self.commands.push((c.cluster, c.id));
        Some(Status::UNSUP_COMMAND)
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, _joined: bool) {
        cx.set_poll(POLLS);
    }

    fn event<H: Hal>(&mut self, cx: &mut Cx<'_, H>, event: Event<'_>) {
        let now = cx.now();
        match event {
            Event::Identify { ep, seconds } => {
                assert_eq!(cx.identify_time(ep), seconds, "the application is told what the attribute reads");
                self.told.push((now, Told::Identify(ep, seconds)));
            }
            Event::IdentifyEffect { ep, effect, variant } => self.told.push((now, Told::Effect(ep, effect, variant))),
            _ => {}
        }
    }
}

struct Rig {
    net: Net,
    port: usize,
    stack: Stack<SimHal, NoLight>,
}

impl Rig {
    fn joined(role: Option<Role>) -> Rig {
        let mut net = Net::new();
        net.coord.holds_for_sleepy = cfg!(feature = "sleepy");
        let port = net.air.borrow_mut().add_port(EXT);
        {
            let mut air = net.air.borrow_mut();
            let p = &mut air.ports[port];
            (p.retain_every, p.measures_noise, p.no_black_box) = (None, false, true);
        }
        let hal = SimHal { air: net.air.clone(), id: port, bx: Box::new(zigbee::BlackBox::EMPTY) };
        let node = match role {
            Some(role) => NodeInfo { role, mains_powered: false, ..IDENTITY.node() },
            None => IDENTITY.node(),
        };
        let stack = Stack::with(hal, node, |_| NoLight::default());
        let mut rig = Rig { net, port, stack };
        for _ in 0..30_000 {
            if rig.stack.state() == State::Up && rig.net.coord.devices.iter().any(|d| d.ext == EXT && d.announced && d.verified) {
                while rig.stack.fast_poll_until(rig.now()).is_some() {
                    rig.run(1);
                }
                rig.run(10_000);
                slept(rig.port);
                return rig;
            }
            rig.run(1);
        }
        panic!("the node did not join");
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

    fn short(&self) -> u16 {
        self.stack.short_address()
    }

    fn told(&self) -> Vec<(u32, Told)> {
        self.stack.app().told.clone()
    }

    fn zcl(&mut self, dst: u16, fc: u8, cmd: u8, payload: &[u8]) -> u8 {
        let seq = self.net.coord.zcl(dst, IDENTIFY, fc, cmd, payload);
        self.run(1);
        seq
    }

    fn answered(&mut self, fc: u8, cmd: u8, payload: &[u8]) -> Option<Vec<u8>> {
        let short = self.short();
        let seq = self.zcl(short, fc, cmd, payload);
        self.run(99);
        self.net.coord.zcl_rx.iter().find(|(src, c, f)| *src == short && *c == IDENTIFY && f.get(1) == Some(&seq)).map(|(_, _, f)| f.clone())
    }

    fn query_answers(&self) -> usize {
        let short = self.short();
        self.net.coord.zcl_rx.iter().filter(|(src, c, f)| *src == short && *c == IDENTIFY && f.first() == Some(&0x19) && f.get(2) == Some(&QUERY_RESPONSE)).count()
    }

    fn time(&mut self) -> u16 {
        self.stack.with_app(|_, cx| cx.identify_time(EP))
    }

    fn turn(&mut self) -> Wake {
        let why = run_once(&mut self.stack);
        self.net.coord.poll();
        why
    }
}

#[test]
fn an_application_without_a_light_is_told_when_identifying_starts_and_ends() {
    let mut rig = Rig::joined(None);
    let short = rig.short();
    rig.net.coord.zcl(short, IDENTIFY, 0x11, IDENTIFY_CMD, &[5, 0]);
    while rig.told().is_empty() {
        rig.run(1);
    }
    let start = rig.now();
    assert_eq!(rig.told(), [(start, Told::Identify(EP, 5))], "told once, at the command, of the time it was given (ZCL8 3.5.2.3.1)");
    rig.run(4_999);
    assert_eq!(rig.told().len(), 1, "nothing more within the time");
    assert_eq!(rig.time(), 1, "the last second still counts at 4999 ms");
    rig.run(1);
    assert_eq!(rig.told(), [(start, Told::Identify(EP, 5)), (start + 5_000, Told::Identify(EP, 0))], "and once at its end, at 5000 ms (ZCL8 3.5.2.2.1)");
    rig.run(20_000);
    assert_eq!(rig.told().len(), 2, "the end is told once");
    assert!(rig.stack.app().commands.is_empty(), "the core serves Identify; the application's command handler is not asked");
}

#[test]
fn identify_time_counts_down_without_any_wakeup_in_between() {
    let mut rig = Rig::joined(Some(SLEEPY));
    while rig.stack.next_deadline(rig.now()).is_some_and(|at| at.wrapping_sub(rig.now()) < 10_000) {
        rig.turn();
    }
    slept(rig.port);
    let start = rig.now();
    let quiet = rig.stack.next_deadline(start);
    rig.stack.with_app(|_, cx| cx.identify(EP, 5));
    assert!(quiet.is_some_and(|at| at.wrapping_sub(start) > 5_000), "nothing else due within the five seconds: {quiet:?}");
    assert_eq!(rig.stack.next_deadline(start), Some(start + 5_000), "the end of the identification is a deadline of the stack");
    assert_eq!(rig.time(), 5);
    rig.net.run(1_500);
    assert_eq!(rig.time(), 4, "at 1500 ms, counted from the clock with no step in between");
    rig.net.run(3_499);
    assert_eq!(rig.time(), 1, "at 4999 ms");
    assert!(slept(rig.port).is_empty());
    assert_eq!(rig.turn(), Wake::Timer);
    assert_eq!(rig.now(), start + 5_000, "woken at the end, not slept through it");
    assert_eq!(rig.stack.next_deadline(rig.now()), Some(rig.now()), "due, for the step of this wake");
    rig.stack.step();
    assert_eq!(rig.told(), [(start + 5_000, Told::Identify(EP, 0))], "a start the application asked for is not told; its end is");
    assert_eq!(rig.time(), 0);
    assert_eq!(slept(rig.port).len(), 1, "the one sleep of the last millisecond");
    let again = rig.now();
    rig.stack.with_app(|_, cx| cx.identify(EP, 5));
    assert_eq!(rig.turn(), Wake::Timer);
    rig.stack.step();
    assert_eq!(rig.told().last(), Some(&(again + 5_000, Told::Identify(EP, 0))));
    let sleeps = slept(rig.port);
    assert_eq!(sleeps.len(), 1, "one sleep to the end and no wake in between: {sleeps:?}");
    assert_eq!((sleeps[0].until, sleeps[0].depth, sleeps[0].woke_at), (Some(again + 5_000), Depth::Deep, again + 5_000), "a deep one");
}

#[test]
fn writing_identify_time_and_the_identify_command_do_the_same() {
    let mut written = Rig::joined(None);
    let mut commanded = Rig::joined(None);
    let w = written.answered(GLOBAL, WRITE_ATTRIBUTES, &[0x00, 0x00, T_U16, 7, 0]).expect("a Write Attributes Response");
    assert_eq!(w[2..], [0x04, 0x00], "Write Attributes Response, SUCCESS (ZCL8 3.5.2.2.1: IdentifyTime is writable)");
    let c = commanded.answered(SPECIFIC, IDENTIFY_CMD, &[7, 0]).expect("a Default Response");
    assert_eq!(c[2..], [DEFAULT_RSP, IDENTIFY_CMD, 0x00]);
    for rig in [&mut written, &mut commanded] {
        let told: Vec<Told> = rig.told().into_iter().map(|t| t.1).collect();
        assert_eq!(told, [Told::Identify(EP, 7)]);
        let read = rig.answered(GLOBAL, READ_ATTRIBUTES, &[0x00, 0x00]).unwrap();
        assert_eq!(read[2..], [0x01, 0x00, 0x00, 0x00, T_U16, 7, 0], "read back");
        let query = rig.answered(SPECIFIC, IDENTIFY_QUERY, &[]).unwrap();
        assert_eq!(query[2..], [QUERY_RESPONSE, 7, 0]);
        rig.run(7_000);
        let told: Vec<Told> = rig.told().into_iter().map(|t| t.1).collect();
        assert_eq!(told, [Told::Identify(EP, 7), Told::Identify(EP, 0)]);
    }
    let undivided = written.answered(GLOBAL, 0x03, &[0x00, 0x00, T_U16, 3, 0]).unwrap();
    assert_eq!(undivided[2..], [0x04, 0x00], "Write Attributes Undivided too");
    assert_eq!(written.told().last().map(|t| t.1), Some(Told::Identify(EP, 3)));
    let wrong = written.answered(GLOBAL, WRITE_ATTRIBUTES, &[0x00, 0x00, 0x20, 9]).unwrap();
    assert_eq!(wrong[2..], [0x04, 0x8D, 0x00, 0x00], "INVALID_DATA_TYPE for a uint8");
    let revision = written.answered(GLOBAL, WRITE_ATTRIBUTES, &[0xFD, 0xFF, T_U16, 9, 0]).unwrap();
    assert_eq!(revision[2..], [0x04, 0x88, 0xFD, 0xFF], "READ_ONLY ClusterRevision");
    assert_eq!(written.told().last().map(|t| t.1), Some(Told::Identify(EP, 3)), "a refused write tells nothing");
}

#[test]
fn identify_zero_stops_and_tells_the_application() {
    let mut rig = Rig::joined(None);
    rig.answered(SPECIFIC, IDENTIFY_CMD, &[60, 0]);
    rig.run(1_000);
    let stop = rig.answered(SPECIFIC, IDENTIFY_CMD, &[0, 0]).unwrap();
    assert_eq!(stop[2..], [DEFAULT_RSP, IDENTIFY_CMD, 0x00]);
    let told: Vec<Told> = rig.told().into_iter().map(|t| t.1).collect();
    assert_eq!(told, [Told::Identify(EP, 60), Told::Identify(EP, 0)]);
    assert_eq!(rig.time(), 0);
    assert!(rig.answered(SPECIFIC, IDENTIFY_QUERY, &[]).is_some_and(|f| f[2] == DEFAULT_RSP), "no longer identifying");
    rig.run(60_000);
    assert_eq!(rig.told().len(), 2, "the time that was stopped has no end to tell");
    rig.answered(SPECIFIC, IDENTIFY_CMD, &[0, 0]);
    assert_eq!(rig.told().last().map(|t| t.1), Some(Told::Identify(EP, 0)), "a stop while not identifying is told too, as every Identify command");
}

#[test]
fn identify_query_is_answered_only_while_identifying() {
    let mut rig = Rig::joined(None);
    let unicast = rig.answered(SPECIFIC, IDENTIFY_QUERY, &[]).unwrap();
    assert_eq!(unicast[2..], [DEFAULT_RSP, IDENTIFY_QUERY, 0x00], "a unicast query while not identifying: only the Default Response (ZCL8 3.5.2.3.2)");
    rig.zcl(0xFFFF, SPECIFIC, IDENTIFY_QUERY, &[]);
    rig.run(100);
    assert_eq!(rig.query_answers(), 0, "a broadcast query: nothing");
    rig.answered(SPECIFIC, IDENTIFY_CMD, &[3, 0]);
    let seq = rig.zcl(0xFFFF, SPECIFIC, IDENTIFY_QUERY, &[]);
    rig.run(100);
    assert_eq!(rig.query_answers(), 1, "while identifying the broadcast is answered, unicast");
    let short = rig.short();
    assert_eq!(rig.net.coord.last_zcl(short, IDENTIFY, QUERY_RESPONSE).unwrap(), [0x19, seq, QUERY_RESPONSE, 3, 0], "with the seconds left, rounded up");
    let quiet = rig.answered(0x11, IDENTIFY_QUERY, &[]).unwrap();
    assert_eq!(quiet[2..], [QUERY_RESPONSE, 3, 0], "a unicast query is answered by the response, not a Default Response");
    rig.run(3_000);
    rig.zcl(0xFFFF, SPECIFIC, IDENTIFY_QUERY, &[]);
    rig.run(100);
    assert_eq!(rig.query_answers(), 2, "after the end nothing again");
}

#[test]
fn trigger_effect_is_told_with_its_effect_and_variant_and_the_commands_are_discovered() {
    let mut rig = Rig::joined(None);
    let ok = rig.answered(SPECIFIC, TRIGGER_EFFECT, &[0x01, 0x00]).unwrap();
    assert_eq!(ok[2..], [DEFAULT_RSP, TRIGGER_EFFECT, 0x00]);
    assert_eq!(rig.told().last().map(|t| t.1), Some(Told::Effect(EP, 0x01, 0x00)), "breathe (ZCL8 3.5.2.3.3, Table 3-35)");
    rig.answered(SPECIFIC, TRIGGER_EFFECT, &[0xFF, 0x00]);
    assert_eq!(rig.told().last().map(|t| t.1), Some(Told::Effect(EP, 0xFF, 0x00)));
    assert_eq!(rig.time(), 0, "an effect is no identification");
    let unknown = rig.answered(SPECIFIC, 0x02, &[]).unwrap();
    assert_eq!(unknown[2..], [DEFAULT_RSP, 0x02, 0x81], "UNSUP_COMMAND");
    let short = rig.answered(SPECIFIC, IDENTIFY_CMD, &[5]).unwrap();
    assert_eq!(short[2..], [DEFAULT_RSP, IDENTIFY_CMD, 0x80], "MALFORMED_COMMAND");
    let received = rig.answered(GLOBAL, 0x11, &[0x00, 0x10]).unwrap();
    assert_eq!(received[2..], [0x12, 0x01, IDENTIFY_CMD, IDENTIFY_QUERY, TRIGGER_EFFECT]);
    let generated = rig.answered(GLOBAL, 0x13, &[0x00, 0x10]).unwrap();
    assert_eq!(generated[2..], [0x14, 0x01, QUERY_RESPONSE]);
    let attributes = rig.answered(GLOBAL, 0x0C, &[0x00, 0x00, 0x10]).unwrap();
    assert_eq!(attributes[2..], [0x0D, 0x01, 0x00, 0x00, T_U16, 0xFD, 0xFF, T_U16], "IdentifyTime and ClusterRevision (ZCL8 Table 3-31)");
    let revision = rig.answered(GLOBAL, READ_ATTRIBUTES, &CLUSTER_REVISION.to_le_bytes()).unwrap();
    assert_eq!(revision[2..], [0x01, 0xFD, 0xFF, 0x00, T_U16, 2, 0]);
    let reporting = rig.answered(GLOBAL, 0x06, &[0x00, 0x00, 0x00, T_U16, 1, 0, 60, 0, 1, 0]).unwrap();
    assert_eq!(reporting[2..], [0x07, 0x8C, 0x00, 0x00, 0x00], "IdentifyTime is not reportable");
    assert!(rig.stack.app().commands.is_empty());
}

#[test]
fn reset_to_factory_defaults_ends_the_identification_and_tells_it() {
    let mut rig = Rig::joined(None);
    rig.answered(SPECIFIC, IDENTIFY_CMD, &[30, 0]);
    let short = rig.short();
    rig.net.coord.zcl(short, BASIC, SPECIFIC, RESET_TO_FACTORY_DEFAULTS, &[]);
    rig.run(100);
    let told: Vec<Told> = rig.told().into_iter().map(|t| t.1).collect();
    assert_eq!(told, [Told::Identify(EP, 30), Told::Identify(EP, 0), Told::Identify(OTHER, 0)], "ZCL8 3.2.2.3.1: IdentifyTime back to its default 0, on every endpoint with Identify");
    assert_eq!(rig.time(), 0);
}

#[test]
fn an_identification_off_the_network_ends_at_its_time_too() {
    let mut rig = Rig::joined(None);
    rig.answered(SPECIFIC, IDENTIFY_CMD, &[4, 0]);
    rig.stack.leave();
    rig.run(1);
    assert_ne!(rig.stack.state(), State::Up, "left");
    let at = rig.told()[0].0;
    rig.run(4_000);
    assert_eq!(rig.told().last(), Some(&(at + 4_000, Told::Identify(EP, 0))));
}

#[test]
fn one_endpoint_identifies_at_a_time_and_the_one_that_starts_ends_the_other() {
    let mut rig = Rig::joined(None);
    rig.answered(SPECIFIC, IDENTIFY_CMD, &[30, 0]);
    let short = rig.short();
    let aps = rig.net.coord.aps_frame(0x40, OTHER, IDENTIFY, 0x0104, 1, &[0x01, 0x77, IDENTIFY_CMD, 9, 0]);
    rig.net.coord.nwk_data(short, &aps);
    rig.run(100);
    let told: Vec<Told> = rig.told().into_iter().map(|t| t.1).collect();
    assert_eq!(told, [Told::Identify(EP, 30), Told::Identify(EP, 0), Told::Identify(OTHER, 9)], "the first told its end before the second its start");
    assert_eq!((rig.time(), rig.stack.with_app(|_, cx| cx.identify_time(OTHER))), (0, 9));
    rig.run(9_000);
    assert_eq!(rig.told().last().map(|t| t.1), Some(Told::Identify(OTHER, 0)));
    assert_eq!(rig.told().len(), 4);
}
