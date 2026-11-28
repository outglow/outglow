use super::Core;
use crate::hal::{Hal, NvItem};
use crate::util::Long;

#[allow(dead_code)]
pub(crate) mod k {
    pub const PERSISTENT_WRITES: usize = 0;
    pub const MAC_RX_BCAST: usize = 1;
    pub const MAC_TX_BCAST: usize = 2;
    pub const MAC_RX_UCAST: usize = 3;
    pub const MAC_TX_UCAST: usize = 4;
    pub const MAC_TX_UCAST_RETRY: usize = 5;
    pub const MAC_TX_UCAST_FAIL: usize = 6;
    pub const APS_RX_BCAST: usize = 7;
    pub const APS_TX_BCAST: usize = 8;
    pub const APS_RX_UCAST: usize = 9;
    pub const APS_TX_UCAST_SUCCESS: usize = 10;
    pub const APS_TX_UCAST_RETRY: usize = 11;
    pub const APS_TX_UCAST_FAIL: usize = 12;
    pub const ROUTE_DISC_INITIATED: usize = 13;
    pub const NEIGHBOR_ADDED: usize = 14;
    pub const NEIGHBOR_REMOVED: usize = 15;
    pub const NEIGHBOR_STALE: usize = 16;
    pub const JOIN_INDICATION: usize = 17;
    pub const CHILD_MOVED: usize = 18;
    pub const NWK_FC_FAILURE: usize = 19;
    pub const APS_FC_FAILURE: usize = 20;
    pub const APS_UNAUTHORIZED_KEY: usize = 21;
    pub const NWK_DECRYPT_FAILURES: usize = 22;
    pub const APS_DECRYPT_FAILURES: usize = 23;
    pub const BUFFER_ALLOCATE_FAILURES: usize = 24;
    pub const RELAYED_UCAST: usize = 25;
    pub const PHY_TO_MAC_QUEUE_LIMIT: usize = 26;
    pub const PACKET_VALIDATE_DROPS: usize = 27;
    pub const APS_MAC_RETRIES: usize = 28;
    pub const APS_SENT: usize = 29;
    pub const RELAY_DROP_QUEUE_FULL: usize = 30;
    pub const RELAY_DROP_NO_ROUTE: usize = 31;
    pub const RELAY_DROP_MAC_FAIL: usize = 32;
    pub const RELAY_DROP_DUPLICATE: usize = 33;
    pub const NWK_STATUS_SENT: usize = 34;
    pub const BCAST_DROP_TABLE_FULL: usize = 35;
    pub const BCAST_QUEUE_FULL: usize = 36;
    pub const CCA_BUSY: usize = 37;
    pub const CHANNEL_ACCESS_FAILURES: usize = 38;
    pub const RX_QUEUE_PEAK: usize = 39;
    pub const INDIRECT_PEAK: usize = 40;
    pub const INDIRECT_DROPPED: usize = 41;
    pub const INDIRECT_EXPIRED: usize = 42;
    pub const APP_FIRST: usize = 43;
    pub const APP_SECOND: usize = 44;
    pub const FLASH_ERASES: usize = 45;
    pub const COUNT: usize = 46;
}

pub(crate) const SNAPSHOT_MS: u32 = 3_600_000;
pub(crate) const SNAPSHOT_LEN: usize = 0;
pub(crate) const EVENTS_LEN: usize = 0;
pub(crate) const COUNTERS: usize = 0;
pub(crate) use super::limits::EVENTS;
pub(crate) const NEIGHBORS_PER_PAGE: usize = 4;
pub(crate) const SERVED: bool = false;
pub(crate) const CMD_CLEAR: u8 = 0x00;
pub(crate) const T_U32: u8 = 0x23;
pub(crate) const T_OCTETS: u8 = 0x41;

