use crate::sim::*;
#[cfg(feature = "ota-client")]
use std::collections::BTreeSet;
use zigbee::hal::{AppItem, Hal, NvItem};
#[cfg(any(feature = "router", feature = "touchlink-target"))]
use zigbee::mac::{self, Addr};
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, Event, ReportDefault, Stack, State, Status, ZclCommand};
#[cfg(any(feature = "router", feature = "touchlink-target"))]
use zigbee::util::Buf;
use zigbee::util::{Long, Reader};

const EP: u8 = 5;
const CLUSTER: u16 = 0xFC01;
const OTHER_CLUSTER: u16 = 0x0006;
const SETPOINT: u16 = 0x0010;
const T_U16: u8 = 0x21;
const CODE: u16 = 0x1234;
pub(crate) const EXT: u64 = 0xA4C1_3800_0000_0055;
#[cfg(feature = "router")]
const TABLES_APPLICATION_BYTES: usize = 1 + 8 * 2 + 8 * 12 + 3 * 6;

const DIAGNOSTICS: u16 = 0x0B05;
const RESETS: u16 = 0x0000;
const WITH_DIAGNOSTICS: [Endpoint; 1] = [Endpoint { in_clusters: &[CLUSTER, DIAGNOSTICS], ..ENDPOINTS[0] }];

const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: 0x0104, device_id: 0x0302, device_version: 2, in_clusters: &[CLUSTER], out_clusters: &[OTHER_CLUSTER] }];

const NONE: [[u8; 0]; 0] = [];

const SET: u8 = 0x00;
const SET_LATER: u8 = 0x01;
const ANSWER: u8 = 0x02;

fn setpoint(ep: u8, cluster: u16, each: &mut dyn FnMut(u16, AttrInfo)) {
    if (ep, cluster) == (EP, CLUSTER) {
        each(SETPOINT, AttrInfo { ty: T_U16, writable: true, reportable: true });
    }
}

fn command<H: Hal>(value: &mut u16, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, rsp: &mut Long) -> Option<Status> {
    let mut r = Reader::new(c.payload);
    match c.id {
        SET => *value = r.u16()?,
        SET_LATER => {
            *value = r.u16()?;
            cx.hold_reply();
        }
        ANSWER => {
            rsp.bytes(&[0x19, c.seq, ANSWER, c.src_ep]);
            rsp.u16(c.src);
        }
        _ => return Some(Status::UNSUP_COMMAND),
    }
    Some(Status::SUCCESS)
}

struct Minimal {
    value: u16,
}

impl Application for Minimal {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, _mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        setpoint(ep, cluster, each);
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, out: &mut Long) {
        out.u16(self.value);
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, value: &[u8]) {
        self.value = u16::from_le_bytes([value[0], value[1]]);
    }

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, rsp: &mut Long) -> Option<Status> {
        command(&mut self.value, cx, c, rsp)
    }
}

#[derive(Default)]
struct Recorder {
    value: u16,
    read: Vec<Attr>,
    written: Vec<(Attr, Vec<u8>)>,
    commands: Vec<(u16, u8, u8, u16, Option<u16>, u8, bool, Vec<u8>)>,
    ticks: Vec<(u32, u32, bool)>,
    restored: Vec<bool>,
    resets: u32,
    identified: Vec<(u8, u16)>,
    busy: bool,
    full: bool,
    bytes: [u8; 3],
    loaded: Vec<[Option<u8>; 3]>,
}

impl Application for Recorder {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        WITH_DIAGNOSTICS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        match (mfr, cluster) {
            (None, DIAGNOSTICS) => each(RESETS, AttrInfo { ty: T_U16, writable: true, reportable: true }),
            (None, _) => setpoint(ep, cluster, each),
            (Some(_), _) => each(0x0001, AttrInfo { ty: 0x20, writable: false, reportable: false }),
        }
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        self.read.push(at);
        match at.mfr {
            None => out.u16(self.value),
            Some(_) => out.u8(7),
        }
    }

    fn check(&self, _at: Attr, value: &[u8]) -> Status {
        match value {
            [0, 0] => Status::INVALID_VALUE,
            _ => Status::SUCCESS,
        }
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, at: Attr, value: &[u8]) {
        self.written.push((at, value.to_vec()));
        self.value = u16::from_le_bytes([value[0], value[1]]);
    }

    fn commands(&self, ep: u8, cluster: u16, generated: bool) -> &[u8] {
        match (ep, cluster, generated) {
            (EP, CLUSTER, false) => &[SET, SET_LATER, ANSWER],
            (EP, CLUSTER, true) => &[ANSWER],
            _ => &[0x77],
        }
    }

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, rsp: &mut Long) -> Option<Status> {
        self.commands.push((c.src, c.src_ep, c.ep, c.cluster, c.mfr, c.seq, c.unicast, c.payload.to_vec()));
        command(&mut self.value, cx, c, rsp)
    }

    fn manufacturer(&self, ep: u8, cluster: u16, code: u16) -> bool {
        (ep, cluster, code) == (EP, CLUSTER, CODE)
    }

    fn tick<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        self.ticks.push((now, cx.now(), cx.joined()));
    }

    fn restore<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, joined: bool) {
        self.restored.push(joined);
    }

    fn factory_reset<H: Hal>(&mut self, _cx: &mut Cx<'_, H>) {
        self.resets += 1;
    }

    fn event<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, event: Event<'_>) {
        if let Event::Identify { ep, seconds } = event {
            self.identified.push((ep, seconds));
        }
    }

    fn settled(&self) -> bool {
        !self.busy
    }

    fn ready(&self) -> bool {
        !self.full
    }

    fn tables_bytes(&self) -> [u8; 3] {
        self.bytes
    }

    fn tables_bytes_loaded(&mut self, bytes: [Option<u8>; 3]) {
        self.loaded.push(bytes);
    }
}

pub(crate) struct Rig<A: Application> {
    pub(crate) net: Net,
    pub(crate) port: usize,
    pub(crate) stack: Stack<SimHal, A>,
    pub(crate) seq: u8,
}

pub(crate) fn hal(net: &Net, port: usize) -> SimHal {
    SimHal { air: net.air.clone(), id: port, bx: Box::new(zigbee::BlackBox::EMPTY) }
}

impl<A: Application> Rig<A> {
    pub(crate) fn new(app: A) -> Self {
        let net = Net::new();
        let port = net.air.borrow_mut().add_port(EXT);
        let stack = Stack::with(hal(&net, port), IDENTITY.node(), |_| app);
        Rig { net, port, stack, seq: 0x80 }
    }

    pub(crate) fn joined(app: A) -> Self {
        let mut rig = Self::new(app);
        for _ in 0..20_000 {
            if rig.stack.state() == State::Up && rig.net.coord.devices.iter().any(|d| d.ext == EXT && d.announced && d.verified) {
                return rig;
            }
            rig.run(1);
        }
        panic!("the application's node did not join");
    }

    pub(crate) fn run(&mut self, ms: u32) {
        for _ in 0..ms {
            self.net.run(1);
            self.stack.step();
        }
    }

    pub(crate) fn restart(&mut self, app: A) {
        self.net.air.borrow_mut().ports[self.port].queue.clear();
        self.stack = Stack::with(hal(&self.net, self.port), IDENTITY.node(), |_| app);
    }

    pub(crate) fn short(&self) -> u16 {
        self.stack.short_address()
    }

    pub(crate) fn send(&mut self, ep: u8, cluster: u16, header: &[u8], cmd: u8, payload: &[u8]) -> u8 {
        self.seq += 1;
        let mut zcl = header.to_vec();
        zcl.extend_from_slice(&[self.seq, cmd]);
        zcl.extend_from_slice(payload);
        let aps = self.net.coord.aps_frame(0x40, ep, cluster, 0x0104, 1, &zcl);
        self.net.coord.nwk_data(self.short(), &aps);
        self.seq
    }

    pub(crate) fn answers(&self, cluster: u16, seq_at: usize, seq: u8) -> Vec<(u8, Vec<u8>)> {
        let rx = &self.net.coord;
        rx.zcl_rx.iter().zip(rx.zcl_rx_ep.iter()).filter(|((src, c, f), _)| *src == self.short() && *c == cluster && f.get(seq_at) == Some(&seq)).map(|((_, _, f), ep)| (*ep, f.clone())).collect()
    }

    pub(crate) fn asked(&mut self, ep: u8, cluster: u16, fc: u8, cmd: u8, payload: &[u8]) -> Vec<(u8, Vec<u8>)> {
        let seq = self.send(ep, cluster, &[fc], cmd, payload);
        self.run(100);
        self.answers(cluster, 1, seq).into_iter().map(|(ep, f)| (ep, [&f[..1], &f[2..]].concat())).collect()
    }

