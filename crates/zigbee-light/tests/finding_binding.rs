use crate::application::Rig;
use crate::sim::*;
use bulb_core::command::Command;
use zigbee::hal::Hal;
use zigbee::mac::Role;
use zigbee::nwk;
use zigbee::stack::finding_binding::{fits, NOT_BOUND, QUERY_WINDOW_MS, RESPONDENTS, ZDO_WAIT_MS};

const _: () = assert!(RESPONDENTS >= 1, "BDB 6.6: room for at least one Identify Query Response");
use zigbee::stack::{Application, Attr, AttrInfo, Commissioning, CommissioningStatus, Cx, Endpoint, Event, Mode, NodeInfo, PollRate, Stack, State, Status, ZclCommand};
use zigbee::util::Long;

const SWITCH_EXT: u64 = 0x00124B00_0000_F1B1;
const EP: u8 = 3;
const BASIC: u16 = 0x0000;
const IDENTIFY: u16 = 0x0003;
const GROUPS: u16 = 0x0004;
const SCENES: u16 = 0x0005;
const ON_OFF: u16 = 0x0006;
const LEVEL: u16 = 0x0008;
const COLOR: u16 = 0x0300;
const WINDOW_COVERING: u16 = 0x0102;
const TEMPERATURE: u16 = 0x0402;
const IEEE_ADDR_REQ: u16 = 0x0001;
const SIMPLE_DESC_REQ: u16 = 0x0004;
const BIND_REQ: u16 = 0x0021;
const MGMT_BIND_REQ: u16 = 0x0033;
const IDENTIFY_QUERY: u8 = 0x01;
const GROUP: u16 = 0x2B2B;
const FAKE: u16 = 0x4444;
const FAKE_EXT: u64 = 0x00AB_CDEF_0000_4444;
const SWITCH: Endpoint = Endpoint { id: EP, profile: 0x0104, device_id: 0x0103, device_version: 1, in_clusters: &[BASIC, IDENTIFY], out_clusters: &[IDENTIFY, GROUPS, SCENES, ON_OFF, LEVEL, WINDOW_COVERING] };
const SENSOR: Endpoint = Endpoint { id: EP, profile: 0x0104, device_id: 0x0302, device_version: 1, in_clusters: &[BASIC, IDENTIFY, TEMPERATURE], out_clusters: &[IDENTIFY, ON_OFF] };
const _: () = assert!(fits(&SWITCH) && fits(&SENSOR), "BDB 6.6: the binding table holds every cluster an initiator could bind");
const WIDE_OUT: [u16; zigbee::stack::limits::BINDINGS + 1] = {
    let mut out = [0xFC00; zigbee::stack::limits::BINDINGS + 1];
    let mut i = 0;
    while i < out.len() {
        out[i] += i as u16;
        i += 1;
    }
    out
};
const WIDE: Endpoint = Endpoint { out_clusters: &WIDE_OUT, ..SENSOR };

#[derive(Default)]
struct Switch {
    sensor: bool,
    wide: bool,
    on_request: bool,
    statuses: Vec<CommissioningStatus>,
    bound: Vec<(u8, u16)>,
}

impl Application for Switch {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        (index == 0).then_some(if self.wide { WIDE } else if self.sensor { SENSOR } else { SWITCH })
    }

    fn attributes(&self, _ep: u8, _cluster: u16, _mfr: Option<u16>, _each: &mut dyn FnMut(u16, AttrInfo)) {}

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _out: &mut Long) {}

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, _joined: bool) {
        cx.set_poll(PollRate { long_ms: 60_000, short_ms: 500 });
    }

    fn commissioning(&self) -> Commissioning {
        match self.on_request {
            true => Commissioning::ON_REQUEST,
            false => Commissioning::AUTO,
        }
    }

    fn commissioned<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, status: CommissioningStatus) {
        self.statuses.push(status);
    }

    fn event<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, event: Event<'_>) {
        if let Event::Bound { ep, cluster } = event {
            self.bound.push((ep, cluster));
        }
    }
}

fn aps_sent(net: &Net, port: usize, since: u32) -> Vec<(u16, u16, Vec<u8>)> {
    net.nwk_sent_by(port, since).into_iter().filter(|(_, h, p)| h.frame_type == nwk::FRAME_DATA && p.len() >= 8).map(|(_, h, p)| (h.dst, u16::from_le_bytes([p[2], p[3]]), p[8..].to_vec())).collect()
}

