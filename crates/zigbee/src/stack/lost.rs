use super::deadline::soonest;
use super::{Core, State};
use crate::hal::{Hal, TxStatus};
use crate::util::{due, elapsed};

pub(crate) const PARENT_RETRIES: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Seek {
    Lapsed,
    Lost,
    Left,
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
        }));
        self.state = State::Rejoin;
        self.timer = now;
        self.forget_parent_information();
        self.bdb.rejoin_begins();
        if how != Seek::Lapsed {
            self.rejoin_scan(now);
        }
    }

    fn lost_now(&self) -> bool {
        !self.routes() && self.ed_timeout.failures >= PARENT_RETRIES && self.rejoin_wait.is_none() && self.searching.is_none()
    }

    pub(crate) fn lost_timers(&mut self, now: u32) -> bool {
        if !self.lost_now() {
            return false;
        }
        crate::fwlog!(self.hal, parent_lost(self.ed_timeout.failures, self.nib.parent));
        self.lose_parent(now, Seek::Lost);
        true
    }

    pub(crate) fn lost_deadline(&self, now: u32) -> Option<u32> {
        soonest(now, self.lost_now().then_some(now))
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
