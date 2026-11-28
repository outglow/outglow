use super::Core;
use crate::hal::Hal;

#[derive(Debug, Clone, Copy)]
pub(crate) struct FindBind;

impl FindBind {
    #[inline(always)]
    pub(crate) const fn new() -> FindBind {
        FindBind
    }

    #[cfg(feature = "sleepy")]
    #[inline(always)]
    pub(crate) fn active(&self) -> bool {
        false
    }

    #[inline(always)]
    pub(crate) fn reset(&mut self) {}
}

impl<H: Hal> Core<H> {
    #[inline(always)]
    pub(crate) fn fb_respondent(&mut self, _ep: u8, _seq: u8, _src: u16, _src_ep: u8) -> bool {
        false
    }

    #[inline(always)]
    pub(crate) fn fb_timers(&mut self, _app: &mut impl super::Application, _now: u32) {}

    #[inline(always)]
    pub(crate) fn fb_deadline(&self, _now: u32) -> Option<u32> {
        None
    }
}
