use super::{Application, Core, Peer, Request};
use crate::hal::Hal;

#[cfg(feature = "sender-check")]
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sender(Option<(u16, u8)>);

#[cfg(not(feature = "sender-check"))]
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sender;

#[cfg(feature = "sender-check")]
impl Sender {
    pub(crate) const fn new() -> Sender {
        Sender(None)
    }
}

#[cfg(not(feature = "sender-check"))]
impl Sender {
    pub(crate) const fn new() -> Sender {
        Sender
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn ext_known(&self, short: u16) -> Option<u64> {
        let tc = (short == 0x0000 && self.nib.tc_ext != 0).then_some(self.nib.tc_ext);
        let neighbor = || self.neighbors.iter().find(|n| n.used && n.short == short).map(|n| n.ext);
        let mapped = || self.addr_map.iter().find(|e| e.1 == short && e.0 != 0).map(|e| e.0);
        tc.or_else(neighbor).or_else(|| self.upstream.ext_of(short)).or_else(mapped)
    }
}

#[cfg(feature = "sender-check")]
impl<H: Hal> Core<H> {
    fn peer(&self, short: u16, ep: u8) -> Peer {
        Peer { short, ep, ext: self.ext_known(short) }
    }

    pub(crate) fn sender(&self) -> Option<Peer> {
        self.sender.0.map(|(short, ep)| self.peer(short, ep))
    }

    pub(crate) fn sender_is(&mut self, from: Option<(u16, u8)>) {
        self.sender.0 = from;
    }

    pub(crate) fn accepted(&self, app: &impl Application, ep: u8, cluster: u16, request: Request, src: u16, src_ep: u8) -> bool {
        app.accepts(ep, cluster, request, self.peer(src, src_ep))
    }
}

#[cfg(not(feature = "sender-check"))]
impl<H: Hal> Core<H> {
    #[inline(always)]
    pub(crate) fn sender(&self) -> Option<Peer> {
        let Sender = self.sender;
        None
    }

    #[inline(always)]
    pub(crate) fn sender_is(&mut self, _from: Option<(u16, u8)>) {}

    #[inline(always)]
    pub(crate) fn accepted(&self, _app: &impl Application, _ep: u8, _cluster: u16, _request: Request, _src: u16, _src_ep: u8) -> bool {
        true
    }
}

#[cfg(test)]
mod tests;
