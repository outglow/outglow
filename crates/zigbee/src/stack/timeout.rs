use super::deadline::soonest;
use super::join::RESPONSE_WAIT_MS;
use super::Core;
use crate::hal::Hal;
use crate::nwk::{self, Header};
use crate::util::due;

const SUCCESS: u8 = 0x00;
const NO_CONFIGURATION: u8 = 0x00;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EndDeviceTimeout {
    Seconds10,
    Minutes2,
    Minutes4,
    Minutes8,
    Minutes16,
    Minutes32,
    Minutes64,
    Minutes128,
    Minutes256,
    Minutes512,
    Minutes1024,
    Minutes2048,
    Minutes4096,
    Minutes8192,
    Minutes16384,
}

impl EndDeviceTimeout {
    pub const DEFAULT: EndDeviceTimeout = EndDeviceTimeout::Minutes256;

    pub const fn ms(self) -> u32 {
        timeout_ms(self as u8)
    }
}

pub(crate) const fn timeout_ms(value: u8) -> u32 {
    match value {
        0 => 10_000,
        n => (1u32 << if n < 14 { n } else { 14 }) * 60_000,
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Timeout {
    pub(crate) wanted: EndDeviceTimeout,
    pub(crate) wait: Option<u32>,
    pub(crate) agreed: bool,
}

impl Timeout {
    pub(crate) const fn new() -> Timeout {
        Timeout { wanted: EndDeviceTimeout::DEFAULT, wait: None, agreed: false }
    }
}

impl<H: Hal> Core<H> {
    pub fn parent_information(&self) -> u8 {
        self.nib.parent_info
    }

    pub fn end_device_timeout(&self) -> Option<EndDeviceTimeout> {
        self.ed_timeout.agreed.then_some(self.ed_timeout.wanted)
    }

    pub fn set_end_device_timeout(&mut self, timeout: EndDeviceTimeout) {
        self.ed_timeout.wanted = timeout;
    }

    pub(crate) fn forget_parent_information(&mut self) {
        self.nib.parent_info = 0;
        self.ed_timeout.wait = None;
        self.ed_timeout.agreed = false;
    }

    pub(crate) fn ask_for_timeout(&mut self, now: u32) {
        if self.routes() {
            return;
        }
        let parent = self.nib.parent;
        let value = self.ed_timeout.wanted as u8;
        let h = self.new_header(nwk::FRAME_CMD, parent, 1);
        crate::fwlog!(self.hal, timeout_asked(value, parent));
        let status = self.transmit_nwk(parent, &h, &[nwk::CMD_TIMEOUT_REQUEST, value, NO_CONFIGURATION]);
        self.parent_link(&h, status);
        self.ed_timeout.wait = Some(now.wrapping_add(RESPONSE_WAIT_MS));
    }

    pub(crate) fn on_timeout_response(&mut self, h: &Header, mac_src: u16, p: &[u8]) {
        let (Some(_), Some(&status), Some(&info)) = (self.ed_timeout.wait, p.get(1), p.get(2)) else {
            return;
        };
        if mac_src != self.nib.parent || h.src != self.nib.parent {
            return;
        }
        crate::fwlog!(self.hal, timeout_answer(status, info, mac_src));
        self.ed_timeout.wait = None;
        self.ed_timeout.agreed = status == SUCCESS;
        self.nib.parent_info = if status == SUCCESS { info } else { 0 };
    }

    pub(crate) fn timeout_timers(&mut self, now: u32) {
        if self.ed_timeout.wait.is_some_and(|at| due(now, at)) {
            crate::fwlog!(self.hal, timeout_unanswered(self.nib.parent));
            self.forget_parent_information();
        }
    }

    pub(crate) fn timeout_deadline(&self, now: u32) -> Option<u32> {
        soonest(now, self.ed_timeout.wait)
    }
}

#[cfg(test)]
mod tests;
