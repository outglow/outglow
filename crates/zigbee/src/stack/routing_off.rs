use super::zdo::NOT_SUPPORTED;
use super::{Application, Core};
use crate::hal::Hal;
use crate::nwk::Header;
use crate::util::Buf;

#[derive(Debug, Clone, Copy)]
pub(crate) enum Route {}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Discovery {}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Held {}

#[derive(Debug)]
pub(crate) struct Routing;

impl Routing {
    #[inline(always)]
    pub(crate) fn new(_now: u32) -> Self {
        Routing
    }

    pub(crate) fn reset(&mut self) {}
}

impl<H: Hal> Core<H> {
    pub(super) fn routing_start(&mut self, _now: u32, _first_link_status_ms: u32) {}

    pub(super) fn routing_timers(&mut self, _now: u32) {}

    pub(super) fn routing_queues(&mut self, _now: u32) {}

    pub(super) fn routing_deadline(&self, _now: u32) -> Option<u32> {
        None
    }

    pub(super) fn route_out(&mut self, _h: &Header, _payload: &[u8]) {}

    pub(super) fn broadcast_out(&mut self, _h: &Header, _payload: &[u8], _now: u32) {}

    pub(super) fn routed_broadcast(&mut self, _app: &mut impl Application, _h: &Header, _mac_src: u16, _payload: &[u8], _now: u32) {}

    pub(super) fn relay(&mut self, _h: Header, _mac_src: u16, _payload: &[u8]) {}

    pub(super) fn relay_heard(&mut self, _src: u16, _seq: u8, _mac_src: u16) {}

    pub(super) fn source_routed_by(&mut self, _src: u16) {}

    pub(super) fn on_route_request(&mut self, _h: &Header, _mac_src: u16, _lqi: u8, _payload: &[u8], _now: u32) {}

    pub(super) fn on_route_reply(&mut self, _h: &Header, _mac_src: u16, _payload: &[u8]) {}

    pub(super) fn on_link_status(&mut self, _src: u16, _p: &[u8]) {}

    pub(super) fn route_drop(&mut self, _dst: u16) {}

    pub(super) fn drop_routes_via(&mut self, _next: u16) {}

    pub(super) fn route_forget(&mut self, _short: u16) {}

    pub(super) fn route_record_before(&mut self, _dst: u16) {}

    pub(super) fn route_index(&self, _dst: u16) -> Option<usize> {
        None
    }

    pub(super) fn routes_through(&self, _short: u16) -> bool {
        false
    }

    pub(super) fn next_hop(&self, _dst: u16) -> Option<u16> {
        Some(self.nib.parent)
    }

    #[cfg(feature = "diagnostics")]
    pub(super) fn route_to(&self, _dst: u16) -> Option<(u16, bool)> {
        None
    }

    #[cfg(feature = "diagnostics")]
    pub(super) fn routes_in_use(&self) -> usize {
        0
    }

    pub(super) fn mgmt_rtg(&self, _start: usize, rsp: &mut Buf) {
        rsp.u8(NOT_SUPPORTED);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::Core;
    use crate::hal::Hal;

    pub(crate) const TIMERS: [(&str, crate::stack::deadline::tests::Set); 0] = [];

    pub(crate) fn link_status_at<H: Hal>(_s: &mut Core<H>, _at: u32) {}

    pub(crate) fn age_at<H: Hal>(_s: &mut Core<H>, _at: u32) {}
}