    pub(crate) fn zcl(&mut self, fc: u8, cmd: u8, payload: &[u8]) -> Vec<Vec<u8>> {
        self.asked(EP, CLUSTER, fc, cmd, payload).into_iter().map(|(ep, f)| [&[ep][..], &f].concat()).collect()
    }

    pub(crate) fn zcl_mfr(&mut self, code: u16, fc: u8, cmd: u8, payload: &[u8]) -> Vec<Vec<u8>> {
        let c = code.to_le_bytes();
        let seq = self.send(EP, CLUSTER, &[fc | 0x04, c[0], c[1]], cmd, payload);
        self.run(100);
        self.answers(CLUSTER, 3, seq).into_iter().map(|(_, f)| [&f[..3], &f[4..]].concat()).collect()
    }

    pub(crate) fn zdo(&mut self, cluster: u16, payload: &[u8]) -> Vec<u8> {
        let short = self.short();
        self.net.coord.zdo(short, cluster, payload);
        self.run(100);
        self.net.coord.last_zdo(short, cluster | 0x8000).unwrap()[1..].to_vec()
    }

    pub(crate) fn bind(&mut self, ep: u8) -> u8 {
        self.bind_to(ep, CLUSTER)
    }

    pub(crate) fn bind_to(&mut self, ep: u8, cluster: u16) -> u8 {
        let mut p = EXT.to_le_bytes().to_vec();
        p.push(ep);
        p.extend_from_slice(&cluster.to_le_bytes());
        p.push(3);
        p.extend_from_slice(&COORD_EXT.to_le_bytes());
        p.push(1);
        self.zdo(0x0021, &p)[0]
    }

    #[cfg(feature = "router")]
    pub(crate) fn reports(&self) -> Vec<(u8, Vec<u8>)> {
        self.reports_of(CLUSTER)
    }

    pub(crate) fn reports_of(&self, cluster: u16) -> Vec<(u8, Vec<u8>)> {
        let rx = &self.net.coord;
        rx.zcl_rx.iter().zip(rx.zcl_rx_ep.iter()).filter(|((_, c, f), _)| *c == cluster && f.get(2) == Some(&0x0A)).map(|((_, _, f), ep)| (*ep, f[3..].to_vec())).collect()
    }

    pub(crate) fn tables(&self) -> Vec<u8> {
        self.net.air.borrow().ports[self.port].nv[&(NvItem::Tables as u8)].clone()
    }

    #[cfg(any(feature = "router", feature = "touchlink-target"))]
    pub(crate) fn interpan(&mut self, to: Option<u64>, cmd: u8, payload: &[u8]) {
        let from = 0x00AA_BBCC_DDEE_FF01;
        let ports = self.net.air.borrow().ports.len();
        let port = (0..ports).find(|p| self.net.air.borrow().ports[*p].ext == from).unwrap_or_else(|| self.net.air.borrow_mut().add_port(from));
        let mut f = Buf::new();
        mac::Header {
            frame_type: mac::FRAME_DATA,
            security: false,
            pending: false,
            ack_request: to.is_some(),
            seq: cmd,
            dst_pan: 0xFFFF,
            dst: to.map_or(Addr::Short(0xFFFF), Addr::Ext),
            src_pan: 0x1234,
            src: Addr::Ext(from),
        }
        .write(&mut f);
        f.u16(0x000B);
        f.u8(if to.is_some() { 0x03 } else { 0x0B });
        f.u16(0x1000);
        f.u16(0xC05E);
        f.bytes(&[0x11, cmd, cmd, 0x78, 0x56, 0x34, 0x12]);
        f.bytes(payload);
        self.net.air.borrow_mut().transmit(port, f.as_slice());
        self.run(20);
    }

    #[cfg(feature = "router")]
    pub(crate) fn touchlink_identify(&mut self, seconds: u16) {
        self.interpan(None, 0x00, &[0x05, 0x12]);
        self.interpan(Some(EXT), 0x06, &seconds.to_le_bytes());
    }
}

#[test]
fn one_attribute_on_endpoint_5_is_read_written_and_discovered_by_the_global_commands() {
    let mut rig = Rig::joined(Minimal { value: 0x1234 });
    assert_eq!(rig.zcl(0x00, 0x00, &[0x10, 0x00, 0x11, 0x00]), [[EP, 0x18, 0x01, 0x10, 0x00, 0x00, T_U16, 0x34, 0x12, 0x11, 0x00, 0x86]], "Read Attributes");
    assert_eq!(rig.zcl(0x00, 0x02, &[0x10, 0x00, T_U16, 0x78, 0x56]), [[EP, 0x18, 0x04, 0x00]], "Write Attributes");
    assert_eq!(rig.stack.app().value, 0x5678);
    assert_eq!(rig.zcl(0x00, 0x02, &[0x10, 0x00, 0x20, 0x01]), [[EP, 0x18, 0x04, 0x8D, 0x10, 0x00]], "of another type");
    assert_eq!(rig.zcl(0x00, 0x02, &[0x11, 0x00, T_U16, 0x01, 0x00]), [[EP, 0x18, 0x04, 0x86, 0x11, 0x00]], "of an attribute it does not have");
    assert_eq!(rig.stack.app().value, 0x5678);
    assert_eq!(rig.zcl(0x00, 0x03, &[0x10, 0x00, T_U16, 0x01, 0x00, 0x11, 0x00, T_U16, 0x02, 0x00]), [[EP, 0x18, 0x04, 0x86, 0x11, 0x00]], "Write Attributes Undivided");
    assert_eq!(rig.stack.app().value, 0x5678, "writes none when one fails");
    assert_eq!(rig.zcl(0x00, 0x03, &[0x10, 0x00, T_U16, 0x01, 0x00]), [[EP, 0x18, 0x04, 0x00]]);
    assert_eq!(rig.stack.app().value, 0x0001);
    assert_eq!(rig.zcl(0x00, 0x05, &[0x10, 0x00, T_U16, 0x02, 0x00]), NONE, "Write Attributes No Response");
    assert_eq!(rig.stack.app().value, 0x0002);
    assert_eq!(rig.zcl(0x00, 0x0C, &[0x00, 0x00, 0x08]), [[EP, 0x18, 0x0D, 0x01, 0x10, 0x00, T_U16]], "Discover Attributes");
    assert_eq!(rig.zcl(0x00, 0x0C, &[0x11, 0x00, 0x08]), [[EP, 0x18, 0x0D, 0x01]], "from the attribute after it");
    assert_eq!(rig.zcl(0x00, 0x0C, &[0x00, 0x00, 0x00]), [[EP, 0x18, 0x0D, 0x00]], "with room for none");
    assert_eq!(rig.zcl(0x00, 0x15, &[0x00, 0x00, 0x08]), [[EP, 0x18, 0x16, 0x01, 0x10, 0x00, T_U16, 0x07]], "Discover Attributes Extended");
    assert_eq!(rig.zcl(0x00, 0x11, &[0x00, 0x08]), [[EP, 0x18, 0x12, 0x01]], "Discover Commands Received");
    assert_eq!(rig.zcl(0x00, 0x13, &[0x00, 0x08]), [[EP, 0x18, 0x14, 0x01]], "Discover Commands Generated");
}

#[cfg(feature = "router")]
#[test]
fn an_application_built_in_place_comes_back_up_on_its_network_and_a_stack_in_the_slot_is_kept() {
    let mut rig = Rig::joined(Minimal { value: 9 });
    let short = rig.short();
    rig.net.air.borrow_mut().ports[rig.port].queue.clear();
    let mut slot = None;
    let made = Stack::with_in(&mut slot, hal(&rig.net, rig.port), IDENTITY.node(), |_| Minimal { value: 3 });
    assert_eq!((made.state(), made.short_address(), made.app().value), (State::Up, short, 3));
    let again = Stack::with_in(&mut slot, hal(&rig.net, rig.port), IDENTITY.node(), |_| Minimal { value: 4 });
    assert_eq!((again.state(), again.app().value), (State::Up, 3), "the stack already in the slot, read again");
    rig.stack = slot.take().unwrap();
    rig.run(1_000);
    assert_eq!(rig.zcl(0x00, 0x00, &[0x10, 0x00]), [[EP, 0x18, 0x01, 0x10, 0x00, 0x00, T_U16, 3, 0]]);
}

