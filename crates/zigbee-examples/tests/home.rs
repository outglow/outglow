use bulb_core::command::StateReport;
use zigbee::hal::{Hal, Wake};
use zigbee::mac::Role;
use zigbee::stack::basic::BasicInfo;
use zigbee::stack::{
    Application, Attr, AttrInfo, Commissioning, CommissioningStatus, Cx, Endpoint, Event, NodeInfo, OtaStage, Peer, PowerDescriptor, ReportDefault, Request, State, Status, ZclCommand,
};
use zigbee::util::Long;
use zigbee_light::{Identity, Light, LightApp};
use zigbee_sim::leap::Polling;
use zigbee_sim::sleeper::{Counts, Sleeper};

use crate::sim::{self, Lamp, COORD_EXT};

pub const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };
pub const SECOND_MS: u32 = 1_000;
pub const MINUTE_MS: u32 = 60 * SECOND_MS;
pub const HOUR_MS: u32 = 60 * MINUTE_MS;
pub const DAY_MS: u32 = 24 * HOUR_MS;

pub fn long<T>(run: impl FnOnce() -> T) -> T {
    zigbee_sim::leap::under(Polling::Jumping, run).0
}

pub type Net = sim::NetOf<Bulb>;
pub type Device<A> = Sleeper<Lamp<Bulb>, A>;

pub const NO_ON_OFF_EP: u8 = 2;

pub struct Bulb(LightApp);

impl sim::SimApp for Bulb {
    fn build(now: u32, identity: &Identity) -> Self {
        Bulb(LightApp::new(now, identity))
    }
}

impl Light for Bulb {
    fn lamp(&self) -> &LightApp {
        &self.0
    }

    fn lamp_mut(&mut self) -> &mut LightApp {
        &mut self.0
    }

    fn shown<H: Hal>(&mut self, cx: &mut Cx<'_, H>, s: &StateReport) {
        self.0.shown(cx, s)
    }
}

impl Application for Bulb {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        match index {
            0 => self.0.endpoint(0),
            1 => self.0.endpoint(0).map(|e| Endpoint { id: NO_ON_OFF_EP, in_clusters: &[], out_clusters: &[], ..e }),
            _ => self.0.endpoint(index - 1),
        }
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        self.0.attributes(ep, cluster, mfr, each)
    }

    fn read<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        self.0.read(cx, at, out)
    }

    fn check(&self, at: Attr, value: &[u8]) -> Status {
        self.0.check(at, value)
    }

    fn write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, value: &[u8]) {
        self.0.write(cx, at, value)
    }

    fn commands(&self, ep: u8, cluster: u16, generated: bool) -> &[u8] {
        self.0.commands(ep, cluster, generated)
    }

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, rsp: &mut Long) -> Option<Status> {
        self.0.command(cx, c, rsp)
    }

    fn manufacturer(&self, ep: u8, cluster: u16, code: u16) -> bool {
        self.0.manufacturer(ep, cluster, code)
    }

    fn tick<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        self.0.tick(cx, now)
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, joined: bool) {
        self.0.restore(cx, joined)
    }

    fn factory_reset<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.0.factory_reset(cx)
    }

    fn settled(&self) -> bool {
        self.0.settled()
    }

    fn ready(&self) -> bool {
        self.0.ready()
    }

    fn tables_bytes(&self) -> [u8; 3] {
        self.0.tables_bytes()
    }

    fn tables_bytes_loaded(&mut self, bytes: [Option<u8>; 3]) {
        self.0.tables_bytes_loaded(bytes)
    }

    fn raw_frame<H: Hal>(&mut self, cx: &mut Cx<'_, H>, mpdu: &[u8], rssi: i8) -> bool {
        self.0.raw_frame(cx, mpdu, rssi)
    }

    fn next_deadline(&self, now: u32, joined: bool) -> Option<u32> {
        self.0.next_deadline(now, joined)
    }

    fn wants_poll(&self, joined: bool) -> bool {
        self.0.wants_poll(joined)
    }

    fn announces(&self, at: Attr) -> bool {
        self.0.announces(at)
    }

    fn spreads_reports(&self) -> bool {
        self.0.spreads_reports()
    }

    fn default_reports(&self) -> &'static [ReportDefault] {
        self.0.default_reports()
    }

    fn commissioning(&self) -> Commissioning {
        self.0.commissioning()
    }

    fn commissioned<H: Hal>(&mut self, cx: &mut Cx<'_, H>, status: CommissioningStatus) {
        self.0.commissioned(cx, status)
    }

    fn event<H: Hal>(&mut self, cx: &mut Cx<'_, H>, event: Event<'_>) {
        self.0.event(cx, event)
    }

    fn ota_allowed(&self, stage: OtaStage) -> bool {
        self.0.ota_allowed(stage)
    }

    fn basic(&self, node: &NodeInfo) -> Option<BasicInfo> {
        self.0.basic(node)
    }

    fn power_descriptor(&self, node: &NodeInfo) -> PowerDescriptor {
        self.0.power_descriptor(node)
    }

    fn reset_to_defaults<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.0.reset_to_defaults(cx)
    }

    fn accepts(&self, ep: u8, cluster: u16, request: Request, from: Peer) -> bool {
        self.0.accepts(ep, cluster, request, from)
    }

    fn woke<H: Hal>(&mut self, cx: &mut Cx<'_, H>, why: Wake) {
        self.0.woke(cx, why)
    }

    fn dump_state(&self, w: &mut dyn core::fmt::Write) -> core::fmt::Result {
        self.0.dump_state(w)
    }
}

