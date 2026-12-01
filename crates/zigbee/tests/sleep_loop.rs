use crate::sim::sleep::{input, slept, Slept};
use crate::sim::Listening;
use crate::sim::*;
use zigbee::hal::{Depth, Hal, Wake};
use zigbee::mac::Role;
use zigbee::stack::{run_once, Application, Attr, AttrInfo, Commissioning, CommissioningStatus, Cx, Endpoint, Idle, Mode, NodeInfo, PollRate, ReportDefault, Stack, State, Status, ZclCommand};
use zigbee::util::{due, Long};

pub(crate) const EXT: u64 = 0x00124B00_0000_5EE9;
const EP: u8 = 1;
const TEMPERATURE: u16 = 0x0402;
const MEASURED: u16 = 0x0000;
const T_S16: u8 = 0x29;
const SAMPLE_MS: u32 = 300_000;
const HOUR_MS: u32 = 3_600_000;
const BUTTON: u8 = 1;
const JOIN_BUTTON: u8 = 2;
const RECEIVE_WINDOW_MS: u32 = 50;
const POLLS: PollRate = PollRate { long_ms: 2 * HOUR_MS, short_ms: 500 };
const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: 0x0104, device_id: 0x0302, device_version: 0, in_clusters: &[0x0000, TEMPERATURE], out_clusters: &[] }];
pub(crate) const MEASURED_VALUE: Attr = Attr { ep: EP, cluster: TEMPERATURE, id: MEASURED, mfr: None };
const REPORTS: [ReportDefault; 1] = [ReportDefault::new(MEASURED_VALUE, 1, 0, 1)];

pub(crate) struct Sensor {
    pub(crate) value: i16,
    pub(crate) sample_at: u32,
    pub(crate) ticks: u32,
    pub(crate) woken: Vec<(u32, Wake)>,
    pub(crate) joins_on_request: bool,
}

impl Sensor {
    pub(crate) fn new(now: u32, joins_on_request: bool) -> Sensor {
        Sensor { value: 2_100, sample_at: now.wrapping_add(SAMPLE_MS), ticks: 0, woken: vec![], joins_on_request }
    }
}

impl Application for Sensor {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if (ep, cluster, mfr) == (EP, TEMPERATURE, None) {
            each(MEASURED, AttrInfo { ty: T_S16, writable: false, reportable: true });
        }
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, out: &mut Long) {
        out.u16(self.value as u16);
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }

    fn tick<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        self.ticks += 1;
        if cx.joined() && due(now, self.sample_at) {
            self.value += 1;
            cx.changed(MEASURED_VALUE);
            self.sample_at = self.sample_at.wrapping_add(SAMPLE_MS);
        }
    }

    fn next_deadline(&self, _now: u32, joined: bool) -> Option<u32> {
        joined.then_some(self.sample_at)
    }

    fn announces(&self, at: Attr) -> bool {
        at == MEASURED_VALUE
    }

    fn default_reports(&self) -> &'static [ReportDefault] {
        &REPORTS
    }

    fn commissioning(&self) -> Commissioning {
        if self.joins_on_request {
            Commissioning::ON_REQUEST
        } else {
            Commissioning::AUTO
        }
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, _joined: bool) {
        cx.set_poll(POLLS);
    }

    fn woke<H: Hal>(&mut self, cx: &mut Cx<'_, H>, why: Wake) {
        self.woken.push((cx.now(), why));
        match why {
            Wake::Input(BUTTON) => {
                self.value += 100;
                cx.changed(MEASURED_VALUE);
            }
            Wake::Input(JOIN_BUTTON) if !cx.joined() => cx.commission(Mode::Steering),
            _ => {}
        }
    }
}

pub(crate) struct Rig {
    pub(crate) net: Net,
    pub(crate) port: usize,
    pub(crate) stack: Stack<SimHal, Sensor>,
}

pub(crate) fn node() -> NodeInfo {
    NodeInfo { role: SLEEPY, mains_powered: false, ..IDENTITY }
}

