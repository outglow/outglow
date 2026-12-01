use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

use zigbee::hal::{Depth, Sleep, Wake};

use super::SimHal;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Slept {
    pub at: u32,
    pub until: Option<u32>,
    pub depth: Depth,
    pub listening: bool,
    pub woke_at: u32,
    pub why: Wake,
}

type Pass = Box<dyn FnMut(&mut dyn Any, u32)>;

thread_local! {
    static WORLD: RefCell<Option<(Box<dyn Any>, Pass)>> = RefCell::default();
    static SLEPT: RefCell<HashMap<usize, Vec<Slept>>> = RefCell::default();
    static INPUTS: RefCell<HashMap<usize, VecDeque<(u32, Wake)>>> = RefCell::default();
}

pub fn input(port: usize, at: u32, why: Wake) {
    INPUTS.with_borrow_mut(|i| i.entry(port).or_default().push_back((at, why)));
}

pub fn slept(port: usize) -> Vec<Slept> {
    SLEPT.with_borrow_mut(|s| s.remove(&port).unwrap_or_default())
}

fn not_after(a: u32, b: u32) -> bool {
    b.wrapping_sub(a) as i32 >= 0
}

#[doc = include_str!("../docs/world.md")]
pub fn in_world<W: Any, T>(world: W, mut pass: impl FnMut(&mut W, u32) + 'static, run: impl FnOnce() -> T) -> (W, T) {
    let pass: Pass = Box::new(move |w, ms| pass(w.downcast_mut::<W>().expect("the world's own type"), ms));
    let before = WORLD.replace(Some((Box::new(world), pass)));
    assert!(before.is_none(), "one world at a time");
    let out = run();
    let (world, _) = WORLD.take().expect("the world put in");
    (*world.downcast::<W>().expect("the world's own type"), out)
}

fn pass_world(ms: u32) -> bool {
    WORLD.with_borrow_mut(|w| w.as_mut().map(|(world, pass)| pass(world.as_mut(), ms)).is_some())
}

fn next_input(port: usize) -> Option<u32> {
    INPUTS.with_borrow(|i| i.get(&port).and_then(|q| q.front()).map(|(at, _)| *at))
}

impl SimHal {
    fn wait_in_world(&self, until: Option<u32>) {
        loop {
            let air = self.air.borrow();
            let (now, port) = (air.now, &air.ports[self.id]);
            let listening = port.rx_on;
            if listening && !port.queue.is_empty() {
                return;
            }
            drop(air);
            let input = next_input(self.id).filter(|at| until.is_none_or(|u| not_after(*at, u)));
            let target = match (input, until) {
                (Some(a), Some(b)) => Some(if not_after(a, b) { a } else { b }),
                (a, b) => a.or(b),
            };
            let ms = match (target, listening) {
                (Some(t), _) if not_after(t, now) => return,
                (_, true) => 1,
                (Some(t), false) => t.wrapping_sub(now),
                (None, false) => return,
            };
            if !pass_world(ms) {
                return;
            }
        }
    }
}

impl Sleep for SimHal {
    fn sleep(&mut self, until: Option<u32>, depth: Depth) -> Wake {
        let (asleep_at, listening) = {
            let air = self.air.borrow();
            (air.now, air.ports[self.id].rx_on)
        };
        self.wait_in_world(until);
        let mut air = self.air.borrow_mut();
        let at = air.now;
        let heard = listening && !air.ports[self.id].queue.is_empty();
        let input = || {
            INPUTS.with_borrow_mut(|i| {
                let q = i.entry(self.id).or_default();
                let first = q.front().copied().filter(|(when, _)| until.is_none_or(|u| not_after(*when, u)));
                first.inspect(|_| {
                    q.pop_front();
                })
            })
        };
        let later = |t: u32| if not_after(t, at) { at } else { t };
        let (woke_at, why) = match (heard, if heard { None } else { input() }, until) {
            (true, _, _) => (at, Wake::Radio),
            (false, Some((when, why)), _) => (later(when), why),
            (false, None, Some(u)) => (later(u), Wake::Timer),
            (false, None, None) => panic!("asleep from {at} without a timer and nothing to wake it"),
        };
        air.now = woke_at;
        air.ports[self.id].activity.wakes.count(why);
        air.ports[self.id].wakes.push((woke_at, why));
        if depth == Depth::Deep && air.ports[self.id].deep_loses_radio {
            let p = &mut air.ports[self.id];
            (p.channel, p.pan, p.short) = (0, 0xFFFF, 0xFFFF);
        }
        SLEPT.with_borrow_mut(|s| s.entry(self.id).or_default().push(Slept { at: asleep_at, until, depth, listening, woke_at, why }));
        why
    }
}