#[test]
fn a_command_the_application_does_not_know_gets_the_default_response_of_the_core() {
    let mut rig = Rig::joined(Minimal { value: 1 });
    assert_eq!(rig.zcl(0x01, 0x7F, &[]), [[EP, 0x18, 0x0B, 0x7F, 0x81]], "an unknown command of the cluster");
    assert_eq!(rig.zcl(0x11, 0x7F, &[]), [[EP, 0x18, 0x0B, 0x7F, 0x81]], "also when no default response is asked for");
    assert_eq!(rig.zcl(0x00, 0x7F, &[]), [[EP, 0x18, 0x0B, 0x7F, 0x81]], "an unknown global command");
    assert_eq!(rig.zcl(0x01, SET, &[0x22]), [[EP, 0x18, 0x0B, SET, 0x80]], "a command cut short");
    assert_eq!(rig.stack.app().value, 1);
    assert_eq!(rig.zcl(0x01, SET, &[0x22, 0x11]), [[EP, 0x18, 0x0B, SET, 0x00]], "a command it takes");
    assert_eq!(rig.stack.app().value, 0x1122);
    assert_eq!(rig.zcl(0x11, SET, &[0x44, 0x33]), NONE, "without a default response when none is asked for");
    assert_eq!(rig.stack.app().value, 0x3344);
    let coordinator = [0x00, 0x00];
    assert_eq!(rig.zcl(0x01, ANSWER, &[]), [[EP, 0x19, ANSWER, 1, coordinator[0], coordinator[1]]], "a response of its own instead of the default one");
    assert_eq!(rig.zcl_mfr(CODE, 0x01, SET, &[0x55, 0x55]), [[0x1C, 0x34, 0x12, 0x0B, SET, 0x81]], "a manufacturer code it did not claim");
    assert_eq!(rig.zcl_mfr(CODE, 0x00, 0x00, &[0x10, 0x00]), [[0x1C, 0x34, 0x12, 0x0B, 0x00, 0x81]]);
    assert_eq!(rig.stack.app().value, 0x3344);
    assert_eq!(rig.asked(EP, OTHER_CLUSTER, 0x00, 0x00, &[0x10, 0x00]), [(EP, vec![0x18, 0x0B, 0x00, 0xC3])], "a cluster the endpoint does not have");
    assert!(rig.asked(1, CLUSTER, 0x00, 0x00, &[0x10, 0x00]).is_empty(), "an endpoint the application does not have");
    assert!(rig.asked(2, 0x000C, 0x00, 0x00, &[0x55, 0x00]).is_empty(), "nor the endpoints of the bulb");
    assert_eq!(rig.asked(0xFF, CLUSTER, 0x00, 0x00, &[0x10, 0x00]), [(EP, vec![0x18, 0x01, 0x10, 0x00, 0x00, T_U16, 0x44, 0x33])], "every endpoint with the cluster");
}

#[test]
fn zdo_describes_the_endpoints_of_the_application() {
    let mut rig = Rig::joined(Minimal { value: 0 });
    let me = rig.short().to_le_bytes();
    let active = match cfg!(feature = "green-power-proxy") {
        true => vec![0x00, me[0], me[1], 2, EP, 242],
        false => vec![0x00, me[0], me[1], 1, EP],
    };
    assert_eq!(rig.zdo(0x0005, &me), active, "Active_EP_rsp: the endpoint and Green Power's with the feature");
    let mut simple = me.to_vec();
    simple.push(EP);
    assert_eq!(rig.zdo(0x0004, &simple), [0x00, me[0], me[1], 12, EP, 0x04, 0x01, 0x02, 0x03, 2, 1, 0x01, 0xFC, 1, 0x06, 0x00], "Simple_Desc_rsp");
    simple[2] = 1;
    assert_eq!(rig.zdo(0x0004, &simple), [0x83, me[0], me[1], 0], "the endpoint of the light is not active");
    let matching = |profile: u16, cluster: u16| [&me[..], &profile.to_le_bytes(), &[1], &cluster.to_le_bytes(), &[0]].concat();
    assert_eq!(rig.zdo(0x0006, &matching(0x0104, CLUSTER)), [0x00, me[0], me[1], 1, EP], "Match_Desc_rsp");
    assert_eq!(rig.zdo(0x0006, &matching(0xFFFF, CLUSTER)), [0x00, me[0], me[1], 1, EP]);
    assert_eq!(rig.zdo(0x0006, &matching(0x0109, CLUSTER)), [0x00, me[0], me[1], 0], "under another profile");
    assert_eq!(rig.zdo(0x0006, &matching(0x0104, OTHER_CLUSTER)), [0x00, me[0], me[1], 0], "an output cluster is not matched as an input");
    let third = [&me[..], &[0x04, 0x01, 3, 0x01, 0x00, 0x02, 0x00], &CLUSTER.to_le_bytes(), &[0]].concat();
    assert_eq!(rig.zdo(0x0006, &third), [0x00, me[0], me[1], 1, EP], "the last of three clusters asked for");
    assert_eq!(rig.bind(1), 0x82, "a binding from an endpoint it does not have");
    assert_eq!(rig.bind(EP), 0x00);
}

#[cfg(feature = "router")]
#[test]
fn an_attribute_the_application_calls_reportable_is_reported_from_its_value() {
    let mut rig = Rig::joined(Minimal { value: 5 });
    assert_eq!(rig.bind(EP), 0x00);
    assert_eq!(rig.zcl(0x00, 0x06, &[0x00, 0x10, 0x00, T_U16, 1, 0, 0x10, 0x0E, 2, 0]), [[EP, 0x18, 0x07, 0x00]], "Configure Reporting");
    assert_eq!(rig.zcl(0x00, 0x08, &[0x00, 0x10, 0x00]), [[EP, 0x18, 0x09, 0x00, 0x00, 0x10, 0x00, T_U16, 1, 0, 0x10, 0x0E, 2, 0]], "Read Reporting Configuration");
    assert_eq!(rig.zcl(0x00, 0x06, &[0x00, 0x11, 0x00, T_U16, 1, 0, 0x10, 0x0E, 2, 0]), [[EP, 0x18, 0x07, 0x86, 0x00, 0x11, 0x00]]);
    rig.run(3_000);
    assert!(rig.reports().is_empty(), "nothing changed");
    assert_eq!(rig.zcl(0x11, SET, &[6, 0]), NONE);
    rig.run(3_000);
    assert!(rig.reports().is_empty(), "by less than the reportable change");
    assert_eq!(rig.zcl(0x11, SET, &[7, 0]), NONE);
    rig.run(3_000);
    assert_eq!(rig.reports(), [(EP, vec![0x10, 0x00, T_U16, 7, 0])]);
    rig.restart(Minimal { value: 7 });
    let config = [[EP, 0x18, 0x09, 0x00, 0x00, 0x10, 0x00, T_U16, 1, 0, 0x10, 0x0E, 2, 0]];
    assert_eq!(rig.zcl(0x00, 0x08, &[0x00, 0x10, 0x00]), config, "kept across a restart");
}

#[test]
fn a_default_response_the_application_holds_goes_out_when_it_has_settled() {
    let mut rig = Rig::joined(Recorder::default());
    let answers = |rig: &mut Rig<Recorder>, seq: u8| {
        rig.net.run(1);
        rig.answers(CLUSTER, 1, seq).len()
    };
    let seq = rig.send(EP, CLUSTER, &[0x01], SET, &[1, 0]);
    rig.stack.step();
    assert_eq!(answers(&mut rig, seq), 1, "not held: sent in the step that took the command");
    let seq = rig.send(EP, CLUSTER, &[0x01], SET_LATER, &[2, 0]);
    rig.stack.step();
    assert_eq!(answers(&mut rig, seq), 0, "held");
    rig.stack.step();
    assert_eq!(answers(&mut rig, seq), 1, "an application that is settled gets it sent in the next step");
    assert_eq!(rig.answers(CLUSTER, 1, seq), [(EP, vec![0x18, seq, 0x0B, SET_LATER, 0x00])]);
    rig.stack.app_mut().busy = true;
    let seq = rig.send(EP, CLUSTER, &[0x01], SET_LATER, &[3, 0]);
    rig.run(500);
    assert_eq!((rig.stack.app().value, answers(&mut rig, seq)), (3, 0), "one that is not keeps it waiting");
    rig.stack.app_mut().busy = false;
    rig.stack.step();
    assert_eq!(answers(&mut rig, seq), 1);
}

#[test]
fn an_application_that_is_not_ready_is_given_no_frame() {
    let mut rig = Rig::joined(Recorder::default());
    rig.stack.app_mut().full = true;
    let seq = rig.send(EP, CLUSTER, &[0x11], SET, &[9, 0]);
    rig.stack.step();
    assert_eq!((rig.stack.app().value, rig.stack.app().commands.len()), (0, 0));
    rig.stack.app_mut().full = false;
    rig.stack.step();
    assert_eq!(rig.stack.app().value, 9);
    assert_eq!(rig.stack.app().commands, [(0x0000, 1, EP, CLUSTER, None, seq, true, vec![9, 0])]);
}