impl Rig {
    fn new(joins_on_request: bool) -> Rig {
        let mut net = Net::new();
        net.coord.holds_for_sleepy = cfg!(feature = "sleepy");
        let port = net.air.borrow_mut().add_port(EXT);
        {
            let mut air = net.air.borrow_mut();
            let p = &mut air.ports[port];
            (p.retain_every, p.measures_noise, p.no_black_box) = (None, false, true);
        }
        let hal = SimHal { air: net.air.clone(), id: port, bx: Box::new(zigbee::BlackBox::EMPTY) };
        let stack = Stack::with(hal, node(), |now| Sensor::new(now, joins_on_request));
        Rig { net, port, stack }
    }

    pub(crate) fn joined() -> Rig {
        let mut rig = Rig::new(false);
        for _ in 0..20_000 {
            let commissioned = rig.stack.commissioning_status() == CommissioningStatus::Success;
            if rig.stack.state() == State::Up && commissioned && rig.net.coord.devices.iter().any(|d| d.ext == EXT && d.announced && d.verified) {
                rig.bind();
                while rig.stack.fast_poll_until(rig.now()).is_some() {
                    rig.run(1);
                }
                rig.run(10_000);
                slept(rig.port);
                return rig;
            }
            rig.run(1);
        }
        panic!("the sensor did not join");
    }

    pub(crate) fn run(&mut self, ms: u32) {
        for _ in 0..ms {
            self.net.run(1);
            self.stack.step();
        }
    }

    fn bind(&mut self) {
        self.bind_to(COORD_EXT);
    }

    fn bind_to(&mut self, dst: u64) {
        let mut p = EXT.to_le_bytes().to_vec();
        p.push(EP);
        p.extend_from_slice(&TEMPERATURE.to_le_bytes());
        p.push(3);
        p.extend_from_slice(&dst.to_le_bytes());
        p.push(1);
        let short = self.stack.short_address();
        let seq = self.net.coord.zdo(short, 0x0021, &p);
        let answered = |rig: &Rig| rig.net.coord.last_zdo(short, 0x8021).is_some_and(|r| r[0] == seq);
        for _ in 0..5_000 {
            if answered(self) {
                break;
            }
            self.run(1);
        }
        assert!(answered(self), "answered");
        assert_eq!(self.net.coord.last_zdo(short, 0x8021).unwrap()[1], 0x00, "bound");
    }

    pub(crate) fn turn(&mut self) -> Wake {
        let why = run_once(&mut self.stack);
        self.net.coord.poll();
        why
    }

    pub(crate) fn now(&self) -> u32 {
        self.net.now()
    }

    pub(crate) fn reports(&self) -> Vec<i16> {
        let short = self.stack.short_address();
        let frames = self.net.coord.zcl_rx.iter().filter(|(src, c, f)| *src == short && *c == TEMPERATURE && f.get(2) == Some(&0x0A));
        frames.map(|(_, _, f)| i16::from_le_bytes([f[6], f[7]])).collect()
    }

    fn sent_at(&self, at: u32) -> usize {
        self.net.air.borrow().log.iter().filter(|(t, from, _)| *t == at && *from == self.port).count()
    }

    fn listening(&self) -> Listening {
        let air = self.net.air.borrow();
        air.ports[self.port].listening(air.now)
    }
}

