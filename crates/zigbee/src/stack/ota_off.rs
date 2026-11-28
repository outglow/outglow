use super::Core;
use crate::hal::Hal;
use crate::util::Reader;

pub(crate) const OTA: u16 = 0x0019;
pub(crate) const OUT_CLUSTERS: &[u16] = &[];

#[doc = include_str!("../../docs/ota-state.md")]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OtaState {
    Idle,
    Querying,
    Downloading,
    Finishing,
    Waiting,
    Held,
}

#[derive(Debug)]
pub(crate) struct Ota;

impl Ota {
    #[inline(always)]
    pub(crate) fn new(_now: u32) -> Ota {
        Ota
    }
}

impl<H: Hal> Core<H> {
    pub fn ota_state(&self) -> OtaState {
        OtaState::Idle
    }

    pub(crate) fn ota_server_found(&mut self, _src: u16, _endpoint: u8) {}

    pub(crate) fn ota_timers(&mut self, _now: u32) {}

    pub(crate) fn on_ota(&mut self, _src: u16, _src_ep: u8, _unicast: bool, _cmd: u8, _r: Reader) -> Option<()> {
        None
    }

    pub(crate) fn ota_deadline(&self, _now: u32) -> Option<u32> {
        None
    }

    pub(crate) fn ota_fresh(&mut self, _now: u32) {}

    pub(crate) fn ota_at(&self) -> u32 {
        0
    }

    pub(crate) fn ota_thaw(&mut self, _at: u32) {}
}