#[test]
fn the_application_is_asked_about_its_manufacturer_codes_its_commands_and_its_values() {
    let mut rig = Rig::joined(Recorder { value: 0x0101, ..Recorder::default() });
    assert_eq!(rig.zcl_mfr(CODE, 0x00, 0x00, &[0x01, 0x00]), [[0x1C, 0x34, 0x12, 0x01, 0x01, 0x00, 0x00, 0x20, 7]], "a code it claims: its attributes under that code");
    assert_eq!(rig.stack.app().read, [Attr { ep: EP, cluster: CLUSTER, id: 0x0001, mfr: Some(CODE) }]);
    assert_eq!(rig.zcl_mfr(CODE + 1, 0x00, 0x00, &[0x01, 0x00]), [[0x1C, 0x35, 0x12, 0x0B, 0x00, 0x81]], "another code");
    assert_eq!(rig.zcl_mfr(CODE, 0x01, SET, &[0x02, 0x02]), [[0x1C, 0x34, 0x12, 0x0B, SET, 0x00]]);
    assert_eq!(rig.stack.app().commands.last().unwrap().4, Some(CODE));
    assert_eq!(rig.zcl(0x00, 0x11, &[0x00, 0x08]), [[EP, 0x18, 0x12, 0x01, SET, SET_LATER, ANSWER]], "Discover Commands Received");
    assert_eq!(rig.zcl(0x00, 0x11, &[0x01, 0x01]), [[EP, 0x18, 0x12, 0x00, SET_LATER]], "from the second, with room for one");
    assert_eq!(rig.zcl(0x00, 0x13, &[0x00, 0x08]), [[EP, 0x18, 0x14, 0x01, ANSWER]], "Discover Commands Generated");
    assert_eq!(rig.zcl_mfr(CODE, 0x00, 0x11, &[0x00, 0x08]), [[0x1C, 0x34, 0x12, 0x12, 0x01]], "none under a manufacturer code");
    assert_eq!(rig.zcl(0x00, 0x02, &[0x10, 0x00, T_U16, 0x00, 0x00]), [[EP, 0x18, 0x04, 0x87, 0x10, 0x00]], "a value it refuses");
    assert!(rig.stack.app().written.is_empty());
    assert_eq!(rig.zcl(0x00, 0x02, &[0x10, 0x00, T_U16, 0x03, 0x00]), [[EP, 0x18, 0x04, 0x00]]);
    assert_eq!(rig.stack.app().written, [(Attr { ep: EP, cluster: CLUSTER, id: SETPOINT, mfr: None }, vec![3, 0])]);
}

#[cfg(feature = "diagnostics")]
#[test]
fn a_cluster_of_the_core_on_the_applications_endpoint_is_served_by_the_core_alone() {
    let mut rig = Rig::joined(Recorder::default());
    let me = rig.short().to_le_bytes();
    assert_eq!(rig.zdo(0x0004, &[me[0], me[1], EP])[4..], [EP, 0x04, 0x01, 0x02, 0x03, 2, 2, 0x01, 0xFC, 0x05, 0x0B, 1, 0x06, 0x00], "the application lists Diagnostics");
    assert_eq!(rig.asked(EP, DIAGNOSTICS, 0x00, 0x00, &[0x00, 0x00, 0xFD, 0xFF]), [(EP, vec![0x18, 0x01, 0x00, 0x00, 0x00, T_U16, 1, 0, 0xFD, 0xFF, 0x00, T_U16, 3, 0])], "resets and the revision");
    assert_eq!(rig.asked(EP, DIAGNOSTICS, 0x00, 0x02, &[0x00, 0x00, T_U16, 9, 0]), [(EP, vec![0x18, 0x04, 0x88, 0x00, 0x00])], "read only, whatever the application says");
    assert_eq!(rig.asked(EP, DIAGNOSTICS, 0x00, 0x06, &[0x00, 0x00, 0x00, T_U16, 1, 0, 9, 0, 1, 0]), [(EP, vec![0x18, 0x07, 0x00])], "reportable on the endpoint that lists it");
    assert_eq!(rig.asked(EP, DIAGNOSTICS, 0x00, 0x0C, &[0x00, 0x00, 0x02]), [(EP, vec![0x18, 0x0D, 0x00, 0x00, 0x00, T_U16, 0x01, 0x00, T_U16])], "its own attributes");
    assert_eq!(rig.asked(EP, DIAGNOSTICS, 0x00, 0x11, &[0x00, 0x08]), [(EP, vec![0x18, 0x12, 0x01])], "no commands but under the manufacturer code of the node");
    assert_eq!(rig.asked(EP, DIAGNOSTICS, 0x01, SET, &[1, 0]), [(EP, vec![0x18, 0x0B, SET, 0x81])]);
    let seq = rig.send(EP, DIAGNOSTICS, &[0x05, 0x41, 0x11], 0x00, &[]);
    rig.run(100);
    assert_eq!(rig.answers(DIAGNOSTICS, 3, seq), [(EP, vec![0x1C, 0x41, 0x11, seq, 0x0B, 0x00, 0x00])], "its command under the node's manufacturer code");
    let app = rig.stack.app();
    assert!(app.read.is_empty() && app.written.is_empty() && app.commands.is_empty() && app.value == 0, "the application was not asked");
}

#[cfg(feature = "router")]
#[test]
fn the_application_is_told_of_ticks_a_restart_a_touchlink_identify_and_a_leave() {
    let mut rig = Rig::new(Recorder { bytes: [0xA1, 0xB2, 0xC3], ..Recorder::default() });
    assert_eq!(rig.stack.app().restored, [false], "started without a network");
    rig.run(1);
    let now = rig.net.now();
    assert_eq!(rig.stack.app().ticks, [(now, now, false)], "one tick a step, also off the network");
    while !(rig.stack.state() == State::Up && rig.net.coord.devices.iter().any(|d| d.ext == EXT && d.verified)) {
        rig.run(1);
    }
    let ticks = rig.stack.app().ticks.len();
    rig.run(10);
    let now = rig.net.now();
    assert_eq!(rig.stack.app().ticks[ticks..].len(), 10);
    assert_eq!(rig.stack.app().ticks.last(), Some(&(now, now, true)), "and one a step on it");
    assert_eq!(rig.bind(EP), 0x00);
    rig.run(10);
    assert_eq!(rig.tables()[TABLES_APPLICATION_BYTES..][..3], [0xA1, 0xB2, 0xC3], "its three bytes in the record of the tables");
    rig.restart(Recorder::default());
    assert_eq!((rig.stack.state(), &rig.stack.app().restored[..]), (State::Up, &[true][..]), "restarted on its network");
    assert_eq!(rig.stack.app().loaded, [[Some(0xA1), Some(0xB2), Some(0xC3)]]);
    let short = TABLES_APPLICATION_BYTES + 1;
    rig.net.air.borrow_mut().ports[rig.port].nv.get_mut(&(NvItem::Tables as u8)).unwrap().truncate(short);
    rig.restart(Recorder::default());
    assert_eq!(rig.stack.app().loaded, [[Some(0xA1), None, None]], "a record of an older firmware has fewer");
    rig.touchlink_identify(4);
    assert_eq!(rig.stack.app().identified, if cfg!(feature = "touchlink-target") { &[(EP, 4)][..] } else { &[] }, "the Identify Request of touchlink, with its feature, told on the first endpoint");
    assert_eq!(rig.stack.app().resets, 0);
    rig.stack.leave();
    rig.run(100);
    assert_eq!((rig.stack.state() == State::Up, rig.stack.app().resets), (false, 1));
}

#[cfg(feature = "router")]
#[test]
fn an_application_without_the_optional_hooks_restarts_identifies_and_leaves_all_the_same() {
    let mut rig = Rig::joined(Minimal { value: 3 });
    assert_eq!(rig.bind(EP), 0x00);
    rig.run(10);
    assert_eq!(rig.tables()[TABLES_APPLICATION_BYTES..][..3], [0, 0, 0], "three zero bytes where an application keeps its own");
    rig.restart(Minimal { value: 4 });
    assert_eq!(rig.stack.state(), State::Up);
    assert_eq!(rig.zcl(0x00, 0x00, &[0x10, 0x00]), [[EP, 0x18, 0x01, 0x10, 0x00, 0x00, T_U16, 4, 0]]);
    assert_eq!(rig.zcl(0x00, 0x08, &[0x00, 0x10, 0x00]), [[EP, 0x18, 0x09, 0x00, 0x00, 0x10, 0x00, T_U16, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0]], "reportable, not configured");
    rig.touchlink_identify(4);
    assert_eq!(rig.zcl(0x01, SET_LATER, &[6, 0]), [[EP, 0x18, 0x0B, SET_LATER, 0x00]], "a default response it held is sent once the step is over");
    assert_eq!(rig.zcl(0x01, SET, &[5, 0]), [[EP, 0x18, 0x0B, SET, 0x00]]);
    rig.stack.leave();
    rig.run(100);
    assert_ne!(rig.stack.state(), State::Up);
    assert_eq!(rig.stack.app().value, 5);
}