#[test]
fn an_hour_of_a_sensor_is_a_sleep_for_each_deadline_and_a_step_for_each_piece_of_work() {
    let mut rig = Rig::joined();
    rig.turn();
    slept(rig.port);
    let start = rig.now();
    let heard = rig.listening();
    let mut was_sample = rig.stack.app().sample_at == start;
    let (mut samples, mut expected, mut steps) = (vec![], vec![], vec![]);
    while samples.len() < 12 {
        let sample = rig.stack.app().sample_at;
        let sample = if was_sample { sample.wrapping_add(SAMPLE_MS) } else { sample };
        let at = sample;
        let (ticks, reports) = (rig.stack.app().ticks, rig.reports().len());
        assert_eq!(rig.turn(), Wake::Timer);
        steps.push((was_sample, rig.stack.app().ticks - ticks, rig.reports().len() - reports));
        assert_eq!(rig.now(), at, "woken at the deadline");
        assert_eq!(rig.stack.next_deadline(at), Some(at), "a deadline of the stack's, due");
        assert_eq!(rig.stack.idle(), Idle::Busy, "and work for the next step");
        expected.push(at);
        was_sample = at == sample;
        if was_sample {
            samples.push(at);
        }
    }
    assert!(rig.now().wrapping_sub(start) <= HOUR_MS, "12 samples, one every 5 minutes, in an hour");
    let slept = slept(rig.port);
    assert_eq!(slept.iter().map(|s| s.woke_at).collect::<Vec<_>>(), expected, "a sleep for each deadline");
    assert!(slept.iter().all(|s| (s.depth, s.listening, s.why) == (Depth::Deep, false, Wake::Timer) && s.until == Some(s.woke_at)), "{slept:?}");
    assert_eq!(expected, samples, "no wake but for the samples: no silence of the parent to wake for, and no keep-alive for a parent that answers no timeout request");
    for (i, &(sample, ticks, reports)) in steps.iter().enumerate() {
        let want = if sample { (2, 1) } else { (1, 0) };
        assert_eq!((ticks, reports), want, "turn {i}: one step for the wake, one more for the report of a sample, none without work");
    }
    let now = rig.listening();
    let switched_on = if cfg!(feature = "sleepy") { 0 } else { expected.len() as u32 };
    assert_eq!((now.ms - heard.ms, now.switched_on - heard.switched_on), (0, switched_on), "the receiver is on only while awake, and with the sleepy feature only after a poll, of which a sensor polling every two hours makes none in the hour");
    assert_eq!(rig.stack.state(), State::Up);
}

#[cfg(feature = "sleepy")]
#[test]
fn a_bound_on_the_polling_period_set_by_the_application_wakes_the_loop_for_a_poll_that_often() {
    const AT_MOST_MS: u32 = 7_000;
    let mut rig = Rig::joined();
    rig.stack.with_app(|_, cx| cx.poll_at_most(Some(AT_MOST_MS)));
    rig.turn();
    let start = rig.now();
    while rig.now().wrapping_sub(start) < 60_000 {
        rig.turn();
    }
    let air = rig.net.air.borrow();
    let request = |f: &[u8]| zigbee::mac::Header::parse(f).is_some_and(|(h, at)| h.frame_type == zigbee::mac::FRAME_CMD && f.get(at) == Some(&zigbee::mac::CMD_DATA_REQ));
    let polls: Vec<u32> = air.log.iter().filter(|e| e.1 == rig.port && e.0 >= start && request(&e.2)).map(|e| e.0).collect();
    let gaps: Vec<u32> = polls.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(polls.len() >= 8 && polls[0] - start <= AT_MOST_MS && gaps.iter().all(|g| *g <= AT_MOST_MS), "a long poll period of two hours, bounded to {AT_MOST_MS} ms by Cx::poll_at_most: the loop sleeps no longer than that between Data Requests: {polls:?}");
}

#[test]
fn an_input_in_a_sleep_is_told_to_the_application_and_reported_in_the_same_wake() {
    let mut rig = Rig::joined();
    if rig.stack.app().sample_at == rig.now() {
        rig.turn();
    }
    let sample = rig.stack.app().sample_at;
    let pressed = rig.now().wrapping_add(sample.wrapping_sub(rig.now()) / 2);
    input(rig.port, pressed, Wake::Input(BUTTON));
    let (reports, value) = (rig.reports().len(), rig.stack.app().value);
    slept(rig.port);
    assert_eq!(rig.turn(), Wake::Input(BUTTON));
    assert_eq!(rig.now(), pressed);
    assert_eq!(rig.stack.app().woken.iter().filter(|w| w.1 == Wake::Input(BUTTON)).collect::<Vec<_>>(), [&(pressed, Wake::Input(BUTTON))]);
    assert_eq!(rig.turn(), Wake::Timer);
    assert_eq!(rig.reports()[reports..], [value + 100], "reported");
    assert_eq!(rig.sent_at(pressed), 1, "at the press, in the same wake");
    let slept = slept(rig.port);
    assert_eq!(slept.iter().map(|s| (s.at, s.until, s.why)).collect::<Vec<_>>(), [(slept[0].at, Some(sample), Wake::Input(BUTTON)), (pressed, Some(sample), Wake::Timer)]);
    assert_eq!(rig.now(), sample, "the periodic deadline did not move");
}