pub mod ev {
    pub const START: u8 = 1;
    pub const UP: u8 = 2;
    pub const REJOIN: u8 = 3;
    pub const LEFT: u8 = 4;
    pub const NEIGHBOR_ADDED: u8 = 5;
    pub const NEIGHBOR_STALE: u8 = 6;
    pub const NEIGHBOR_REMOVED: u8 = 7;
    pub const ROUTE_DISCOVERY: u8 = 8;
    pub const STATUS_RX: u8 = 9;
    pub const STATUS_TX: u8 = 10;
    pub const KEY_SWITCH: u8 = 11;
    pub const CHANNEL: u8 = 12;
    pub const PAN: u8 = 13;
    pub const CONFLICT: u8 = 14;
    pub const TX_FAIL: u8 = 18;
    pub const IDENTIFY: u8 = 19;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Src {}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Attr {}

impl Attr {
    pub(crate) fn ty(self) -> u8 {
        match self {}
    }

    pub(crate) fn number(self) -> Option<(u8, Src)> {
        match self {}
    }
}

pub(crate) fn attribute(_manufacturer: bool, _id: u16) -> Option<Attr> {
    None
}

pub(crate) fn attributes(_manufacturer: bool) -> &'static [(u16, Attr)] {
    &[]
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Event {}

#[derive(Debug)]
pub(crate) struct Diag {
    pub(crate) started: u32,
    pub(crate) snapshot_at: u32,
    pub(crate) last_attempts: u8,
}

impl Diag {
    pub(crate) const fn new(now: u32) -> Diag {
        Diag { started: now, snapshot_at: 0, last_attempts: 0 }
    }

    #[inline(always)]
    pub(crate) fn rssi_add(&mut self, _rssi: i8) {}

    #[cfg(feature = "router")]
    #[inline(always)]
    pub(crate) fn event(&mut self, _now: u32, _kind: u8, _a: u16, _b: u16) {}

    #[inline(always)]
    pub(crate) fn add(&mut self, _i: usize) {}

    #[inline(always)]
    pub(crate) fn add_n(&mut self, _i: usize, _v: u32) {}

    #[cfg(feature = "parent")]
    #[inline(always)]
    pub(crate) fn peak(&mut self, _i: usize, _v: u32) {}

    #[inline(always)]
    pub(crate) fn status_sent(&mut self, _status: u8) {}

    #[inline(always)]
    pub(crate) fn status_received(&mut self, _status: u8) {}

    pub(crate) fn uptime_s(&self, now: u32) -> u32 {
        now.wrapping_sub(self.started) / 1000
    }

    pub(crate) fn relays_lost(&self) -> u32 {
        0
    }

    pub(crate) fn average_retries_x100(&self) -> u32 {
        0
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn store_with_diagnostics(&mut self, item: NvItem, data: &[u8]) -> bool {
        self.nv_put(item, data)
    }

    pub(crate) fn store_counters_at_boot(&mut self, counters: &[u8]) -> bool {
        self.nv_put(NvItem::Counters, counters)
    }

    pub(crate) fn diag_thaw(&mut self) {}

    pub(crate) fn diag_started(&mut self) {}

    pub(crate) fn store_diagnostics(&mut self) {}

    pub(crate) fn nv_written(&mut self) {}

    pub(crate) fn log_event(&mut self, kind: u8, a: u16, b: u16) {
        let _ = (kind, a, b); crate::fwlog!(self.hal, diag(kind, a, b));
    }

    pub(crate) fn diag_noise(&mut self, _now: u32) {}

    pub(crate) fn diag_timers(&mut self, _now: u32) {}

    #[cfg(feature = "ota-client")]
    pub(crate) fn diag_retain_now(&mut self) {}

    pub(crate) fn diag_keep(&mut self) {}

    pub(crate) fn diag_clear(&mut self) {}

    pub(crate) fn diag_attribute(&mut self, attr: Attr, _out: &mut Long) {
        match attr {}
    }

    pub(crate) fn diag_value(&mut self, src: Src) -> u32 {
        match src {}
    }

    pub fn uptime_s(&mut self) -> u32 {
        let now = self.hal.now_ms();
        self.diag.uptime_s(now)
    }

    pub(crate) fn diag_fresh(&mut self, _now: u32) {}

    pub(crate) fn diag_deadline(&self, _now: u32) -> Option<u32> {
        None
    }
}