#[cfg(feature = "router")]
#[derive(Default)]
struct Keeper {
    loaded: Vec<Option<Vec<u8>>>,
}

#[cfg(feature = "router")]
const KEPT: [AppItem; 2] = [AppItem::new(5), AppItem::new(0xC8)];

#[cfg(feature = "router")]
impl Application for Keeper {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, _mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        setpoint(ep, cluster, each);
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, out: &mut Long) {
        out.u16(0);
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        None
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, _joined: bool) {
        for item in KEPT {
            let mut buf = [0u8; 160];
            self.loaded.push(cx.nv_load(item, &mut buf).map(|n| buf[..n].to_vec()));
            cx.nv_store(item, &[0xAB, item.get()]);
        }
    }
}

#[cfg(feature = "router")]
#[test]
fn the_application_keeps_records_of_its_own_under_the_numbers_it_chose() {
    let mut rig = Rig::joined(Keeper::default());
    assert_eq!(rig.stack.app().loaded, [None, None]);
    let nv = |rig: &Rig<Keeper>, id: u8| rig.net.air.borrow().ports[rig.port].nv.get(&id).cloned();
    assert_eq!((nv(&rig, 5), nv(&rig, 0xC8)), (Some(vec![0xAB, 5]), Some(vec![0xAB, 0xC8])), "stored under the number the application chose");
    let writes = rig.net.air.borrow().ports[rig.port].nv_writes;
    rig.restart(Keeper::default());
    assert_eq!(rig.stack.app().loaded, [Some(vec![0xAB, 5]), Some(vec![0xAB, 0xC8])], "and found after a restart");
    assert_eq!(rig.stack.state(), State::Up, "next to the network of the core");
    assert_eq!(rig.net.air.borrow().ports[rig.port].nv_writes - writes, 3, "the frame counters and two records of the application");
}

#[test]
#[should_panic(expected = "not a record of the application")]
fn a_number_of_the_core_is_not_a_record_of_the_application() {
    let _ = AppItem::new(NvItem::Network as u8);
}

struct OnOff {
    on: bool,
    tells: bool,
    reads: u32,
}

impl Application for OnOff {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        (index == 0).then_some(Endpoint { id: 1, in_clusters: &[OTHER_CLUSTER], out_clusters: &[], ..ENDPOINTS[0] })
    }

    fn attributes(&self, ep: u8, cluster: u16, _mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if (ep, cluster) == (1, OTHER_CLUSTER) {
            each(0x0000, AttrInfo { ty: 0x10, writable: false, reportable: true });
        }
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, out: &mut Long) {
        self.reads += 1;
        out.u8(self.on as u8);
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        None
    }

    fn announces(&self, at: Attr) -> bool {
        self.tells && (at.ep, at.cluster, at.id) == (1, OTHER_CLUSTER, 0x0000)
    }

    fn default_reports(&self) -> &'static [ReportDefault] {
        &ON_OFF_REPORT
    }
}

static ON_OFF_REPORT: [ReportDefault; 1] = [ReportDefault::new(Attr { ep: 1, cluster: OTHER_CLUSTER, id: 0x0000, mfr: None }, 0, 3600, 0)];

fn polls_asked_for<A: Application>(rig: &mut Rig<A>, ms: u32) -> u32 {
    (0..ms)
        .filter(|_| {
            rig.net.run(1);
            let now = rig.net.now();
            let asked = rig.stack.wants_poll() || rig.stack.next_deadline(now) == Some(now);
            rig.stack.step();
            asked
        })
        .count() as u32
}

#[test]
fn an_application_without_deadlines_of_its_own_is_polled_only_for_those_of_the_core() {
    let mut rig = Rig::joined(Minimal { value: 1 });
    rig.run(2_000);
    let asked = polls_asked_for(&mut rig, 3_000);
    assert!((DIAGNOSTICS_LISTED as u32..30).contains(&asked), "{asked} polls in three seconds");
    let mut state = String::new();
    rig.stack.dump_state(&mut state).unwrap();
    assert!(state.lines().any(|l| l.starts_with("report_at ")));
    assert!(!state.lines().any(|l| l.starts_with("scenes ")), "the application adds nothing to the state printed");
}

#[test]
fn a_reported_value_the_application_does_not_announce_is_looked_at_once_a_second() {
    let reads = |tells: bool| {
        let mut rig = Rig::joined(OnOff { on: true, tells, reads: 0 });
        assert_eq!(rig.bind_to(1, OTHER_CLUSTER), 0x00);
        rig.run(2_000);
        let (before, asked) = (rig.stack.app().reads, polls_asked_for(&mut rig, 3_000));
        assert!(asked < 30, "{asked} polls in three seconds");
        rig.stack.app().reads - before
    };
    assert_eq!(reads(true), 0, "announced and unchanged, it is not read");
    assert_eq!(reads(false), 3, "otherwise read once a second");
}

struct Switch {
    on: bool,
    reportable: bool,
}

impl Application for Switch {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        (index == 0).then_some(Endpoint { id: 1, in_clusters: &[OTHER_CLUSTER], out_clusters: &[], ..ENDPOINTS[0] })
    }

    fn attributes(&self, ep: u8, cluster: u16, _mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if (ep, cluster) == (1, OTHER_CLUSTER) {
            each(0x0000, AttrInfo { ty: 0x10, writable: false, reportable: self.reportable });
        }
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, out: &mut Long) {
        out.u8(self.on as u8);
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        None
    }
}

#[test]
fn on_off_on_endpoint_1_is_reported_only_when_the_application_says_so() {
    let mut rig = Rig::joined(Switch { on: false, reportable: false });
    assert_eq!(rig.bind_to(1, OTHER_CLUSTER), 0x00);
    rig.stack.app_mut().on = true;
    rig.run(3_000);
    assert!(rig.reports_of(OTHER_CLUSTER).is_empty(), "no report out of the box without a default report");
    let unreportable = vec![(1, vec![0x18, 0x07, 0x8C, 0x00, 0x00, 0x00])];
    assert_eq!(rig.asked(1, OTHER_CLUSTER, 0x00, 0x06, &[0x00, 0x00, 0x00, 0x10, 0, 0, 60, 0]), unreportable, "Configure Reporting");
    assert_eq!(rig.asked(1, OTHER_CLUSTER, 0x00, 0x08, &[0x00, 0x00, 0x00]), [(1, vec![0x18, 0x09, 0x8C, 0x00, 0x00, 0x00])], "Read Reporting Configuration");
    let mut rig = Rig::joined(Switch { on: false, reportable: true });
    assert_eq!(rig.bind_to(1, OTHER_CLUSTER), 0x00);
    assert_eq!(rig.asked(1, OTHER_CLUSTER, 0x00, 0x06, &[0x00, 0x00, 0x00, 0x10, 0, 0, 60, 0]), [(1, vec![0x18, 0x07, 0x00])]);
    rig.stack.app_mut().on = true;
    rig.run(3_000);
    assert_eq!(rig.reports_of(OTHER_CLUSTER), [(1, vec![0x00, 0x00, 0x10, 1])], "configured, it is reported like any other");
}

#[cfg(feature = "router")]
struct Defaulted {
    value: u16,
}

#[cfg(feature = "router")]
static SETPOINT_REPORT: [ReportDefault; 1] = [ReportDefault::new(Attr { ep: EP, cluster: CLUSTER, id: SETPOINT, mfr: None }, 1, 3600, 2)];

#[cfg(feature = "router")]
impl Application for Defaulted {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, _mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        setpoint(ep, cluster, each);
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, out: &mut Long) {
        out.u16(self.value);
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, value: &[u8]) {
        self.value = u16::from_le_bytes([value[0], value[1]]);
    }

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, rsp: &mut Long) -> Option<Status> {
        command(&mut self.value, cx, c, rsp)
    }

    fn default_reports(&self) -> &'static [ReportDefault] {
        &SETPOINT_REPORT
    }
}