#[test]
fn off_a_network_the_sensor_sleeps_without_a_timer_until_a_button_starts_the_join() {
    let mut rig = Rig::new(true);
    let start = rig.now();
    input(rig.port, start.wrapping_add(5_000), Wake::Input(JOIN_BUTTON));
    rig.stack.step();
    assert_eq!(rig.stack.idle(), Idle::Forever);
    assert_eq!(rig.turn(), Wake::Input(JOIN_BUTTON));
    assert_eq!(slept(rig.port), [Slept { at: start, until: None, depth: Depth::Deep, listening: false, woke_at: start + 5_000, why: Wake::Input(JOIN_BUTTON) }]);
    assert!(matches!(rig.stack.idle(), Idle::Busy | Idle::Until(_)), "{:?}", rig.stack.idle());
    for _ in 0..2_000 {
        if rig.stack.state() == State::Up {
            break;
        }
        rig.turn();
    }
    assert_eq!(rig.stack.state(), State::Up, "joined through the loop");
    let joining = slept(rig.port);
    assert!(joining.iter().all(|s| s.until.is_some()), "{joining:?}");
    assert!(joining.iter().filter(|s| s.listening).all(|s| s.depth == Depth::Light), "listening while it joins: {joining:?}");
    assert!(matches!(rig.stack.idle(), Idle::Busy | Idle::Until(_)));
}

#[test]
fn a_sensor_that_joins_through_the_loop_listens_until_its_trust_center_link_key_is_verified() {
    let mut rig = Rig::new(false);
    for _ in 0..2_000 {
        if rig.stack.state() == State::Up {
            break;
        }
        rig.turn();
    }
    assert_eq!(rig.stack.state(), State::Up, "joined through the loop");
    slept(rig.port);
    let verified = |rig: &Rig| rig.net.coord.devices.iter().any(|d| d.ext == EXT && d.verified);
    for _ in 0..2_000 {
        if verified(&rig) {
            break;
        }
        rig.turn();
    }
    assert!(verified(&rig), "the link key exchange ended within the loop");
    let exchange = slept(rig.port);
    let listening = |s: &Slept| s.listening && s.depth == Depth::Light;
    match cfg!(feature = "sleepy") {
        false => assert!(!exchange.is_empty() && exchange.iter().all(listening), "{exchange:?}"),
        true => {
            let windows: Vec<&Slept> = exchange.iter().filter(|s| s.listening).collect();
            assert!(!windows.is_empty() && windows.iter().all(|s| listening(s) && s.until.is_some_and(|u| u - s.at <= RECEIVE_WINDOW_MS)), "polled for the answers, listening only in the window after a poll: {exchange:?}");
        }
    }
    for _ in 0..3 {
        rig.turn();
    }
    let after = slept(rig.port);
    let in_a_window = |s: &Slept| cfg!(feature = "sleepy") && s.until.is_some_and(|u| u - s.at <= RECEIVE_WINDOW_MS);
    assert!(!after.is_empty() && after.iter().all(|s| !s.listening || in_a_window(s)), "the receiver off once the key is confirmed, but for the window after a poll: {after:?}");
}

#[test]
fn a_report_to_a_binding_of_unknown_address_polls_fast_while_the_address_is_asked_for() {
    let unknown = 0x00124B00_0000_00E1u64;
    let mut rig = Rig::joined();
    rig.stack.stay_awake(zigbee::stack::Holder::App, 2_000);
    rig.bind_to(unknown);
    while rig.stack.fast_poll_until(rig.now()).is_some() {
        rig.run(1);
    }
    let (since, reports) = (rig.now(), rig.reports().len());
    while rig.reports().len() == reports {
        rig.turn();
    }
    let asked = rig.net.timed_nwk_sent_by(rig.port, since).into_iter().filter(|(_, _, h, p)| h.dst == 0xFFFD && p.get(9..17) == Some(&unknown.to_le_bytes()[..])).map(|(at, ..)| at).collect::<Vec<_>>();
    assert_eq!(asked.len(), 1, "NWK_addr_req for the binding's IEEE address");
    let until = rig.stack.fast_poll_until(asked[0]);
    let fast = cfg!(feature = "sleepy").then_some(asked[0] + 10_000);
    assert_eq!(until, fast, "polling fast for the answer the parent will hold, as long as the address is asked for");
}
