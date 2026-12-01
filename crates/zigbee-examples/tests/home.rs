use zigbee::mac::Role;
use zigbee::stack::{Application, NodeInfo, State};
use zigbee_bulb::ProductApp;
use zigbee_light::{Identity, LightApp};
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

pub type Bulb = ProductApp<LightApp>;
pub type Net = sim::NetOf<Bulb>;
pub type Device<A> = Sleeper<Lamp<Bulb>, A>;

impl sim::SimApp for Bulb {
    fn build(now: u32, identity: &Identity) -> Self {
        let clusters = LightApp::clusters(identity);
        ProductApp::new(LightApp::new(now, identity), identity.manufacturer_code, false, clusters)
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