#[cfg(feature = "router")]
#[test]
fn a_default_report_of_the_application_is_made_from_the_start_on_any_endpoint_and_kept_across_restarts() {
    let mut rig = Rig::joined(Defaulted { value: 10 });
    assert_eq!(rig.bind(EP), 0x00);
    let config = |min: u16, max: u16, change: u16| {
        let (a, b, c) = (min.to_le_bytes(), max.to_le_bytes(), change.to_le_bytes());
        vec![EP, 0x18, 0x09, 0x00, 0x00, 0x10, 0x00, T_U16, a[0], a[1], b[0], b[1], c[0], c[1]]
    };
    assert_eq!(rig.zcl(0x00, 0x08, &[0x00, 0x10, 0x00]), [config(1, 3600, 2)], "in force without Configure Reporting");
    let before = rig.reports().len();
    assert_eq!(rig.zcl(0x11, SET, &[11, 0]), NONE);
    rig.run(3_000);
    assert_eq!(rig.reports().len(), before, "by less than the reportable change");
    assert_eq!(rig.zcl(0x11, SET, &[13, 0]), NONE);
    rig.run(3_000);
    assert_eq!(rig.reports().last(), Some(&(EP, vec![0x10, 0x00, T_U16, 13, 0])));
    assert_eq!(rig.zcl(0x00, 0x06, &[0x00, 0x10, 0x00, T_U16, 5, 0, 60, 0, 1, 0]), [[EP, 0x18, 0x07, 0x00]]);
    assert_eq!(rig.zcl(0x00, 0x08, &[0x00, 0x10, 0x00]), [config(5, 60, 1)]);
    assert_eq!(rig.zcl(0x00, 0x06, &[0x00, 0x10, 0x00, T_U16, 0xFF, 0xFF, 0, 0, 0, 0]), [[EP, 0x18, 0x07, 0x00]]);
    assert_eq!(rig.zcl(0x00, 0x08, &[0x00, 0x10, 0x00]), [config(1, 3600, 2)], "back to the default");
    assert_eq!(rig.zcl(0x00, 0x06, &[0x00, 0x10, 0x00, T_U16, 1, 0, 0xFF, 0xFF, 2, 0]), [[EP, 0x18, 0x07, 0x00]]);
    rig.run(10);
    rig.restart(Defaulted { value: 20 });
    assert_eq!(rig.zcl(0x00, 0x08, &[0x00, 0x10, 0x00]), [config(1, 0xFFFF, 2)], "switched off, and still off after a restart");
    let before = rig.reports().len();
    assert_eq!(rig.zcl(0x11, SET, &[40, 0]), NONE);
    rig.run(3_000);
    assert_eq!(rig.reports().len(), before);
}

const HA: u16 = 0x0104;
const SE: u16 = 0x0109;
const WILDCARD: u16 = 0xFFFF;
const EP_SE: u8 = 6;
const EP_NO_GROUPS: u8 = 7;
const GROUPS: u16 = 0x0004;
const METERING: u16 = 0x0702;
const JOIN_GROUP: u8 = 0x05;
#[cfg(feature = "groups")]
const MARK: u8 = 0x06;
#[cfg(feature = "groups")]
const GROUP: u16 = 0x4321;

const PROFILES: [Endpoint; 3] = [
    Endpoint { id: EP, profile: HA, device_id: 0x0302, device_version: 2, in_clusters: &[CLUSTER, GROUPS], out_clusters: &[OTHER_CLUSTER] },
    Endpoint { id: EP_SE, profile: SE, device_id: 0x0501, device_version: 1, in_clusters: &[CLUSTER, GROUPS, METERING], out_clusters: &[OTHER_CLUSTER, 0x0019] },
    Endpoint { id: EP_NO_GROUPS, profile: HA, device_id: 0x0100, device_version: 0, in_clusters: &[CLUSTER], out_clusters: &[] },
];

#[derive(Default)]
struct Profiles {
    values: [u16; 3],
    heard: Vec<(u8, u8, bool)>,
}

fn slot(ep: u8) -> usize {
    PROFILES.iter().position(|e| e.id == ep).unwrap()
}

impl Application for Profiles {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        PROFILES.get(index).copied()
    }

    fn attributes(&self, _ep: u8, cluster: u16, _mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if cluster == CLUSTER {
            each(SETPOINT, AttrInfo { ty: T_U16, writable: true, reportable: true });
        }
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        out.u16(self.values[slot(at.ep)]);
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, at: Attr, value: &[u8]) {
        self.values[slot(at.ep)] = u16::from_le_bytes([value[0], value[1]]);
    }

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        self.heard.push((c.ep, c.id, c.unicast));
        let mut r = Reader::new(c.payload);
        match c.id {
            JOIN_GROUP => Some(cx.group_add(r.u16()?)),
            SET_LATER => {
                self.values[slot(c.ep)] = r.u16()?;
                cx.hold_reply();
                Some(Status::SUCCESS)
            }
            _ => Some(Status::SUCCESS),
        }
    }
}

impl Rig<Profiles> {
    fn asked_as(&mut self, profile: u16, ep: u8, cluster: u16, fc: u8, cmd: u8, payload: &[u8]) -> Vec<(u8, u16, Vec<u8>)> {
        self.seq += 1;
        let zcl = [&[fc, self.seq, cmd][..], payload].concat();
        let aps = self.net.coord.aps_frame(0x40, ep, cluster, profile, 1, &zcl);
        self.net.coord.nwk_data(self.short(), &aps);
        self.run(100);
        self.answered(cluster, self.seq)
    }

    fn answered(&self, cluster: u16, seq: u8) -> Vec<(u8, u16, Vec<u8>)> {
        let rx = &self.net.coord;
        let frames = rx.zcl_rx.iter().zip(rx.zcl_rx_ep.iter()).zip(rx.zcl_rx_profile.iter());
        let ours = frames.filter(|(((src, c, f), _), _)| *src == self.short() && *c == cluster && f.get(1) == Some(&seq));
        ours.map(|(((_, _, f), ep), profile)| (*ep, *profile, [&f[..1], &f[2..]].concat())).collect()
    }

    #[cfg(feature = "groups")]
    fn to_group(&mut self, profile: u16, cmd: u8) {
        let mut aps = vec![0x0C];
        aps.extend_from_slice(&GROUP.to_le_bytes());
        aps.extend_from_slice(&CLUSTER.to_le_bytes());
        aps.extend_from_slice(&profile.to_le_bytes());
        aps.push(1);
        aps.push(0x31);
        aps.extend_from_slice(&[0x11, 0x77, cmd]);
        self.net.coord.nwk_data(0xFFFD, &aps);
        self.run(100);
    }
}

fn value_of(v: u16) -> Vec<u8> {
    [&[0x18, 0x01, 0x10, 0x00, 0x00, T_U16][..], &v.to_le_bytes()].concat()
}

#[test]
fn a_frame_is_delivered_by_the_profile_of_its_endpoint_and_answered_under_that_profile() {
    let mut rig = Rig::joined(Profiles { values: [0x0105, 0x0106, 0x0107], ..Profiles::default() });
    let read = [0x10, 0x00];
    assert_eq!(rig.asked_as(HA, EP, CLUSTER, 0x00, 0x00, &read), [(EP, HA, value_of(0x0105))]);
    assert_eq!(rig.asked_as(SE, EP_SE, CLUSTER, 0x00, 0x00, &read), [(EP_SE, SE, value_of(0x0106))], "endpoint 6 under its own profile");
    assert!(rig.asked_as(HA, EP_SE, CLUSTER, 0x00, 0x00, &read).is_empty(), "endpoint 6 under the profile of the other endpoints");
    assert!(rig.asked_as(SE, EP, CLUSTER, 0x00, 0x00, &read).is_empty(), "endpoint 5 under the profile of endpoint 6");
    assert_eq!(rig.asked_as(WILDCARD, EP_SE, CLUSTER, 0x00, 0x00, &read), [(EP_SE, SE, value_of(0x0106))], "the wildcard, answered under the endpoint's profile");
    assert_eq!(rig.asked_as(SE, 0xFF, CLUSTER, 0x00, 0x00, &read), [(EP_SE, SE, value_of(0x0106))], "endpoint 0xFF: every endpoint of the profile with the cluster");
    let every = [(EP, HA, value_of(0x0105)), (EP_SE, SE, value_of(0x0106)), (EP_NO_GROUPS, HA, value_of(0x0107))];
    assert_eq!(rig.asked_as(WILDCARD, 0xFF, CLUSTER, 0x00, 0x00, &read), every, "and of any profile under the wildcard");
    assert_eq!(rig.asked_as(SE, 0xFF, METERING, 0x00, 0x00, &read), [(EP_SE, SE, vec![0x18, 0x01, 0x10, 0x00, 0x86])], "a cluster of endpoint 6 alone");
    let unsupported = vec![0x18, 0x0B, 0x00, 0xC3];
    assert_eq!(rig.asked_as(SE, 0xFF, 0x0B04, 0x00, 0x00, &read), [(EP_SE, SE, unsupported.clone())], "a cluster none has: the first endpoint of the profile answers");
    assert_eq!(rig.asked_as(HA, 0xFF, 0x0B04, 0x00, 0x00, &read), [(EP, HA, unsupported)]);
    assert!(rig.asked_as(0x0108, 0xFF, 0x0B04, 0x00, 0x00, &read).is_empty(), "nor any endpoint of a profile the node does not have");
    assert!(rig.asked_as(0x0108, 0xFF, CLUSTER, 0x00, 0x00, &read).is_empty());
}

