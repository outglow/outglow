use super::deadline::soonest;
use super::join::RESPONSE_WAIT_MS;
use super::lost::Seek;
use super::Core;
use crate::hal::{Hal, TxStatus};
use crate::mac::Addr;
use crate::nwk::{self, Header};
use crate::util::due;

const SUCCESS: u8 = 0x00;
const NO_CONFIGURATION: u8 = 0x00;
pub const KEEPALIVE_POLL: u8 = 0x01;
pub const KEEPALIVE_TIMEOUT_REQUEST: u8 = 0x02;
#[doc = include_str!("../../docs/keepalives-per-timeout.md")]
pub const KEEPALIVES_PER_TIMEOUT: u32 = 3;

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

    pub(crate) fn of(value: u8) -> Option<EndDeviceTimeout> {
        use EndDeviceTimeout::*;
        [Seconds10, Minutes2, Minutes4, Minutes8, Minutes16, Minutes32, Minutes64, Minutes128, Minutes256, Minutes512, Minutes1024, Minutes2048, Minutes4096, Minutes8192, Minutes16384].get(value as usize).copied()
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
    pub(crate) agreed: Option<EndDeviceTimeout>,
    pub(crate) keepalive: bool,
    pub(crate) keepalive_at: Option<u32>,
    pub(crate) kept_until: Option<u32>,
    pub(crate) lapsed: bool,
    pub(crate) failures: u8,
}

impl Timeout {
    pub(crate) const fn new() -> Timeout {
        Timeout { wanted: EndDeviceTimeout::DEFAULT, wait: None, agreed: None, keepalive: false, keepalive_at: None, kept_until: None, lapsed: false, failures: 0 }
    }
}

pub(crate) const fn keepalive_ms(timeout: EndDeviceTimeout) -> u32 {
    timeout.ms() / KEEPALIVES_PER_TIMEOUT
}

impl<H: Hal> Core<H> {
    pub fn parent_information(&self) -> u8 {
        self.nib.parent_info
    }

    pub fn end_device_timeout(&self) -> Option<EndDeviceTimeout> {
        self.ed_timeout.agreed
    }

    pub fn set_end_device_timeout(&mut self, timeout: EndDeviceTimeout) {
        self.ed_timeout.wanted = timeout;
    }

    pub fn parent_link_failures(&self) -> u8 {
        self.ed_timeout.failures
    }

    pub fn parent_may_have_forgotten(&self) -> bool {
        self.ed_timeout.lapsed
    }

    pub(crate) fn forget_parent_information(&mut self) {
        self.nib.parent_info = 0;
        self.ed_timeout.wait = None;
        self.ed_timeout.agreed = None;
        self.ed_timeout.keepalive = false;
        self.ed_timeout.keepalive_at = None;
        self.ed_timeout.kept_until = None;
    }

    pub(crate) fn leave_parent(&mut self) {
        self.forget_parent_information();
        (self.ed_timeout.lapsed, self.ed_timeout.failures) = (false, 0);
    }

    pub(crate) fn parent_regained(&mut self) {
        self.ed_timeout.lapsed = false;
    }

    pub(crate) fn ask_for_timeout(&mut self, now: u32) {
        if self.routes() {
            return;
        }
        self.ed_timeout.lapsed = false;
        self.ed_timeout.failures = 0;
        self.request_timeout(now, false);
    }

    fn request_timeout(&mut self, now: u32, keepalive: bool) -> TxStatus {
        let parent = self.nib.parent;
        let value = self.ed_timeout.wanted as u8;
        let h = self.new_header(nwk::FRAME_CMD, parent, 1);
        crate::fwlog!(self.hal, timeout_asked(value, parent));
        let status = self.transmit_nwk(parent, &h, &[nwk::CMD_TIMEOUT_REQUEST, value, NO_CONFIGURATION]);
        self.parent_link(&h, status);
        self.ed_timeout.wait = Some(now.wrapping_add(RESPONSE_WAIT_MS));
        self.ed_timeout.keepalive = keepalive;
        self.expect_answer(now);
        status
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
        let now = self.hal.now_ms();
        if core::mem::take(&mut self.ed_timeout.keepalive) {
            match status {
                SUCCESS => {
                    self.ed_timeout.agreed = Some(self.ed_timeout.wanted);
                    self.nib.parent_info = info;
                    self.parent_kept(now);
                    self.store_end_device();
                }
                _ => self.keepalive_failed(),
            }
            return;
        }
        self.ed_timeout.agreed = (status == SUCCESS).then_some(self.ed_timeout.wanted);
        self.nib.parent_info = if status == SUCCESS { info } else { 0 };
        if status == SUCCESS {
            self.parent_kept(now);
            self.keepalive_after(now);
        }
        self.store_end_device();
    }