pub fn node(model: &'static str, image_type: u16) -> NodeInfo {
    NodeInfo { model, image_type, role: SLEEPY, mains_powered: false, ..sim::IDENTITY.node() }
}

pub struct Home<A: Application> {
    pub dev: Device<A>,
    pub ext: u64,
}

impl<A: Application> Home<A> {
    pub fn after(bulbs: usize, setup: impl FnOnce(&mut Net), ext: u64, node: NodeInfo, app: impl FnOnce(u32) -> A) -> Home<A> {
        let mut net = Net::new();
        for _ in 0..bulbs {
            net.join_node();
        }
        setup(&mut net);
        let dev = Sleeper::new(net, ext, node, app);
        let mut home = Home { dev, ext };
        let (port, coord) = (home.dev.port, home.net().coord.id);
        home.dev.net_mut().link(port, coord, 0);
        home
    }

    pub fn joined(bulbs: usize, ext: u64, node: NodeInfo, app: impl FnOnce(u32) -> A) -> Home<A> {
        Home::joined_after(bulbs, |_| {}, ext, node, app)
    }

    pub fn joined_after(bulbs: usize, setup: impl FnOnce(&mut Net), ext: u64, node: NodeInfo, app: impl FnOnce(u32) -> A) -> Home<A> {
        let mut home = Home::after(bulbs, setup, ext, node, app);
        home.dev.turn_until(5_000, "joined through the lamp, announced and its link key verified", |dev| {
            dev.stack.state() == State::Up && dev.net().coord.devices.iter().any(|d| d.ext == ext && d.announced && d.verified)
        });
        home
    }

    pub fn net(&self) -> &Net {
        self.dev.net()
    }

    pub fn net_mut(&mut self) -> &mut Net {
        self.dev.net_mut()
    }

    pub fn short(&self) -> u16 {
        self.dev.stack.short_address()
    }

    pub fn bulb_short(&self, n: usize) -> u16 {
        self.net().nodes[n].short()
    }

    pub fn bulb_ext(&self, n: usize) -> u64 {
        self.net().air.borrow().ports[self.net().nodes[n].id].ext
    }

    pub fn counts(&self) -> Counts {
        self.dev.counts()
    }

    pub fn bind(&mut self, src_ep: u8, cluster: u16, dst: u64, dst_ep: u8) -> u8 {
        let mut p = self.ext.to_le_bytes().to_vec();
        p.push(src_ep);
        p.extend_from_slice(&cluster.to_le_bytes());
        p.push(3);
        p.extend_from_slice(&dst.to_le_bytes());
        p.push(dst_ep);
        self.zdo(0x0021, &p)[1]
    }

    pub fn bind_group(&mut self, src_ep: u8, cluster: u16, group: u16) -> u8 {
        let mut p = self.ext.to_le_bytes().to_vec();
        p.push(src_ep);
        p.extend_from_slice(&cluster.to_le_bytes());
        p.push(1);
        p.extend_from_slice(&group.to_le_bytes());
        self.zdo(0x0021, &p)[1]
    }

    pub fn bind_to_coordinator(&mut self, src_ep: u8, cluster: u16) -> u8 {
        self.bind(src_ep, cluster, COORD_EXT, 1)
    }

    pub fn zdo(&mut self, cluster: u16, payload: &[u8]) -> Vec<u8> {
        let short = self.short();
        let seq = self.net_mut().coord.zdo(short, cluster, payload);
        let answered = move |dev: &Device<A>| dev.net().coord.zdo_rx.iter().any(|(s, c, f)| *s == short && *c == cluster | 0x8000 && f.first() == Some(&seq));
        self.dev.turn_until(2_000, "a ZDO answer", answered);
        self.net().coord.zdo_rx.iter().rev().find(|(s, c, f)| *s == short && *c == cluster | 0x8000 && f.first() == Some(&seq)).unwrap().2.clone()
    }

    pub fn zcl(&mut self, ep: u8, cluster: u16, fc: u8, cmd: u8, payload: &[u8]) -> Vec<u8> {
        self.zcl_at(ep, cluster, fc, cmd, payload).1
    }

    pub fn zcl_at(&mut self, ep: u8, cluster: u16, fc: u8, cmd: u8, payload: &[u8]) -> (u32, Vec<u8>) {
        let short = self.short();
        let seq = self.net_mut().coord.zcl_ep(short, ep, cluster, fc, cmd, payload);
        let find = move |dev: &Device<A>| {
            let rx = &dev.net().coord;
            rx.zcl_rx.iter().zip(rx.zcl_rx_at.iter()).rev().find(|((s, c, f), _)| *s == short && *c == cluster && f.get(1) == Some(&seq) && f[0] & 0x08 != 0).map(|(e, at)| (*at, e.2.clone()))
        };
        self.dev.turn_until(2_000, "a ZCL answer", move |dev| find(dev).is_some());
        find(&self.dev).unwrap()
    }

    pub fn reports(&self, cluster: u16) -> Vec<(u32, Vec<u8>)> {
        let short = self.short();
        let rx = &self.net().coord;
        rx.zcl_rx.iter().zip(rx.zcl_rx_at.iter()).filter(|((s, c, f), _)| *s == short && *c == cluster && f.get(2) == Some(&0x0A)).map(|((_, _, f), at)| (*at, f[3..].to_vec())).collect()
    }
}
