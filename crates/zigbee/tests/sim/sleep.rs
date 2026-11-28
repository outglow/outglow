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

thread_local! {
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

impl Sleep for SimHal {
    fn sleep(&mut self, until: Option<u32>, depth: Depth) -> Wake {
        let mut air = self.air.borrow_mut();
        let at = air.now;
        let listening = air.ports[self.id].rx_on;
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
        SLEPT.with_borrow_mut(|s| s.entry(self.id).or_default().push(Slept { at, until, depth, listening, woke_at, why }));
        why
    }
}
