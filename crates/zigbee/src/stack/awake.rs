use super::{Application, Core, Stack};
use crate::hal::Hal;
#[cfg(feature = "sleepy")]
use super::MAX_SLEEP_MS;
#[cfg(feature = "sleepy")]
use crate::util::due;
#[cfg(feature = "sleepy")]
use super::deadline::soonest;
#[doc = include_str!("../../docs/holder.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holder {
    App,
    Transaction,
    PollControl,
    Ota,
    Commissioning,
}

impl Holder {
    pub const ALL: [Holder; 5] = [Holder::App, Holder::Transaction, Holder::PollControl, Holder::Ota, Holder::Commissioning];

    #[cfg(feature = "sleepy")]
    fn index(self) -> usize {
        match self {
            Holder::App => 0,
            Holder::Transaction => 1,
            Holder::PollControl => 2,
            Holder::Ota => 3,
            Holder::Commissioning => 4,
        }
    }
}
#[doc = include_str!("../../docs/poll-rate.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PollRate {
    pub long_ms: u32,
    pub short_ms: u32,
}

impl PollRate {
    pub const DEFAULT: PollRate = PollRate { long_ms: 5_000, short_ms: 500 };
}

#[cfg(feature = "sleepy")]
#[derive(Debug, Clone, Copy)]
pub(crate) struct Awake {
    held: u8,
    until: [u32; Holder::ALL.len()],
    rate: PollRate,
    most_ms: u32,
}

#[cfg(not(feature = "sleepy"))]
#[derive(Debug, Clone, Copy)]
pub(crate) struct Awake;

#[cfg(feature = "sleepy")]
impl Awake {
    pub(crate) const fn new() -> Awake {
        Awake { held: 0, until: [0; Holder::ALL.len()], rate: PollRate::DEFAULT, most_ms: u32::MAX }
    }

    fn left(&self, who: Holder, now: u32) -> Option<u32> {
        let until = self.until[who.index()];
        (self.held & 1 << who.index() != 0 && !due(now, until)).then(|| until.wrapping_sub(now))
    }

    pub(crate) fn hold(&mut self, who: Holder, ms: u32, clock: impl FnOnce() -> u32) {
        let now = clock();
        let left = self.left(who, now).unwrap_or(0);
        self.until[who.index()] = now.wrapping_add(left.max(ms));
        self.held |= 1 << who.index();
    }

    pub(crate) fn release(&mut self, who: Holder) {
        self.held &= !(1 << who.index());
    }

    pub(crate) fn holds(&self, who: Holder, now: u32) -> bool {
        self.left(who, now).is_some()
    }

    pub(crate) fn expire(&mut self, clock: impl FnOnce() -> u32) {
        let now = clock();
        for who in Holder::ALL {
            if self.left(who, now).is_none() {
                self.release(who);
            }
        }
    }

    pub(crate) fn set_rate(&mut self, rate: PollRate) {
        self.rate = rate;
    }

    pub(crate) fn fast_until(&self, now: u32) -> Option<u32> {
        Holder::ALL.into_iter().filter_map(|who| self.left(who, now)).max().map(|left| now.wrapping_add(left))
    }

    pub(crate) fn deadline(&self, now: u32) -> Option<u32> {
        soonest(now, Holder::ALL.into_iter().filter(|who| self.held & 1 << who.index() != 0).map(|who| self.until[who.index()]))
    }

    pub(crate) fn interval(&self, now: u32) -> Option<u32> {
        let ms = match self.fast_until(now) {
            Some(_) => self.rate.short_ms,
            None => self.rate.long_ms,
        };
        Some(ms.min(self.most_ms))
    }

    pub(crate) fn period(&self, fast: bool) -> u32 {
        let ms = match fast {
            true => self.rate.short_ms,
            false => self.rate.long_ms,
        };
        ms.min(self.most_ms).min(MAX_SLEEP_MS)
    }

    pub(crate) fn poll_at_most(&mut self, ms: Option<u32>) {
        self.most_ms = ms.unwrap_or(u32::MAX);
    }
}

#[cfg(not(feature = "sleepy"))]
impl Awake {
    pub(crate) const fn new() -> Awake {
        Awake
    }

    pub(crate) fn hold(&mut self, _who: Holder, _ms: u32, _clock: impl FnOnce() -> u32) {}

    pub(crate) fn expire(&mut self, _clock: impl FnOnce() -> u32) {}

    pub(crate) fn release(&mut self, _who: Holder) {}

    pub(crate) fn set_rate(&mut self, _rate: PollRate) {}

    pub(crate) fn poll_at_most(&mut self, _ms: Option<u32>) {}

    pub(crate) fn fast_until(&self, _now: u32) -> Option<u32> {
        None
    }

    pub(crate) fn deadline(&self, _now: u32) -> Option<u32> {
        None
    }

    pub(crate) fn interval(&self, _now: u32) -> Option<u32> {
        None
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn awake_expire(&mut self) {
        self.awake.expire(|| self.hal.now_ms());
    }

    pub(crate) fn stay_awake(&mut self, who: Holder, ms: u32) {
        self.awake.hold(who, ms, || self.hal.now_ms());
    }
}

impl<H: Hal, A: Application> Stack<H, A> {
    #[doc = include_str!("../../docs/fast-poll-until.md")]
    pub fn fast_poll_until(&self, now: u32) -> Option<u32> {
        self.core.awake.fast_until(now)
    }
    #[doc = include_str!("../../docs/poll-interval.md")]
    pub fn poll_interval(&self, now: u32) -> Option<u32> {
        self.core.awake.interval(now)
    }
    #[doc = include_str!("../../docs/stack-set-poll.md")]
    pub fn set_poll(&mut self, rate: PollRate) {
        self.core.awake.set_rate(rate);
    }
    #[doc = include_str!("../../docs/stack-stay-awake.md")]
    pub fn stay_awake(&mut self, who: Holder, ms: u32) {
        self.core.stay_awake(who, ms);
    }

    pub fn release(&mut self, who: Holder) {
        self.core.awake.release(who);
    }
}
