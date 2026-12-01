use super::Core;
use crate::hal::Hal;
use crate::nwk::Header;

pub const BOX_PAGES: usize = 0;
pub const BOX_FIRST: u16 = 0x6000;

#[doc = include_str!("../../docs/blackbox-off.md")]
#[derive(Debug)]
pub struct BlackBox;

impl BlackBox {
    pub const EMPTY: BlackBox = BlackBox;
}

impl<H: Hal> Core<H> {
    pub(crate) fn box_frame(&mut self, _mac_dst: u16, _h: &Header, _payload: &[u8], _attempts: u8, _status: u8) {}

    pub(crate) fn box_link(&mut self, _now: u32, _slot: usize, _attempts: u8, _ok: bool) {}

    pub(crate) fn box_clear_link(&mut self, _slot: usize) {}

    pub(crate) fn box_timers(&mut self, _now: u32) {}

    #[cfg(feature = "diagnostics")]
    pub(crate) fn box_page(&mut self, _page: u16, _out: &mut [u8; 64]) -> usize {
        0
    }

    pub(crate) fn box_fresh(&mut self, _now: u32) {}

    pub(crate) fn box_deadline(&self, _now: u32) -> Option<u32> {
        None
    }

    #[cfg(test)]
    pub(crate) fn box_rows_from(&mut self, _at: u32) {}
}
