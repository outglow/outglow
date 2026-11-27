use super::app::{AttrInfo, Cx, DiagCounter};
use super::diag::T_U32;
use super::LightApp;
use crate::hal::Hal;

pub mod ble_ev {
    pub const CONNECT: u8 = 15;
    pub const DISCONNECT: u8 = 16;
    pub const LOST: u8 = 17;
}

#[doc = include_str!("../../docs/ble-counters.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BleCounters {
    pub lends: u32,
    pub ms: u32,
    pub lend_max_us: u32,
    pub connections: u32,
    pub disconnects: u32,
    pub links_lost: u32,
    pub events: u32,
    pub events_skipped: u32,
}

const ATTRIBUTES: [(u16, fn(&BleCounters) -> u32); 6] = [
    (0x5041, |c| c.lend_max_us),
    (0x5048, |c| c.connections),
    (0x5049, |c| c.disconnects),
    (0x504A, |c| c.links_lost),
    (0x504B, |c| c.events),
    (0x504C, |c| c.events_skipped),
];

pub(crate) fn attributes(each: &mut dyn FnMut(u16, AttrInfo)) {
    for (id, _) in ATTRIBUTES {
        each(id, AttrInfo { ty: T_U32, writable: false, reportable: true });
    }
}

impl LightApp {
    pub(crate) fn ble_value(&self, id: u16) -> Option<u32> {
        ATTRIBUTES.iter().find(|a| a.0 == id).map(|a| a.1(&self.ble_counters))
    }

    pub(crate) fn ble_counted<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: BleCounters) {
        let was = core::mem::replace(&mut self.ble_counters, c);
        cx.count(DiagCounter::First, c.lends.wrapping_sub(was.lends));
        cx.count(DiagCounter::Second, c.ms.wrapping_sub(was.ms));
        if c.connections != was.connections {
            cx.event(ble_ev::CONNECT, c.connections as u16, 0);
        }
        if c.links_lost != was.links_lost {
            cx.event(ble_ev::LOST, c.links_lost as u16, 0);
        } else if c.disconnects != was.disconnects {
            cx.event(ble_ev::DISCONNECT, c.disconnects as u16, 0);
        }
    }

    pub(crate) fn ble_share_x10<H: Hal>(&self, cx: &mut Cx<'_, H>) -> u32 {
        let up = cx.uptime_s().max(1);
        (self.ble_counters.ms as u64 / up as u64).min(1000) as u32
    }
}
