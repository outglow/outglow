use super::deadline::soonest;
use super::join::REJOIN_WAIT_MS;
use super::{Core, State};
use crate::hal::{Hal, TxStatus};
use crate::nwk::Header;
use crate::util::{due, elapsed};

pub(crate) const PARENT_RETRIES: u8 = 3;
pub(crate) const STALE_KEY_FRAMES: u8 = 2;
pub(crate) const UNANSWERED_MAX: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Seek {
    Lapsed,
    Lost,
    Left,
    Gone,
    Conflict,
    Stale,
}

impl<H: Hal> Core<H> {
    pub fn parent_address(&self) -> u16 {
        self.nib.parent
    }

    pub(crate) fn parent_failed(&mut self) {
        self.ed_timeout.failures = self.ed_timeout.failures.saturating_add(1);
    }

    pub(crate) fn parent_acked(&mut self, status: TxStatus) {
        if matches!(status, TxStatus::Acked { .. }) {
            self.ed_timeout.failures = 0;
        }
    }

    pub(crate) fn parent_polled(&mut self, status: TxStatus) {
        if self.state != State::Up {
            return;
        }
        self.parent_acked(status);
        if status == TxStatus::NoAck {
            self.parent_failed();
        }
    }

    pub(crate) fn lose_parent(&mut self, now: u32, how: Seek) {
        crate::fwlog!(self.hal, state(self.state, State::Rejoin, match how {
            Seek::Lapsed => crate::fwlog::why::PARENT_LAPSED,
            Seek::Lost => crate::fwlog::why::PARENT_LOST,
            Seek::Left => crate::fwlog::why::LEFT_TO_REJOIN,
            Seek::Gone => crate::fwlog::why::PARENT_LEFT,
            Seek::Conflict => crate::fwlog::why::ADDRESS_CONFLICT,
            Seek::Stale => crate::fwlog::why::KEY_STALE,
        }));
        self.state = State::Rejoin;
        self.timer = now;
        self.forget_parent_information();
        self.bdb.rejoin_begins();
        match how {
            Seek::Lapsed | Seek::Stale => {}
            Seek::Conflict => self.await_new_address(now),
            Seek::Lost | Seek::Left | Seek::Gone => self.rejoin_scan(now),
        }
    }

    fn await_new_address(&mut self, now: u32) {
        self.rejoin_wait = Some((true, now.wrapping_add(REJOIN_WAIT_MS), self.nib.parent, self.nib.depth.saturating_sub(1)));
        self.expect_answer(now);
    }

    pub(crate) fn obeys_leave_from(&self, mac_src: u16) -> bool {
        self.routes() || mac_src == self.nib.parent
    }

    pub(crate) fn leave_after(&mut self, router_ms: u32, rejoin: bool) {
        let now = self.hal.now_ms();
        let wait = if self.routes() { router_ms } else { 0 };
        self.leave_at = Some(now.wrapping_add(wait));
        self.leave_rejoin = rejoin;
    }

    pub(crate) fn parent_leaves(&mut self, h: &Header, mac_src: u16) {
        if !self.routes() && h.src == self.nib.parent && mac_src == h.src {
            let now = self.hal.now_ms();
            self.lose_parent(now, Seek::Gone);
        }
    }

    fn lost_now(&self) -> bool {
        !self.routes() && self.ed_timeout.failures >= PARENT_RETRIES && self.rejoin_wait.is_none() && self.searching.is_none()
    }

    pub(crate) fn lost_timers(&mut self, now: u32) -> bool {
        if self.lost_now() {
            crate::fwlog!(self.hal, parent_lost(self.ed_timeout.failures, self.nib.parent));
            self.lose_parent(now, Seek::Lost);
            return true;
        }
        if !self.stale_key_due(now).is_some_and(|at| due(now, at)) {
            return false;
        }
        if self.unknown_key_frames >= STALE_KEY_FRAMES {
            self.bdb.key_session_begins(now);
        }
        self.unknown_key_frames = 0;
        self.forget_unanswered();
        self.lose_parent(now, Seek::Stale);
        true
    }

    pub(crate) fn lost_deadline(&self, now: u32) -> Option<u32> {
        soonest(now, self.lost_now().then_some(now).into_iter().chain(self.stale_key_due(now)))
    }

    pub(crate) fn key_unknown(&mut self, seq: u8, mac_src: u16) {
        let newer = seq.wrapping_sub(self.nib.key_seq) as i8 > 0;
        if self.routes() || (newer && mac_src == self.nib.parent && self.stale_key_counts()) {
            self.unknown_key_frames = self.unknown_key_frames.saturating_add(1);
        }
    }

    fn stale_key_due(&self, now: u32) -> Option<u32> {
        if self.routes() || self.rejoin_wait.is_some() || self.searching.is_some() {
            return None;
        }
        let newer_key = (self.unknown_key_frames >= STALE_KEY_FRAMES).then(|| self.bdb.key_session_due(now));
        let unanswered = (self.client_unanswered() >= UNANSWERED_MAX).then_some(now);
        soonest(now, newer_key.into_iter().chain(unanswered))
    }

    pub(crate) fn rejoining(&self) -> bool {
        self.bdb.rejoining.is_some() && matches!(self.state, State::Rejoin | State::Scan)
    }

    pub(crate) fn wants_to_send(&mut self) {
        let (Some(r), State::Rejoin, None) = (self.bdb.rejoining, self.state, self.rejoin_wait) else {
            return;
        };
        let now = self.hal.now_ms();
        let ended = self.timer.wrapping_sub(r.interval / 2);
        if !due(now, self.timer) && elapsed(now, ended) >= self.bdb.config.rejoin_interval_ms {
            self.timer = now;
        }
    }
}

#[cfg(test)]
mod tests;