struct Light {
    rig: Rig<Switch>,
    bulb: usize,
}

impl Light {
    fn new() -> Light {
        let mut rig = Rig::new(Switch::default());
        let bulb = rig.net.join_node();
        let mut light = Light { rig, bulb };
        for _ in 0..30_000 {
            if light.rig.stack.state() == State::Up && light.rig.net.coord.devices.iter().any(|d| d.ext == crate::sim::rig::EXT && d.announced && d.verified) {
                light.rig.run(20_000);
                return light;
            }
            light.rig.run(1);
        }
        panic!("the switch did not join");
    }

    fn bulb_short(&self) -> u16 {
        self.rig.net.nodes[self.bulb].short()
    }

    fn bulb_ext(&self) -> u64 {
        let id = self.rig.net.nodes[self.bulb].id;
        self.rig.net.air.borrow().ports[id].ext
    }

    fn identify(&mut self, seconds: u16) {
        let short = self.bulb_short();
        self.rig.net.coord.zcl(short, IDENTIFY, 0x11, 0x00, &seconds.to_le_bytes());
        self.rig.run(100);
    }

    fn find(&mut self, mode: Mode) -> CommissioningStatus {
        let before = self.rig.stack.app().statuses.len();
        self.rig.stack.commission(mode);
        for _ in 0..30_000 {
            if self.rig.stack.app().statuses.len() > before {
                return self.rig.stack.app().statuses[before];
            }
            self.rig.run(1);
        }
        panic!("finding and binding did not end");
    }

    fn bindings(&mut self) -> Vec<(u8, u16, Option<u64>, Option<u16>, u8)> {
        let mut out = vec![];
        loop {
            let rsp = self.rig.zdo(MGMT_BIND_REQ, &[out.len() as u8]);
            assert_eq!(rsp[0], 0x00, "Mgmt_Bind_rsp SUCCESS");
            if rsp[3] == 0 {
                assert_eq!(rsp[1] as usize, out.len());
                return out;
            }
            self.page(&rsp[4..], rsp[3], &mut out);
        }
    }

    fn page(&self, mut r: &[u8], count: u8, out: &mut Vec<(u8, u16, Option<u64>, Option<u16>, u8)>) {
        for _ in 0..count {
            let (src_ep, cluster, mode) = (r[8], u16::from_le_bytes([r[9], r[10]]), r[11]);
            assert_eq!(u64::from_le_bytes(r[..8].try_into().unwrap()), crate::sim::rig::EXT);
            match mode {
                0x01 => {
                    out.push((src_ep, cluster, None, Some(u16::from_le_bytes([r[12], r[13]])), 0));
                    r = &r[14..];
                }
                _ => {
                    out.push((src_ep, cluster, Some(u64::from_le_bytes(r[12..20].try_into().unwrap())), None, r[20]));
                    r = &r[21..];
                }
            }
        }
    }
}

#[cfg(feature = "router")]
#[test]
fn a_switch_binds_on_off_and_level_to_an_identifying_light() {
    let mut l = Light::new();
    l.identify(180);
    let since = l.rig.net.now();
    assert_eq!(l.find(Mode::FindingBinding { ep: EP }), CommissioningStatus::Success);
    let sent = aps_sent(&l.rig.net, l.rig.port, since);
    let query: Vec<_> = sent.iter().filter(|(_, c, z)| *c == IDENTIFY && z.get(2) == Some(&IDENTIFY_QUERY)).collect();
    assert_eq!(query.len(), 1, "one Identify Query (BDB 8.5 step 3)");
    assert_eq!(query[0].0, 0xFFFF, "to every node");
    let short = l.bulb_short();
    assert!(sent.iter().any(|(dst, c, z)| (*dst, *c) == (short, SIMPLE_DESC_REQ) && z[1..] == [short.to_le_bytes()[0], short.to_le_bytes()[1], 1]), "a Simple_Desc_req to the respondent for its endpoint 1 (step 5)");
    let ext = l.bulb_ext();
    let want = vec![(EP, ON_OFF, Some(ext), None, 1), (EP, LEVEL, Some(ext), None, 1)];
    assert_eq!(l.bindings(), want, "two entries, the coordinator's Mgmt_Bind_req shows them (BDB 6.6)");
    assert_eq!(l.rig.stack.app().bound, [(EP, ON_OFF), (EP, LEVEL)], "each told");
    assert_eq!(l.rig.stack.commissioning_status(), CommissioningStatus::Success);
    #[cfg(feature = "zcl-client")]
    {
        let commands = l.rig.net.nodes[l.bulb].commands.len();
        l.rig.stack.with_app(|_, cx| cx.send(EP, zigbee::stack::Dest::Bindings, ON_OFF, 0x01, &[], Default::default())).expect("sent through the binding");
        l.rig.run(500);
        assert!(l.rig.net.nodes[l.bulb].commands[commands..].contains(&Command::On), "the On of the application reaches the light, unicast through its binding");
    }
    let _ = Command::On;
}

