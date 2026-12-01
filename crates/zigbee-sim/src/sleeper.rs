use zigbee::hal::Wake;
use zigbee::mac;
use zigbee::stack::{run_once, Application, NodeInfo, Stack};

use super::{Model, Net, SimHal};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Counts {
    pub wakes: usize,
    pub rx_ms: u32,
    pub frames: usize,
    pub data_requests: usize,
}

impl core::ops::Sub for Counts {
    type Output = Counts;

    fn sub(self, before: Counts) -> Counts {
        Counts { wakes: self.wakes - before.wakes, rx_ms: self.rx_ms - before.rx_ms, frames: self.frames - before.frames, data_requests: self.data_requests - before.data_requests }
    }
}

pub fn data_request(mpdu: &[u8]) -> bool {
    mac::Header::parse(mpdu).is_some_and(|(h, off)| h.frame_type == mac::FRAME_CMD && mpdu.get(off) == Some(&mac::CMD_DATA_REQ))
}

#[doc = include_str!("../docs/sleeper.md")]
pub struct Sleeper<M: Model + 'static, A: Application> {
    world: Option<Net<M>>,
    pub port: usize,
    pub stack: Stack<SimHal, A>,
    pub node: NodeInfo,
}

impl<M: Model + 'static, A: Application> Sleeper<M, A> {
    pub fn new(net: Net<M>, ext: u64, node: NodeInfo, app: impl FnOnce(u32) -> A) -> Self {
        let port = net.air.borrow_mut().add_port(ext);
        let mut air = net.air.borrow_mut();
        let p = &mut air.ports[port];
        (p.retain_every, p.measures_noise, p.no_black_box) = (None, false, true);
        drop(air);
        let stack = Stack::with(super::rig::hal(&net, port), node, app);
        Sleeper { world: Some(net), port, stack, node }
    }

    pub fn net(&self) -> &Net<M> {
        self.world.as_ref().expect("the world is back after each turn")
    }

    pub fn net_mut(&mut self) -> &mut Net<M> {
        self.world.as_mut().expect("the world is back after each turn")
    }

    pub fn now(&self) -> u32 {
        self.net().now()
    }

    pub fn turn(&mut self) -> Wake {
        let world = self.world.take().expect("the world is back after each turn");
        let stack = &mut self.stack;
        let (world, why) = super::sleep::in_world(world, |net: &mut Net<M>, ms| net.run(ms), || run_once(stack));
        self.world = Some(world);
        why
    }

    pub fn turn_until(&mut self, max_turns: usize, what: &str, mut done: impl FnMut(&Self) -> bool) {
        for _ in 0..max_turns {
            if done(self) {
                return;
            }
            self.turn();
        }
        assert!(done(self), "not within {max_turns} wakes: {what}");
    }

    pub fn run_to(&mut self, at: u32) {
        while (at.wrapping_sub(self.now()) as i32) > 0 {
            self.turn();
        }
    }

    pub fn restart(&mut self, app: impl FnOnce(u32) -> A) {
        let hal = super::rig::hal(self.net(), self.port);
        self.net().air.borrow_mut().ports[self.port].queue.clear();
        self.stack = Stack::with(hal, self.node, app);
    }

    pub fn counts(&self) -> Counts {
        let air = self.net().air.borrow();
        let port = &air.ports[self.port];
        let sent = air.log.iter().filter(|(_, from, _)| *from == self.port);
        let (frames, data_requests) = sent.fold((0, 0), |(f, d), (_, _, mpdu)| (f + 1, d + data_request(mpdu) as usize));
        Counts { wakes: port.wakes.len(), rx_ms: port.listening(air.now).ms, frames, data_requests }
    }

    pub fn wakes_between(&self, from: u32, to: u32) -> Vec<(u32, Wake)> {
        let air = self.net().air.borrow();
        air.ports[self.port].wakes.iter().filter(|(at, _)| *at >= from && *at < to).copied().collect()
    }

    pub fn sent_between(&self, from: u32, to: u32) -> Vec<(u32, Vec<u8>)> {
        let air = self.net().air.borrow();
        air.log.iter().filter(|(at, f, _)| *f == self.port && *at >= from && *at < to).map(|(at, _, mpdu)| (*at, mpdu.clone())).collect()
    }
}