#[cfg(feature = "groups")]
#[test]
fn a_group_frame_reaches_the_endpoints_with_the_groups_cluster_of_its_profile() {
    let mut rig = Rig::joined(Profiles::default());
    let group = GROUP.to_le_bytes();
    assert_eq!(rig.asked_as(HA, EP, CLUSTER, 0x01, JOIN_GROUP, &group), [(EP, HA, vec![0x18, 0x0B, JOIN_GROUP, 0x00])]);
    rig.stack.app_mut().heard.clear();
    rig.to_group(HA, MARK);
    assert_eq!(rig.stack.app().heard, [(EP, MARK, false)], "not endpoint 6 of another profile nor endpoint 7 without Groups");
    rig.stack.app_mut().heard.clear();
    rig.to_group(WILDCARD, MARK);
    assert_eq!(rig.stack.app().heard, [(EP, MARK, false), (EP_SE, MARK, false)], "under the wildcard both endpoints with Groups");
    rig.stack.app_mut().heard.clear();
    rig.to_group(SE, MARK);
    assert_eq!(rig.stack.app().heard, [(EP_SE, MARK, false)]);
}

#[test]
fn a_held_answer_and_a_report_go_out_under_the_profile_of_their_endpoint() {
    let mut rig = Rig::joined(Profiles::default());
    let seq = rig.seq + 1;
    let zcl = [0x01, seq, SET_LATER, 9, 0];
    rig.seq = seq;
    let aps = rig.net.coord.aps_frame(0x40, EP_SE, CLUSTER, SE, 1, &zcl);
    let short = rig.short();
    rig.net.coord.nwk_data(short, &aps);
    rig.run(100);
    assert_eq!(rig.answered(CLUSTER, seq), [(EP_SE, SE, vec![0x18, 0x0B, SET_LATER, 0x00])], "the Default Response it held");
    assert_eq!(rig.bind(EP_SE), 0x00);
    let configure = [0x00, 0x10, 0x00, T_U16, 1, 0, 0x10, 0x0E, 1, 0];
    assert_eq!(rig.asked_as(SE, EP_SE, CLUSTER, 0x00, 0x06, &configure), [(EP_SE, SE, vec![0x18, 0x07, 0x00])]);
    rig.stack.app_mut().values[1] = 10;
    rig.run(3_000);
    let rx = &rig.net.coord;
    let reports: Vec<(u8, u16)> = rx.zcl_rx.iter().zip(rx.zcl_rx_ep.iter()).zip(rx.zcl_rx_profile.iter()).filter(|(((_, c, f), _), _)| *c == CLUSTER && f.get(2) == Some(&0x0A)).map(|((_, ep), p)| (*ep, *p)).collect();
    assert_eq!(reports, [(EP_SE, SE)]);
}

impl<A: Application> Rig<A> {
    #[cfg(feature = "touchlink-target")]
    pub(crate) fn touchlink_answers(&mut self) -> Vec<(u8, Vec<u8>)> {
        let from = 0x00AA_BBCC_DDEE_FF01;
        let port = (0..self.net.air.borrow().ports.len()).find(|p| self.net.air.borrow().ports[*p].ext == from).unwrap();
        let mut out = vec![];
        while let Some((mpdu, _)) = self.net.air.borrow_mut().ports[port].queue.pop_front() {
            let (h, off) = mac::Header::parse(&mpdu).unwrap();
            let p = &mpdu[off..];
            if h.dst == Addr::Ext(from) && p[0] & 3 == 3 {
                out.push((p[9], p[10..].to_vec()));
            }
        }
        out
    }
}

#[test]
fn touchlink_tells_of_the_first_endpoint_and_the_hook_of_received_frames_hears_that_endpoint() {
    let mut rig = Rig::joined(Profiles::default());
    #[cfg(feature = "touchlink-target")]
    {
        rig.interpan(None, 0x00, &[0x05, 0x12]);
        let scan = rig.touchlink_answers();
        assert_eq!(scan[0].0, 0x01);
        assert_eq!(scan[0].1[27..], [1, 0, EP, 0x04, 0x01, 0x02, 0x03, 2, 0], "one sub-device: endpoint 5, its profile, device and version");
        rig.interpan(Some(EXT), 0x02, &[0]);
        let info = rig.touchlink_answers();
        assert_eq!(info[0].0, 0x03);
        assert_eq!(info[0].1[15..], [EP, 0x04, 0x01, 0x02, 0x03, 2, 0, 0], "Device Information Response");
    }
    rig.net.air.borrow_mut().ports[rig.port].zcl_received.clear();
    rig.asked_as(SE, EP_SE, CLUSTER, 0x00, 0x00, &[0x10, 0x00]);
    rig.asked_as(HA, EP, CLUSTER, 0x00, 0x00, &[0x10, 0x00]);
    let heard: Vec<(u16, u8)> = rig.net.air.borrow().ports[rig.port].zcl_received.iter().map(|r| (r.1, r.2)).collect();
    assert_eq!(heard, [(CLUSTER, 0x00)], "the frame to the first endpoint only");
    let seq = rig.send(EP, DIAGNOSTICS, &[0x05, 0x41, 0x11], 0x00, &[]);
    rig.run(100);
    assert_eq!(rig.answers(DIAGNOSTICS, 3, seq), [(EP, vec![0x1C, 0x41, 0x11, seq, 0x0B, 0x00, 0x81])], "Diagnostics under the node's code on an endpoint that does not list it");
}

#[cfg(feature = "ota-client")]
#[test]
fn the_ota_client_asks_from_the_endpoint_with_the_ota_cluster_under_its_profile_and_without_one_asks_nothing() {
    let mut rig = Rig::joined(Profiles::default());
    rig.run(40_000);
    assert_eq!((rig.net.coord.match_profiles.first(), rig.net.coord.ota_asked_from), (Some(&SE), Some((EP_SE, SE))), "endpoint 6 lists the OTA cluster among its output clusters");
    let mut rig = Rig::joined(Minimal { value: 0 });
    let mut states = BTreeSet::new();
    for _ in 0..40_000 {
        rig.run(1);
        states.insert(format!("{:?}", rig.stack.ota_state()));
    }
    assert_eq!((rig.net.coord.match_requests, rig.net.coord.ota_asked_from), (0, None), "no endpoint lists it");
    assert_eq!(states, BTreeSet::from(["Idle".to_string()]), "the client never starts");
}

fn match_desc(me: [u8; 2], profile: u16, ins: &[u16], outs: &[u16]) -> Vec<u8> {
    let list = |c: &[u16]| [&[c.len() as u8][..], &c.iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>()].concat();
    [&me[..], &profile.to_le_bytes(), &list(ins), &list(outs)].concat()
}