#[cfg(feature = "router")]
#[test]
fn clusters_without_a_counterpart_are_not_bound() {
    let mut l = Light::new();
    l.identify(180);
    l.find(Mode::FindingBinding { ep: EP });
    let clusters: Vec<u16> = l.bindings().into_iter().map(|b| b.1).collect();
    assert_eq!(clusters, [ON_OFF, LEVEL]);
    assert!(!clusters.contains(&WINDOW_COVERING), "the switch's Window Covering client finds no server on the light");
    assert!(!clusters.contains(&COLOR), "the light's Color Control server finds no client on the switch");
    for c in [IDENTIFY, GROUPS, SCENES] {
        assert!(NOT_BOUND.contains(&c) && !clusters.contains(&c), "{c:#06x} on both, but not bound");
    }
}

#[cfg(feature = "router")]
#[test]
fn running_it_twice_creates_no_duplicate_bindings() {
    let mut l = Light::new();
    l.identify(180);
    assert_eq!(l.find(Mode::FindingBinding { ep: EP }), CommissioningStatus::Success);
    let first = l.bindings();
    assert_eq!(l.find(Mode::FindingBinding { ep: EP }), CommissioningStatus::Success);
    assert_eq!(l.bindings(), first);
    assert_eq!(l.rig.stack.app().bound.len(), 2, "nothing new to tell the second time");
}

#[cfg(feature = "router")]
#[test]
fn bindings_made_this_way_survive_a_battery_swap() {
    let mut l = Light::new();
    l.identify(180);
    l.find(Mode::FindingBinding { ep: EP });
    l.rig.run(1_000);
    let before = l.bindings();
    l.rig.restart(Switch::default());
    l.rig.run(2_000);
    assert_eq!(l.rig.stack.state(), State::Up);
    assert_eq!(l.bindings(), before, "stored with the tables");
}

#[cfg(feature = "router")]
#[test]
fn a_full_binding_table_ends_with_binding_table_full() {
    let fill = |l: &mut Light, n: u16| {
        for i in 0..n {
            let mut p = crate::sim::rig::EXT.to_le_bytes().to_vec();
            p.push(EP);
            p.extend_from_slice(&(0xFC00 + i).to_le_bytes());
            p.push(3);
            p.extend_from_slice(&COORD_EXT.to_le_bytes());
            p.push(1);
            assert_eq!(l.rig.zdo(BIND_REQ, &p)[0], 0x00);
        }
    };
    use zigbee::stack::limits::BINDINGS;
    let mut l = Light::new();
    fill(&mut l, BINDINGS as u16 - 2);
    l.identify(180);
    assert_eq!(l.find(Mode::FindingBinding { ep: EP }), CommissioningStatus::Success, "the last two free entries");
    assert_eq!(l.bindings().len(), BINDINGS);
    let mut l = Light::new();
    fill(&mut l, BINDINGS as u16 - 1);
    l.identify(180);
    assert_eq!(l.find(Mode::FindingBinding { ep: EP }), CommissioningStatus::BindingTableFull, "one too few (BDB 8.5 step 8)");
    let clusters: Vec<u16> = l.bindings().into_iter().map(|b| b.1).collect();
    assert_eq!(clusters[BINDINGS - 1..], [ON_OFF], "the first match took the last entry");
    assert_eq!(l.rig.stack.commissioning_status(), CommissioningStatus::BindingTableFull);
}

