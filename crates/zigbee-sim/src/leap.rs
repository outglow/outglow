use std::cell::Cell;
use std::sync::OnceLock;

use super::{Model, Net, Node};

pub const POLLING_ENV: &str = "ZIGBEE_SIM_POLLING";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Polling {
    Every,
    Watched,
    Leaping,
    Jumping,
}

thread_local! {
    static FORCED: Cell<Option<Polling>> = const { Cell::new(None) };
    static SKIPPED: Cell<u64> = const { Cell::new(0) };
    static LATE_BY: Cell<u32> = const { Cell::new(0) };
}

fn polling_of_the_run() -> Polling {
    static MODE: OnceLock<Polling> = OnceLock::new();
    *MODE.get_or_init(|| match std::env::var(POLLING_ENV).as_deref() {
        Ok("every") => Polling::Every,
        Ok("watch") => Polling::Watched,
        Ok("leap") => Polling::Leaping,
        Ok("jump") => Polling::Jumping,
        Ok(other) => panic!("{POLLING_ENV} is every, watch, leap or jump, not {other}"),
        Err(_) => Polling::Jumping,
    })
}

pub fn polling() -> Polling {
    FORCED.get().unwrap_or_else(polling_of_the_run)
}

pub fn millisecond_modes() -> &'static [Polling] {
    match polling_of_the_run() {
        Polling::Every | Polling::Watched => &[Polling::Every, Polling::Watched],
        Polling::Leaping | Polling::Jumping => &[],
    }
}

pub fn under<T>(polling: Polling, run: impl FnOnce() -> T) -> (T, u64) {
    let before = FORCED.replace(Some(polling));
    SKIPPED.set(0);
    let out = run();
    FORCED.set(before);
    (out, SKIPPED.get())
}