    pub(crate) fn arm_keepalive_now(&mut self, now: u32) {
        if !self.routes() {
            self.ed_timeout.keepalive_at = Some(now);
        }
    }

    fn keepalive_after(&mut self, now: u32) {
        let period = self.ed_timeout.agreed.map(keepalive_ms);
        self.ed_timeout.keepalive_at = period.filter(|_| self.nib.parent_info & (KEEPALIVE_POLL | KEEPALIVE_TIMEOUT_REQUEST) != 0).map(|ms| now.wrapping_add(ms));
    }

    fn parent_kept(&mut self, now: u32) {
        self.ed_timeout.kept_until = self.ed_timeout.agreed.map(|t| now.wrapping_add(t.ms()));
        self.ed_timeout.lapsed = false;
        self.ed_timeout.failures = 0;
    }

    fn keepalive_failed(&mut self) {
        self.parent_failed();
        crate::fwlog!(self.hal, keepalive_failed(self.ed_timeout.failures, self.nib.parent));
    }

    pub(crate) fn keep_alive(&mut self, now: u32) {
        self.keepalive_after(now);
        match (self.nib.parent_info & KEEPALIVE_POLL, self.nib.parent_info & KEEPALIVE_TIMEOUT_REQUEST) {
            (KEEPALIVE_POLL, _) => {
                crate::fwlog!(self.hal, keepalive(KEEPALIVE_POLL, self.nib.parent));
                match self.poll_parent(Addr::Short(self.nib.short)) {
                    TxStatus::NoAck => {
                        crate::fwlog!(self.hal, keepalive_failed(self.ed_timeout.failures, self.nib.parent));
                    }
                    TxStatus::ChannelBusy => {}
                    TxStatus::Sent | TxStatus::Acked { .. } => self.parent_kept(now),
                }
            }
            (_, KEEPALIVE_TIMEOUT_REQUEST) => {
                crate::fwlog!(self.hal, keepalive(KEEPALIVE_TIMEOUT_REQUEST, self.nib.parent));
                let status = self.request_timeout(now, true);
                if !status.delivered() {
                    self.ed_timeout.wait = None;
                    self.ed_timeout.keepalive = false;
                }
                if status == TxStatus::NoAck {
                    crate::fwlog!(self.hal, keepalive_failed(self.ed_timeout.failures, self.nib.parent));
                }
            }
            _ => {}
        }
    }

    pub(crate) fn waits_for_a_rejoin(&mut self) -> bool {
        if self.rejoining() {
            self.wants_to_send();
            return true;
        }
        if !self.ed_timeout.lapsed {
            return false;
        }
        if self.rejoin_wait.is_none() && self.searching.is_none() {
            let now = self.hal.now_ms();
            self.lose_parent(now, Seek::Lapsed);
        }
        true
    }

    pub(crate) fn timeout_timers(&mut self, now: u32) {
        if self.ed_timeout.wait.is_some_and(|at| due(now, at)) {
            if core::mem::take(&mut self.ed_timeout.keepalive) {
                self.ed_timeout.wait = None;
                self.keepalive_failed();
            } else {
                crate::fwlog!(self.hal, timeout_unanswered(self.nib.parent));
                self.forget_parent_information();
            }
        }
        if self.ed_timeout.kept_until.is_some_and(|at| due(now, at)) {
            crate::fwlog!(self.hal, parent_lapsed(self.nib.parent));
            self.ed_timeout.kept_until = None;
            self.ed_timeout.lapsed = true;
        }
        if self.ed_timeout.keepalive_at.is_some_and(|at| due(now, at)) {
            self.keep_alive(now);
        }
    }

    pub(crate) fn timeout_deadline(&self, now: u32) -> Option<u32> {
        let t = &self.ed_timeout;
        soonest(now, [t.wait, t.kept_until, t.keepalive_at].into_iter().flatten())
    }
}

#[cfg(test)]
mod tests;