#[cfg(all(feature = "router", feature = "groups"))]
#[test]
fn a_group_binding_adds_the_target_to_the_group() {
    let mut l = Light::new();
    l.identify(180);
    let since = l.rig.net.now();
    assert_eq!(l.find(Mode::FindingBindingGroup { ep: EP, group: GROUP }), CommissioningStatus::Success);
    assert_eq!(l.bindings(), [(EP, ON_OFF, None, Some(GROUP), 0), (EP, LEVEL, None, Some(GROUP), 0)], "group entries, no IEEE address needed");
    let short = l.bulb_short();
    let sent = aps_sent(&l.rig.net, l.rig.port, since);
    assert!(!sent.iter().any(|(_, c, _)| *c == IEEE_ADDR_REQ));
    let add: Vec<_> = sent.iter().filter(|(dst, c, z)| (*dst, *c) == (short, GROUPS) && z.get(2) == Some(&0x00)).collect();
    assert_eq!(add.len(), 1, "one Add Group, unicast to the respondent (BDB 8.5 step 10)");
    assert_eq!(add[0].2[3..], [GROUP.to_le_bytes()[0], GROUP.to_le_bytes()[1], 0]);
    l.rig.net.nodes[l.bulb].commands.clear();
    l.rig.net.coord.zcl_group(GROUP, ON_OFF, 0x00, &[]);
    l.rig.run(500);
    assert!(l.rig.net.nodes[l.bulb].commands.contains(&Command::Off), "the light is in the group");
}

#[test]
fn finding_and_binding_off_the_network_is_refused() {
    let mut rig = Rig::new(Switch { on_request: true, ..Switch::default() });
    rig.run(10);
    let since = rig.net.now();
    rig.stack.commission(Mode::FindingBinding { ep: EP });
    rig.run(QUERY_WINDOW_MS + 100);
    assert_eq!(rig.stack.app().statuses, [CommissioningStatus::NotOnANetwork], "BDB 8.5 step 1");
    assert_eq!(rig.stack.commissioning_status(), CommissioningStatus::NotOnANetwork);
    assert!(aps_sent(&rig.net, rig.port, since).iter().all(|(_, c, _)| *c != IDENTIFY), "no frame of the procedure");
}

const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };
const SHORT_MS: u32 = 500;

struct Sleepy {
    net: Net,
    port: usize,
    stack: Stack<SimHal, Switch>,
}

impl Sleepy {
    fn joined() -> Sleepy {
        Sleepy::joined_as(Switch { sensor: true, ..Switch::default() })
    }

    fn joined_as(app: Switch) -> Sleepy {
        let mut net = Net::new();
        net.coord.holds_for_sleepy = cfg!(feature = "sleepy");
        let port = net.air.borrow_mut().add_port(SWITCH_EXT);
        let hal = SimHal { air: net.air.clone(), id: port, bx: Box::new(zigbee::BlackBox::EMPTY) };
        let node = NodeInfo { role: SLEEPY, mains_powered: false, ..IDENTITY.node() };
        let stack = Stack::with(hal, node, |_| app);
        let mut s = Sleepy { net, port, stack };
        for _ in 0..30_000 {
            if s.stack.state() == State::Up && s.net.coord.devices.iter().any(|d| d.ext == SWITCH_EXT && d.announced && d.verified) {
                while s.stack.fast_poll_until(s.net.now()).is_some() {
                    s.run(1);
                }
                s.run(70_000);
                s.stack.app_mut().statuses.clear();
                return s;
            }
            s.run(1);
        }
        panic!("the sleepy switch did not join");
    }

    fn run(&mut self, ms: u32) {
        for _ in 0..ms {
            self.net.run(1);
            self.stack.step();
        }
    }

    fn short(&self) -> u16 {
        self.stack.short_address()
    }

    fn polls(&self, since: u32) -> Vec<u32> {
        let air = self.net.air.borrow();
        air.log.iter().filter(|e| e.1 == self.port && e.0 >= since && e.2.get(3..).is_some_and(|_| mac::Header::parse(&e.2).is_some_and(|(h, off)| h.frame_type == mac::FRAME_CMD && e.2.get(off) == Some(&mac::CMD_DATA_REQ)))).map(|e| e.0).collect()
    }

    fn from(&mut self, src: u16, src_ep: u8, cluster: u16, profile: u16, payload: &[u8]) {
        let aps = self.net.coord.aps_frame(0x00, if profile == 0 { 0 } else { EP }, cluster, profile, src_ep, payload);
        let dst = self.short();
        let mut h = self.net.coord.header(nwk::FRAME_DATA, dst, 30);
        h.src = src;
        self.net.coord.nwk_send(h, &aps, None);
    }

