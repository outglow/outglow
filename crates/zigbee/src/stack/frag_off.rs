use super::{Application, Core};
use crate::hal::Hal;
use crate::util::Buffer;

pub(crate) const MAX_ASDU: usize = super::aps::SINGLE_MAX;

pub(crate) fn read_reserve(_table: bool) -> usize {
    0
}

pub(crate) fn cut<const N: usize>(rsp: &Buffer<N>) -> bool {
    !rsp.ok()
}

pub(crate) fn fits<const N: usize>(rsp: &Buffer<N>, octets: usize) -> bool {
    rsp.room() >= octets
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Addressing {
    pub peer: u16,
    pub dst_ep: u8,
    pub src_ep: u8,
    pub cluster: u16,
    pub profile: u16,
    pub counter: u8,
}

#[derive(Debug)]
pub(crate) struct Frag;

impl Frag {
    #[inline(always)]
    pub(crate) fn new() -> Self {
        Frag
    }

    #[cfg(feature = "sleepy")]
    pub(crate) fn receiving(&self) -> bool {
        false
    }

    #[cfg(feature = "sleepy")]
    pub(crate) fn sending(&self) -> bool {
        false
    }

    pub(crate) fn reset(&mut self) {}
}

impl<H: Hal> Core<H> {
    pub(crate) fn on_fragment(&mut self, _app: &mut impl Application, _a: Addressing, _kind: u8, _block: u8, _data: &[u8]) -> Option<()> {
        None
    }

    pub(crate) fn send_fragmented(&mut self, _a: Addressing, _payload: &[u8], _secure: bool) {
        self.diag.add(super::diag::k::APS_TX_UCAST_FAIL);
    }

    pub(crate) fn on_fragment_ack(&mut self, _src: u16, _counter: u8, _block: u8, _bits: u8) {}

    pub(crate) fn frag_timers(&mut self, _now: u32) {}

    pub(crate) fn frag_deadline(&self, _now: u32) -> Option<u32> {
        None
    }
}