pub fn with_deadlines_late_by<T>(ms: u32, run: impl FnOnce() -> T) -> T {
    let before = LATE_BY.replace(ms);
    let out = run();
    LATE_BY.set(before);
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Counts {
    frames: usize,
    nv_writes: u32,
    traces: usize,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Seen {
    sent_now: usize,
    nv_writes: u32,
    traces: usize,
    nv: Vec<(u8, Vec<u8>)>,
    retained: Option<Vec<u8>>,
    radio: (u8, u16, u16, u16),
    poll_children: Option<Vec<u16>>,
    pending: (Vec<u16>, Vec<u64>),
    activated: bool,
    observed: usize,
    wants_poll: bool,
    state: String,
}

impl Seen {
    pub fn difference(&self, other: &Seen) -> String {
        let lines = self.state.lines().zip(other.state.lines()).filter(|(a, b)| a != b);
        let part = |line: &str, from: usize| line.chars().skip(from.saturating_sub(60)).take(240).collect::<String>();
        let mut out: Vec<String> = lines
            .map(|(a, b)| {
                let same = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
                format!("  {}\n  was ..{}\n  is  ..{}", a.split(' ').next().unwrap_or(""), part(a, same), part(b, same))
            })
            .collect();
        let (a, b) = (self.outside(), other.outside());
        if a != b {
            out.push(format!("  was {a:?}\n  is  {b:?}"));
        }
        out.join("\n")
    }

    pub fn state(&self) -> &str {
        &self.state
    }

    fn outside(&self) -> Seen {
        Seen { state: String::new(), ..self.clone() }
    }
}

struct Quiet {
    since: u32,
    deadline: Option<u32>,
    seen: Option<Seen>,
}

impl<M: Model> Node<M> {
    fn waits_for_harness(&self, now: u32) -> bool {
        self.model.waits_for_harness(now)
    }

    fn woken(&self, now: u32) -> bool {
        let air = self.stack.hal.air.borrow();
        let port = &air.ports[self.id];
        let (queued, supply) = (!port.queue.is_empty(), port.nv_log.back);
        drop(air);
        queued || supply || self.stack.wants_poll() || self.waits_for_harness(now)
    }

    fn deadline(&self, now: u32) -> Option<u32> {
        let late = LATE_BY.get();
        let from = now.wrapping_sub(late);
        let joined = self.stack.state() == zigbee::stack::State::Up;
        if zigbee::stack::Application::next_deadline(self.stack.app(), from, joined).is_some_and(|at| (at.wrapping_sub(from) as i32) <= 0) {
            return Some(now);
        }
        self.stack.next_deadline(from).filter(|at| at.wrapping_sub(from) != zigbee::stack::MAX_SLEEP_MS).map(|at| at.wrapping_add(late))
    }

    pub fn idle(&self, now: u32) -> bool {
        !self.woken(now) && self.deadline(now) != Some(now)
    }

    fn counts(&self) -> Counts {
        let air = self.stack.hal.air.borrow();
        let port = &air.ports[self.id];
        Counts { frames: air.log.len(), nv_writes: port.nv_writes, traces: port.traces.len() }
    }

    pub fn seen(&self) -> Seen {
        let mut state = String::new();
        self.stack.dump_state(&mut state).unwrap();
        let air = self.stack.hal.air.borrow();
        let port = &air.ports[self.id];
        let mut nv: Vec<(u8, Vec<u8>)> = port.nv.iter().map(|(k, v)| (*k, v.clone())).collect();
        nv.sort();
        Seen {
            sent_now: air.log.iter().rev().take_while(|e| e.0 == air.now).filter(|e| e.1 == self.id).count(),
            nv_writes: port.nv_writes,
            traces: port.traces.len(),
            nv,
            retained: port.retained.clone(),
            radio: (port.channel, port.pan, port.short, port.probe_pan),
            poll_children: port.poll_children.clone(),
            pending: port.pending.clone(),
            activated: port.activated,
            observed: port.zcl_received.len(),
            wants_poll: self.stack.wants_poll(),
            state,
        }
    }

    fn work(&mut self) {
        self.woken += 1;
        let before = self.audits.then(|| self.seen());
        M::work(self);
        self.stack.hal.air.borrow_mut().ports[self.id].nv_log.back = false;
        M::tick(self);
        let empty = before.is_some_and(|b| b == self.seen());
        let mut air = self.stack.hal.air.borrow_mut();
        let activity = &mut air.ports[self.id].activity;
        activity.cpu_polls += 1;
        activity.empty_polls += empty as u64;
    }

    fn poll_early(&mut self, n: usize, now: u32, quiet: &Quiet) {
        let deadline = self.deadline(now);
        assert_eq!(deadline, quiet.deadline, "node {n}: the deadline moved at {now} with nothing received since {}", quiet.since);
        let before = self.counts();
        let command = M::poll_once(self);
        assert!(command.is_none(), "node {n}: {command:?} from a poll at {now}, before the deadline {deadline:?}");
        assert_eq!(self.counts(), before, "node {n}: a poll at {now}, before the deadline {deadline:?}, reached the air, the NV or the trace");
    }

    fn unchanged_since(&self, n: usize, now: u32, quiet: &Quiet) {
        let Some(before) = &quiet.seen else { return };
        let seen = self.seen();
        assert!(seen == *before, "node {n}: polls from {} until {now}, all before the deadline {:?}, changed\n{}", quiet.since, quiet.deadline, before.difference(&seen));
    }
}

impl<M: Model> Net<M> {
    fn tick_world(&mut self) -> u32 {
        let mut air = self.air.borrow_mut();
        air.now = air.now.wrapping_add(1);
        let now = air.now;
        drop(air);
        self.coord.poll();
        self.parents.iter_mut().for_each(super::Parent::poll);
        now
    }

    fn powered(&self, n: usize) -> bool {
        self.air.borrow().ports[self.nodes[n].id].powered
    }

    fn leap(&mut self, ms: u32) {
        for _ in 0..ms {
            let now = self.tick_world();
            for n in 0..self.nodes.len() {
                if !self.powered(n) {
                    continue;
                }
                if self.nodes[n].idle(now) {
                    SKIPPED.set(SKIPPED.get() + 1);
                    continue;
                }
                self.nodes[n].work();
            }
        }
    }

    fn next_event(&self, now: u32, due: &[Option<u32>]) -> u32 {
        let soon = now.wrapping_add(1);
        let mut next = None::<u32>;
        let mut sooner = |at: u32| {
            if next.is_none_or(|n| at.wrapping_sub(now) < n.wrapping_sub(now)) {
                next = Some(at);
            }
        };
        for n in 0..self.nodes.len() {
            if !self.powered(n) {
                continue;
            }
            let at = match self.nodes[n].woken(soon) {
                true => soon,
                false => match due[n] {
                    Some(at) if (at.wrapping_sub(now) as i32) > 0 => at,
                    Some(_) => soon,
                    None => continue,
                },
            };
            if at == soon {
                return soon;
            }
            sooner(at);
        }
        sooner(self.coord.next_event(now));
        for p in &self.parents {
            sooner(p.next_event(now));
        }
        next.unwrap_or(soon)
    }

    fn jump(&mut self, ms: u32) {
        let end = self.now().wrapping_add(ms);
        let mut due: Vec<Option<u32>> = Vec::with_capacity(self.nodes.len());
        while self.now() != end {
            let now = self.now();
            due.clear();
            due.extend((0..self.nodes.len()).map(|n| if self.powered(n) { self.nodes[n].deadline(now) } else { None }));
            let next = self.next_event(now, &due);
            let to = if next.wrapping_sub(now) < end.wrapping_sub(now) { next } else { end };
            let skipped = to.wrapping_sub(now) - 1;
            SKIPPED.set(SKIPPED.get() + skipped as u64 * self.nodes.len() as u64);
            self.air.borrow_mut().now = to.wrapping_sub(1);
            let now = self.tick_world();
            for n in 0..self.nodes.len() {
                if !self.powered(n) {
                    continue;
                }
                let deadline_due = due[n].is_some_and(|at| (now.wrapping_sub(at) as i32) >= 0);
                if !self.nodes[n].woken(now) && !deadline_due {
                    SKIPPED.set(SKIPPED.get() + 1);
                    continue;
                }
                self.nodes[n].work();
            }
        }
    }

    fn watch(&mut self, ms: u32, deep: bool) {
        let mut quiet: Vec<Option<Quiet>> = self.nodes.iter().map(|_| None).collect();
        let mut now = self.now();
        for _ in 0..ms {
            now = self.tick_world();
            for n in 0..self.nodes.len() {
                if !self.powered(n) {
                    continue;
                }
                let node = &mut self.nodes[n];
                if node.idle(now) {
                    let q = quiet[n].get_or_insert_with(|| Quiet { since: now, deadline: node.deadline(now), seen: deep.then(|| node.seen()) });
                    node.poll_early(n, now, q);
                    continue;
                }
                if let Some(q) = quiet[n].take() {
                    node.unchanged_since(n, now, &q);
                }
                let timed = (deep && !node.woken(now) && !M::polled_always(node.stack.app())).then(|| node.seen());
                node.work();
                if let Some(before) = timed {
                    assert!(node.seen() != before, "node {n}: the deadline at {now} came and the poll changed nothing");
                }
            }
        }
        for (n, q) in quiet.iter().enumerate() {
            if let Some(q) = q {
                self.nodes[n].unchanged_since(n, now, q);
            }
        }
    }

    pub(super) fn run_as(&mut self, polling: Polling, ms: u32) {
        match polling {
            Polling::Every => unreachable!("the plain run is Net::run itself"),
            Polling::Watched => self.watch(ms, ms > 1),
            Polling::Leaping => self.leap(ms),
            Polling::Jumping => self.jump(ms),
        }
    }
}