    fn query_seq(&self, since: u32) -> Option<u8> {
        aps_sent(&self.net, self.port, since).into_iter().find(|(dst, c, z)| (*dst, *c) == (0xFFFF, IDENTIFY) && z.get(2) == Some(&IDENTIFY_QUERY)).map(|(_, _, z)| z[1])
    }

    fn asked(&self, since: u32, dst: u16, cluster: u16) -> Vec<Vec<u8>> {
        aps_sent(&self.net, self.port, since).into_iter().filter(|(d, c, _)| (*d, *c) == (dst, cluster)).map(|(_, _, z)| z).collect()
    }
}

use zigbee::mac;

fn simple_descriptor(seq: u8, short: u16, ep: u8, ins: &[u16], outs: &[u16]) -> Vec<u8> {
    let mut d = vec![ep, 0x04, 0x01, 0x00, 0x01, 0x01, ins.len() as u8];
    ins.iter().for_each(|c| d.extend_from_slice(&c.to_le_bytes()));
    d.push(outs.len() as u8);
    outs.iter().for_each(|c| d.extend_from_slice(&c.to_le_bytes()));
    let mut p = vec![seq, 0x00];
    p.extend_from_slice(&short.to_le_bytes());
    p.push(d.len() as u8);
    p.extend_from_slice(&d);
    p
}

#[test]
fn with_nobody_identifying_the_status_is_no_identify_query_response() {
    let mut s = Sleepy::joined();
    let since = s.net.now();
    s.stack.commission(Mode::FindingBinding { ep: EP });
    assert_eq!(s.stack.commissioning_status(), CommissioningStatus::InProgress, "BDB 8.5 step 2");
    s.run(QUERY_WINDOW_MS + 200);
    assert!(s.query_seq(since).is_some(), "one broadcast of the Identify Query to 0xFFFF");
    let queries = aps_sent(&s.net, s.port, since).into_iter().filter(|(_, c, _)| *c == IDENTIFY).count();
    assert_eq!(queries, 1);
    assert_eq!(s.stack.app().statuses, [CommissioningStatus::NoIdentifyQueryResponse], "after the window (step 4)");
    if cfg!(feature = "sleepy") {
        let polls = s.polls(since);
        assert!(polls.windows(2).all(|w| w[1] - w[0] <= SHORT_MS), "fast polls through the window: {polls:?}");
        assert!(polls.len() >= (QUERY_WINDOW_MS / SHORT_MS) as usize, "{polls:?}");
        let end = s.net.now();
        s.run(10_000);
        assert!(s.polls(end).is_empty(), "slow again after it");
    }
}

