use super::{Core, Endpoint};
use crate::hal::Hal;
use crate::mac::Addr;

pub(crate) const GP_ENDPOINT: u8 = 242;
pub(crate) const PROFILE_GP: u16 = 0xA1E0;
pub(crate) const CLUSTER_GP: u16 = 0x0021;
pub(crate) const GP_DESCRIPTOR: Option<Endpoint> = None;
pub(crate) use super::limits::PROXIES;

const NO_IEEE: u64 = 0xFFFF_FFFF_FFFF_FFFF;

#[derive(Debug, Clone, Copy)]
pub(crate) enum ProxyEntry {}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Queued {}

#[derive(Debug)]
pub(crate) struct Gp;

impl Gp {
    #[inline(always)]
    pub(crate) fn new() -> Self {
        Gp
    }

    pub(crate) fn reset(&mut self) {}
}

impl<H: Hal> Core<H> {
    pub(crate) fn on_gpdf(&mut self, _mac_seq: u8, _mac_src: Addr, _p: &[u8], _lqi: u8, _end_us: u32) -> Option<()> {
        None
    }

    pub(crate) fn on_gp(&mut self, _src: u16, _src_ep: u8, _p: &[u8], _unicast: bool) -> Option<()> {
        None
    }

    pub(crate) fn gp_timers(&mut self, _now: u32) {}

    pub(crate) fn gp_device_announced(&mut self, short: u16, ext: u64) {
        if ext == NO_IEEE && short == self.nib.short {
            self.address_conflict(short);
        }
    }

    pub(crate) fn load_proxies(&mut self) {}

    pub(crate) fn gp_deadline(&self, _now: u32) -> Option<u32> {
        None
    }
}