#[test]
fn zdo_describes_endpoints_of_two_profiles_and_matches_their_input_and_output_clusters() {
    let mut rig = Rig::joined(Profiles::default());
    let me = rig.short().to_le_bytes();
    let ok = |eps: &[u8]| [&[0x00, me[0], me[1], eps.len() as u8][..], eps].concat();
    let green_power: &[u8] = if cfg!(feature = "green-power-proxy") { &[242] } else { &[] };
    assert_eq!(rig.zdo(0x0005, &me), ok(&[&[EP, EP_SE, EP_NO_GROUPS][..], green_power].concat()), "Active_EP_rsp: the application's endpoints and Green Power's with the feature");
    let simple = |rig: &mut Rig<Profiles>, ep: u8| rig.zdo(0x0004, &[me[0], me[1], ep])[3..].to_vec();
    assert_eq!(simple(&mut rig, EP_SE), [18, EP_SE, 0x09, 0x01, 0x01, 0x05, 1, 3, 0x01, 0xFC, 0x04, 0x00, 0x02, 0x07, 2, 0x06, 0x00, 0x19, 0x00], "Simple_Desc_rsp of endpoint 6, profile 0x0109");
    assert_eq!(simple(&mut rig, EP_NO_GROUPS), [8 + 2, EP_NO_GROUPS, 0x04, 0x01, 0x00, 0x01, 0, 1, 0x01, 0xFC, 0]);
    match cfg!(feature = "green-power-proxy") {
        true => assert_eq!(simple(&mut rig, 242), [10, 242, 0xE0, 0xA1, 0x61, 0x00, 0, 0, 1, 0x21, 0x00], "Green Power's, from the same description"),
        false => assert_eq!(simple(&mut rig, 242), [0], "no endpoint 242 without the feature"),
    }
    let asked = |rig: &mut Rig<Profiles>, profile: u16, ins: &[u16], outs: &[u16]| rig.zdo(0x0006, &match_desc(me, profile, ins, outs));
    assert_eq!(asked(&mut rig, SE, &[CLUSTER], &[]), ok(&[EP_SE]), "an input cluster under the profile of endpoint 6");
    assert_eq!(asked(&mut rig, HA, &[CLUSTER], &[]), ok(&[EP, EP_NO_GROUPS]));
    assert_eq!(asked(&mut rig, WILDCARD, &[CLUSTER], &[]), ok(&[EP, EP_SE, EP_NO_GROUPS]));
    assert_eq!(asked(&mut rig, WILDCARD, &[METERING], &[]), ok(&[EP_SE]));
    assert_eq!(asked(&mut rig, WILDCARD, &[], &[0x0019]), ok(&[EP_SE]), "an output cluster, matched against the output clusters");
    assert_eq!(asked(&mut rig, HA, &[], &[OTHER_CLUSTER]), ok(&[EP]));
    assert_eq!(asked(&mut rig, WILDCARD, &[METERING], &[OTHER_CLUSTER]), ok(&[EP, EP_SE]), "either list, each endpoint once");
    assert_eq!(asked(&mut rig, WILDCARD, &[OTHER_CLUSTER], &[CLUSTER]), ok(&[]), "neither list against the other");
    assert_eq!(asked(&mut rig, 0xA1E0, &[], &[0x0021]), ok(green_power), "Green Power's output cluster");
    assert_eq!(asked(&mut rig, 0xA1E0, &[0x0021], &[]), ok(&[]));
    assert_eq!(asked(&mut rig, 0x0108, &[CLUSTER], &[0x0019]), ok(&[]), "a profile the node does not have");
    let short = rig.short();
    let answered = |rig: &Rig<Profiles>| rig.net.coord.zdo_rx.iter().filter(|(s, c, _)| *s == short && *c == 0x8006).count();
    let before = answered(&rig);
    let cut = [&match_desc(me, WILDCARD, &[CLUSTER], &[])[..7], &[2, 0x19, 0x00]].concat();
    rig.net.coord.zdo(short, 0x0006, &cut);
    rig.run(100);
    assert_eq!(answered(&rig), before, "an output list cut short is not answered");
    let without = match_desc(me, SE, &[CLUSTER], &[]);
    assert_eq!(rig.zdo(0x0006, &without[..without.len() - 1]), ok(&[EP_SE]), "a request without the count of output clusters is");
}

const OTHER_PAN: u16 = 0x5E55;

#[derive(Default)]
struct Listener {
    taken: Vec<(Vec<u8>, i8)>,
    left: usize,
    drained: Vec<bool>,
    send: Option<Vec<u8>>,
    sent: Vec<zigbee::TxStatus>,
    report: bool,
    node: Vec<(u16, u16, zigbee::stack::OtaState)>,
}

impl Application for Listener {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, _mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        setpoint(ep, cluster, each);
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, out: &mut Long) {
        out.u16(0);
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, _joined: bool) {
        cx.extra_pan(OTHER_PAN);
    }

    fn raw_frame<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, mpdu: &[u8], rssi: i8) -> bool {
        let other = mpdu.get(3..5) == Some(&OTHER_PAN.to_le_bytes()[..]);
        match other {
            true => self.taken.push((mpdu.to_vec(), rssi)),
            false => self.left += 1,
        }
        other
    }

    fn tick<H: Hal>(&mut self, cx: &mut Cx<'_, H>, _now: u32) {
        self.drained.push(cx.rx_drained());
        self.node.push((cx.short(), cx.pan(), cx.ota_state()));
        if let Some(mpdu) = self.send.take() {
            let status = cx.transmit_raw(&mpdu);
            self.sent.push(status);
        }
        if std::mem::take(&mut self.report) {
            let seq = cx.next_zcl_seq();
            let again = cx.next_zcl_seq();
            assert_eq!(again, seq.wrapping_add(1));
            let value = cx.random() as u8;
            cx.aps_data(0x0000, 1, CLUSTER, 0x0104, EP, &[0x18, again, 0x0A, 0x10, 0x00, T_U16, value, 0]);
        }
    }
}

fn other_pan_broadcast(seq: u8) -> Vec<u8> {
    let p = OTHER_PAN.to_le_bytes();
    vec![0x41, 0x88, seq, p[0], p[1], 0xFF, 0xFF, 0x34, 0x12, 0xAA]
}

#[test]
fn an_application_takes_the_frames_of_another_pan_before_the_mac_and_leaves_the_rest_to_the_core() {
    let mut rig = Rig::joined(Listener::default());
    assert_eq!(rig.net.air.borrow().ports[rig.port].probe_pan, OTHER_PAN, "the extra PAN in the receive filter");
    rig.net.air.borrow_mut().rssi_model = Some(Box::new(|_, _, _| Some(-61)));
    let (left, rx) = (rig.stack.app().left, rig.stack.stats.rx);
    let coord = rig.net.coord.id;
    rig.net.air.borrow_mut().transmit(coord, &other_pan_broadcast(7));
    rig.run(10);
    assert_eq!(rig.stack.app().taken, [(other_pan_broadcast(7), -61)], "taken with its RSSI");
    assert_eq!(rig.stack.stats.rx, rx, "and never seen by the core");
    assert_eq!(rig.stack.app().left, left, "nothing else came");
    let seq = rig.send(EP, CLUSTER, &[0x10], 0x00, &[0x10, 0x00]);
    rig.run(100);
    assert!(rig.stack.app().left > left, "a frame of the network is shown to the application");
    assert!(rig.stack.stats.rx > rx, "and left to the core");
    assert!(!rig.answers(CLUSTER, 1, seq).is_empty(), "which answers it");
    let (short, pan) = (rig.short(), rig.stack.pan_id());
    assert_eq!(rig.stack.app().node.last(), Some(&(short, pan, zigbee::stack::OtaState::Idle)));
}

#[test]
fn an_application_sends_a_frame_past_the_core_and_knows_when_the_receive_queue_was_empty() {
    let mut rig = Rig::joined(Listener::default());
    rig.run(10);
    rig.stack.app_mut().drained.clear();
    rig.stack.step();
    assert_eq!(rig.stack.app().drained, [true], "nothing came: the queue was empty");
    for seq in 0..5 {
        rig.net.air.borrow_mut().ports[rig.port].queue.push_back((other_pan_broadcast(seq), 200));
    }
    rig.stack.app_mut().drained.clear();
    rig.stack.step();
    rig.stack.step();
    assert_eq!(rig.stack.app().drained, [false, true], "four frames a step: the fifth is for the next");
    let since = rig.net.air.borrow().log.len();
    rig.stack.app_mut().send = Some(other_pan_broadcast(99));
    rig.stack.step();
    assert_eq!(rig.stack.app().sent, [zigbee::TxStatus::Sent]);
    let sent: Vec<Vec<u8>> = rig.net.air.borrow().log[since..].iter().filter(|e| e.1 == rig.port).map(|e| e.2.clone()).collect();
    assert_eq!(sent, [other_pan_broadcast(99)], "as it is, nothing of the core's around it");
}

#[test]
fn an_application_reports_through_the_core_with_the_core_s_sequence_numbers() {
    let mut rig = Rig::joined(Listener::default());
    let n0 = rig.net.coord.zcl_rx.len();
    rig.stack.with_app(|app, cx| {
        app.report = cx.joined();
    });
    rig.run(100);
    let reports: Vec<Vec<u8>> = rig.net.coord.zcl_rx[n0..].iter().filter(|(s, c, _)| *s == rig.short() && *c == CLUSTER).map(|r| r.2.clone()).collect();
    assert_eq!(reports.len(), 1, "{reports:x?}");
    assert_eq!(reports[0][..6], [0x18, reports[0][1], 0x0A, 0x10, 0x00, T_U16]);
}