#[cfg(feature = "sleepy")]
#[test]
fn a_respondent_that_never_sends_its_simple_descriptor_is_skipped_and_the_next_is_tried() {
    let mut s = Sleepy::joined();
    let since = s.net.now();
    s.stack.commission(Mode::FindingBinding { ep: EP });
    s.run(50);
    let seq = s.query_seq(since).expect("the query");
    s.from(0x0000, 1, IDENTIFY, 0x0104, &[0x19, seq, 0x00, 60, 0]);
    s.from(FAKE, 7, IDENTIFY, 0x0104, &[0x19, seq, 0x00, 60, 0]);
    s.from(FAKE, 7, IDENTIFY, 0x0104, &[0x19, seq, 0x00, 59, 0]);
    s.from(FAKE, 8, IDENTIFY, 0x0104, &[0x19, seq.wrapping_add(1), 0x00, 59, 0]);
    s.run(QUERY_WINDOW_MS);
    let first = s.asked(since, 0x0000, SIMPLE_DESC_REQ);
    assert_eq!(first.len(), 1, "the coordinator's endpoint 1 asked first");
    assert_eq!(first[0][1..], [0x00, 0x00, 1]);
    s.run(ZDO_WAIT_MS - 1_000);
    assert!(s.asked(since, FAKE, SIMPLE_DESC_REQ).is_empty(), "still waiting for the first");
    s.run(1_200);
    let second = s.asked(since, FAKE, SIMPLE_DESC_REQ);
    assert_eq!(second.len(), 1, "no answer within {ZDO_WAIT_MS} ms: the next respondent (step 6); the same one twice and one of another query are not respondents");
    assert_eq!(second[0][1..], [0x44, 0x44, 7]);
    s.from(FAKE, 0, 0x8004, 0x0000, &simple_descriptor(second[0][0], 0x5555, 7, &[ON_OFF], &[]));
    s.from(FAKE, 0, 0x8004, 0x0000, &simple_descriptor(second[0][0], FAKE, 8, &[ON_OFF], &[]));
    s.run(2 * SHORT_MS);
    assert!(s.asked(since, FAKE, IEEE_ADDR_REQ).is_empty(), "the descriptor of another node and the one of another endpoint, under the sequence number of the request, are not the answer to it (ZDO 2.4.4.2.5: NWKAddrOfInterest and the endpoint of the request)");
    s.from(FAKE, 0, 0x8004, 0x0000, &simple_descriptor(second[0][0], FAKE, 7, &[ON_OFF, GROUPS, LEVEL], &[TEMPERATURE]));
    s.run(2 * SHORT_MS);
    let ieee = s.asked(since, FAKE, IEEE_ADDR_REQ);
    assert_eq!(ieee.len(), 1, "its IEEE address is not known: IEEE_addr_req before the bindings (step 8)");
    assert_eq!(ieee[0][1..], [0x44, 0x44, 0, 0]);
    let mut rsp = vec![ieee[0][0], 0x00];
    rsp.extend_from_slice(&FAKE_EXT.to_le_bytes());
    rsp.extend_from_slice(&FAKE.to_le_bytes());
    s.from(FAKE, 0, 0x8001, 0x0000, &rsp);
    s.run(2 * SHORT_MS);
    assert_eq!(s.stack.app().statuses, [CommissioningStatus::Success]);
    assert_eq!(s.stack.app().bound, [(EP, ON_OFF), (EP, TEMPERATURE)], "its On/Off server to the sensor's client, the sensor's Temperature server to its client; Groups is not bound");
    let bound = s.stack.with_app(|_, cx| (cx.bound_nodes(EP, ON_OFF).collect::<Vec<_>>(), cx.bound_nodes(EP, TEMPERATURE).collect::<Vec<_>>(), cx.has_binding(EP, LEVEL)));
    assert_eq!(bound, (vec![Some(FAKE)], vec![Some(FAKE)], false), "bound to the IEEE address it was told, which resolves to the respondent; Level is no server of the sensor's");
    let end = s.net.now();
    s.run(10_000);
    assert!(s.polls(end).is_empty(), "slow polls after the end");
}

#[test]
fn an_endpoint_fits_while_the_binding_table_holds_its_bindable_clusters() {
    use zigbee::stack::limits::BINDINGS;
    const MANY: [u16; BINDINGS + 1] = [ON_OFF; BINDINGS + 1];
    let fit = |out: &'static [u16]| fits(&Endpoint { out_clusters: out, ..SWITCH });
    assert!(fits(&SWITCH) && fits(&SENSOR));
    assert!(fit(&MANY[..BINDINGS]) && !fit(&MANY), "{BINDINGS} bindings at most (BDB 6.6)");
    assert!(fit(&[IDENTIFY; BINDINGS + 1]), "Identify is not bound");
}

#[cfg(feature = "sleepy")]
#[test]
fn a_second_start_while_running_changes_nothing_and_a_failed_simple_descriptor_moves_on_at_once() {
    let mut s = Sleepy::joined();
    let since = s.net.now();
    s.stack.commission(Mode::FindingBinding { ep: EP });
    s.run(50);
    s.stack.commission(Mode::FindingBinding { ep: EP });
    s.run(50);
    assert_eq!(aps_sent(&s.net, s.port, since).into_iter().filter(|(_, c, _)| *c == IDENTIFY).count(), 1, "one Identify Query: the procedure already runs");
    let seq = s.query_seq(since).expect("the query");
    s.from(0x0000, 1, IDENTIFY, 0x0104, &[0x19, seq, 0x00, 60, 0]);
    s.from(FAKE, 7, IDENTIFY, 0x0104, &[0x19, seq, 0x00, 60, 0]);
    s.run(QUERY_WINDOW_MS);
    let first = s.asked(since, 0x0000, SIMPLE_DESC_REQ);
    assert_eq!(first.len(), 1);
    s.from(0x0000, 0, 0x8004, 0x0000, &[first[0][0], 0x81, 0x00, 0x00, 0]);
    s.run(2 * SHORT_MS);
    assert_eq!(s.asked(since, FAKE, SIMPLE_DESC_REQ).len(), 1, "DEVICE_NOT_FOUND: the next respondent without waiting {ZDO_WAIT_MS} ms (BDB 8.5 step 6)");
}

