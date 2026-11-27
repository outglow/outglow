use super::Core;
use crate::hal::Hal;
use crate::mac::Addr;
use crate::nwk::Header;
use crate::util::Buf;

#[derive(Debug, Clone, Copy)]
pub(crate) enum Child {}

impl Child {
    pub(crate) fn sleepy(&self) -> bool {
        match *self {}
    }

    pub(crate) fn ext(&self) -> u64 {
        match *self {}
    }

    pub(crate) fn short(&self) -> u16 {
        match *self {}
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Indirect {}

#[derive(Debug)]
pub(crate) struct Parent {
    unpublished: bool,
}

impl Parent {
    #[inline(always)]
    pub(crate) fn new() -> Self {
        Parent { unpublished: false }
    }

    pub(crate) fn reset(&mut self) {}
}

impl<H: Hal> Core<H> {
    pub fn child_count(&self) -> usize {
        0
    }

    pub fn allows_children(&self) -> bool {
        true
    }

    pub(crate) fn set_allow_children(&mut self, _allow: bool) {}

    pub(crate) fn children_unpublished(&self) -> bool {
        self.parent.unpublished
    }

    pub(crate) fn children_to_publish(&mut self) {
        self.parent.unpublished = true;
    }

    pub(crate) fn children_published(&mut self) -> bool {
        core::mem::take(&mut self.parent.unpublished)
    }

    pub(crate) fn permit_join_until(&mut self, _until: Option<u32>) {}

    pub(crate) fn child_sleepy(&self, _short: u16) -> bool {
        false
    }

    #[cfg(feature = "router")]
    pub(crate) fn child_joined(&self, _short: u16) -> bool {
        false
    }

    pub(crate) fn child_ext(&self, _short: u16) -> Option<u64> {
        None
    }

    #[cfg(feature = "router")]
    pub(crate) fn end_device_ext(&self, _short: u16) -> Option<u64> {
        None
    }

    #[cfg(feature = "router")]
    pub(crate) fn router_child(&self, _short: u16) -> Option<usize> {
        None
    }

    pub(crate) fn child_frame_counter(&self, _ext: u64) -> Option<(u8, u32)> {
        None
    }

    pub(crate) fn child_heard(&mut self, _ext: u64, _counter: u32, _key_seq: u8, _lqi: u8) -> Option<u8> {
        Some(0)
    }

    pub(crate) fn children_forget_counters(&mut self, _seq: u8) {}

    pub(crate) fn child_announced(&mut self, _short: u16, _ext: u64) {}

    pub(crate) fn parent_annce_resume(&mut self, _now: u32) {}

    pub(crate) fn parent_annce_timer(&mut self, _now: u32) {}

    pub(crate) fn child_address_conflict(&mut self, _i: usize, _short: u16) {}

    pub(crate) fn on_orphan(&mut self, _ext: u64) {}

    pub(crate) fn end_devices(&self) -> impl Iterator<Item = &Child> {
        core::iter::empty()
    }

    pub(crate) fn child_alive(&self, _i: usize) -> bool {
        false
    }

    pub(crate) fn load_children(&mut self, _now: u32) {
        self.parent.unpublished = true;
    }

    pub(crate) fn permit_open(&mut self) -> bool {
        false
    }

    pub(crate) fn child_index(&self, _short: u16) -> Option<usize> {
        None
    }

    pub(crate) fn child_by_ext(&self, _ext: u64) -> Option<usize> {
        None
    }

    pub(crate) fn end_device_child(&self, _short: u16) -> Option<usize> {
        None
    }

    pub(crate) fn has_child_room(&self) -> bool {
        false
    }

    pub(crate) fn has_end_device_room(&self) -> bool {
        false
    }

    pub(crate) fn rejoin_request_sound(&self, _h: &Header, _mac_src: u16, _mac_unicast: bool) -> bool {
        false
    }

    pub(crate) fn on_association_request(&mut self, _ext: u64, _capability: u8) {}

    pub(crate) fn on_data_request(&mut self, _src: Addr) {}

    pub(crate) fn tell_to_rejoin(&mut self, _short: u16, _polling: bool) {}

    pub(crate) fn on_tunnel(&mut self, _ext: u64, _inner: &[u8]) {}

    pub(crate) fn on_rejoin_request(&mut self, _h: &Header, _mac_src: u16, _p: &[u8], _secured: bool) {}

    pub(crate) fn on_timeout_request(&mut self, _h: &Header, _p: &[u8]) {}

    pub(crate) fn child_left(&mut self, _i: usize) {}

    pub(crate) fn remove_child(&mut self, _i: usize) {}

    pub(crate) fn on_remove_device(&mut self, _ext: u64) {}

    pub(crate) fn dismiss_child(&mut self, _i: usize, _options: u8) {}

    #[cfg(feature = "router")]
    pub(crate) fn broadcast_to_sleepy(&mut self, _h: &Header, _payload: &[u8]) {}

    pub(crate) fn hold_for_child(&mut self, _short: u16, _frame: &Buf) {}

    pub(crate) fn key_timer(&mut self, _now: u32) {}

    pub(crate) fn publish_children(&mut self) {}

    pub(crate) fn parent_timers(&mut self, _now: u32) {}

    pub(crate) fn parent_deadline(&self, _now: u32) -> Option<u32> {
        None
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #[cfg(feature = "router")]
    pub(crate) const TIMERS: [(&str, crate::stack::deadline::tests::Set); 0] = [];
}
