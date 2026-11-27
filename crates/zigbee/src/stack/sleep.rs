use super::{Application, Core, Cx, Stack, State, MAX_SLEEP_MS};
use crate::hal::{Depth, Hal, Sleep, Wake};
use crate::mac::Role;
#[doc = include_str!("../../docs/idle.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Idle {
    Busy,
    Until(u32),
    Forever,
}

const SLEEPY_DEEP_FROM_MS: u32 = 100;
#[doc = include_str!("../../docs/deep-sleep-from-ms.md")]
pub const fn deep_sleep_from_ms(role: Role) -> Option<u32> {
    match role {
        Role::EndDevice { rx_on_when_idle: false } => Some(SLEEPY_DEEP_FROM_MS),
        Role::EndDevice { rx_on_when_idle: true } | Role::Router => None,
    }
}
#[doc = include_str!("../../docs/depth-fn.md")]
pub fn depth(role: Role, idle: Idle, now: u32) -> Depth {
    let Some(from) = deep_sleep_from_ms(role) else {
        return Depth::Light;
    };
    match idle {
        Idle::Until(at) if at.wrapping_sub(now) < from => Depth::Light,
        Idle::Busy => Depth::Light,
        Idle::Until(_) | Idle::Forever => Depth::Deep,
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn idle(&self, app: &impl Application, now: u32) -> Idle {
        if self.wants_poll(app) || !self.rx_drained {
            return Idle::Busy;
        }
        match self.planned_deadline(app, now) {
            Some(at) if at == now => Idle::Busy,
            Some(at) if at.wrapping_sub(now) > MAX_SLEEP_MS => Idle::Until(now.wrapping_add(MAX_SLEEP_MS)),
            Some(at) => Idle::Until(at),
            None => Idle::Forever,
        }
    }

    fn listens_in_sleep(&self) -> bool {
        let joining = matches!(self.state, State::Scan | State::AssocPoll | State::AssocWait | State::WaitKey);
        joining || self.listens_for_the_link_key() || self.listens_for_the_rejoin() || self.receive_window_open() || !matches!(self.node.role, Role::EndDevice { rx_on_when_idle: false })
    }

    fn radio_after_sleep(&mut self) {
        if !self.listens_in_sleep() {
            self.hal.set_channel(self.nib.channel);
            self.hal.set_filter(self.nib.pan, self.nib.short);
            self.hal.receiver(!self.rests_between_polls());
        }
    }
}

impl<H: Hal, A: Application> Stack<H, A> {
    #[doc = include_str!("../../docs/stack-idle.md")]
    pub fn idle(&mut self) -> Idle {
        let now = self.core.hal.now_ms();
        self.core.idle(&self.app, now)
    }
    #[doc = include_str!("../../docs/stack-woke.md")]
    pub fn woke(&mut self, why: Wake) {
        self.core.radio_after_sleep();
        self.app.woke(&mut Cx::new(&mut self.core), why);
    }
}

impl<H: Hal + Sleep, A: Application> Stack<H, A> {
    fn sleep_until_woken(&mut self, idle: Idle) -> Wake {
        let now = self.core.hal.now_ms();
        let off = !self.core.listens_in_sleep();
        let depth = if off { depth(self.core.node.role, idle, now) } else { Depth::Light };
        let until = match idle {
            Idle::Until(at) => Some(at),
            Idle::Busy | Idle::Forever => None,
        };
        if off {
            self.core.hal.receiver(false);
        }
        if depth == Depth::Deep {
            self.core.hibernate();
        }
        self.core.hal.sleep(until, depth)
    }
}
#[doc = include_str!("../../docs/run-once.md")]
pub fn run_once<H: Hal + Sleep, A: Application>(stack: &mut Stack<H, A>) -> Wake {
    stack.step();
    let idle = loop {
        match stack.idle() {
            Idle::Busy => stack.step(),
            idle => break idle,
        }
    };
    let why = stack.sleep_until_woken(idle);
    stack.woke(why);
    why
}
#[doc = include_str!("../../docs/run.md")]
pub fn run<H: Hal + Sleep, A: Application>(stack: &mut Stack<H, A>) -> ! {
    loop {
        run_once(stack);
    }
}

#[cfg(test)]
mod tests;