#[test]
fn an_endpoint_the_application_does_not_have_queries_nobody() {
    let mut s = Sleepy::joined();
    let since = s.net.now();
    s.stack.commission(Mode::FindingBinding { ep: EP + 1 });
    s.run(QUERY_WINDOW_MS + 200);
    assert_eq!(s.query_seq(since), None, "no Identify Query for an endpoint that is not there (BDB 3.0.1 8.5 step 3 is sent from the initiator's endpoint)");
    assert_eq!(s.stack.app().statuses, [CommissioningStatus::NoIdentifyQueryResponse], "so no response either");
    assert!(aps_sent(&s.net, s.port, since).is_empty());
}

#[test]
fn more_matches_than_the_binding_table_holds_bind_what_fits_and_end_with_binding_table_full() {
    use zigbee::stack::limits::BINDINGS;
    assert!(!fits(&WIDE) && WIDE_OUT.len() == BINDINGS + 1, "an endpoint whose bindable clusters do not fit the table (BDB 6.6)");
    let mut s = Sleepy::joined_as(Switch { wide: true, ..Switch::default() });
    let since = s.net.now();
    s.stack.commission(Mode::FindingBinding { ep: EP });
    s.run(50);
    let seq = s.query_seq(since).expect("the query");
    s.from(0x0000, 1, IDENTIFY, 0x0104, &[0x19, seq, 0x00, 60, 0]);
    s.run(QUERY_WINDOW_MS);
    let asked = s.asked(since, 0x0000, SIMPLE_DESC_REQ);
    assert_eq!(asked.len(), 1);
    s.from(0x0000, 0, 0x8004, 0x0000, &simple_descriptor(asked[0][0], 0x0000, 1, &WIDE_OUT, &[]));
    s.run(2 * SHORT_MS);
    assert_eq!(s.stack.app().statuses, [CommissioningStatus::BindingTableFull], "BDB 3.0.1 8.5 step 8");
    assert_eq!(s.stack.app().bound, WIDE_OUT[..BINDINGS].iter().map(|c| (EP, *c)).collect::<Vec<_>>(), "the first {BINDINGS} matches bound, the last left out");
    assert!(!s.stack.with_app(|_, cx| cx.has_binding(EP, WIDE_OUT[BINDINGS])));
}

#[cfg(feature = "sleepy")]
#[test]
fn an_ieee_addr_rsp_that_is_no_success_binds_nothing_and_the_wait_moves_on() {
    let mut s = Sleepy::joined();
    let since = s.net.now();
    s.stack.commission(Mode::FindingBinding { ep: EP });
    s.run(50);
    let seq = s.query_seq(since).expect("the query");
    s.from(FAKE, 7, IDENTIFY, 0x0104, &[0x19, seq, 0x00, 60, 0]);
    s.from(0x0000, 1, IDENTIFY, 0x0104, &[0x19, seq, 0x00, 60, 0]);
    s.run(QUERY_WINDOW_MS);
    let desc = s.asked(since, FAKE, SIMPLE_DESC_REQ);
    s.from(FAKE, 0, 0x8004, 0x0000, &simple_descriptor(desc[0][0], FAKE, 7, &[ON_OFF], &[]));
    s.run(2 * SHORT_MS);
    let ieee = s.asked(since, FAKE, IEEE_ADDR_REQ);
    assert_eq!(ieee.len(), 1);
    s.from(FAKE, 0, 0x8001, 0x0000, &[ieee[0][0], 0x81]);
    s.from(FAKE, 0, 0x8004, 0x0000, &simple_descriptor(ieee[0][0], FAKE, 7, &[ON_OFF], &[]));
    s.run(2 * SHORT_MS);
    assert!(s.stack.app().bound.is_empty() && s.asked(since, 0x0000, SIMPLE_DESC_REQ).is_empty(), "DEVICE_NOT_FOUND carries no address and a Simple_Desc_rsp is no answer to IEEE_addr_req: nothing bound, still waiting (R22 2.4.4.2.2)");
    s.run(ZDO_WAIT_MS);
    assert_eq!(s.asked(since, 0x0000, SIMPLE_DESC_REQ).len(), 1, "after {ZDO_WAIT_MS} ms the next respondent (BDB 3.0.1 8.5 step 6)");
    assert!(s.stack.with_app(|_, cx| !cx.has_binding(EP, ON_OFF)));
}
