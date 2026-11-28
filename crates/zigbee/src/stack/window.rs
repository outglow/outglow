use super::Core;
use crate::hal::Hal;
#[cfg(feature = "sleepy")]
use {super::Holder, crate::util::elapsed};

#[cfg(feature = "sleepy")]
#[doc = include_str!("../../docs/commissioning-window-ms.md")]
pub const WINDOW_MS: u32 = 180_000;
#[cfg(feature = "sleepy")]
const WINDOW_EXTEND_MS: u32 = 15_000;
#[cfg(feature = "sleepy")]
const WINDOW_LIMIT_MS: u32 = 600_000;

#[cfg(feature = "sleepy")]
#[derive(Debug, Clone, Copy)]
pub(crate) struct Window {
    opened: u32,
}

#[cfg(not(feature = "sleepy"))]
#[derive(Debug, Clone, Copy)]
pub(crate) struct Window;

#[cfg(feature = "sleepy")]
impl Window {
    pub(crate) const fn new() -> Window {
        Window { opened: 0 }
    }
}

#[cfg(not(feature = "sleepy"))]
impl Window {
    pub(crate) const fn new() -> Window {
        Window
    }
}

#[cfg(feature = "sleepy")]
impl<H: Hal> Core<H> {
    pub(crate) fn window_open(&mut self, now: u32) {
        if self.listens() {
            return;
        }
        self.window.opened = now;
        self.stay_awake(Holder::Commissioning, WINDOW_MS);
    }

    pub(crate) fn window_extend(&mut self) {
        let now = self.hal.now_ms();
        let left = WINDOW_LIMIT_MS.saturating_sub(elapsed(now, self.window.opened));
        if self.awake.holds(Holder::Commissioning, now) {
            self.stay_awake(Holder::Commissioning, WINDOW_EXTEND_MS.min(left));
        }
    }
}

#[cfg(not(feature = "sleepy"))]
impl<H: Hal> Core<H> {
    pub(crate) fn window_open(&mut self, _now: u32) {}

    pub(crate) fn window_extend(&mut self) {}
}
