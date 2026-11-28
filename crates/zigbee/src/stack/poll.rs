use super::Core;
#[cfg(feature = "sleepy")]
use super::deadline::soonest;
#[cfg(feature = "sleepy")]
use super::ota::OtaState;
#[cfg(feature = "sleepy")]
use super::timeout::KEEPALIVE_POLL;
#[cfg(feature = "sleepy")]
use super::State;
use crate::hal::{Hal, TxStatus};
use crate::mac::{self, Addr};
#[cfg(feature = "sleepy")]
use crate::mac::Role;
#[cfg(feature = "sleepy")]
use crate::util::due;

#[cfg(feature = "sleepy")]
pub(crate) const WINDOW_MS: u32 = 50;
#[cfg(feature = "sleepy")]
pub(crate) const ANSWER_POLL_MS: u32 = 100;
#[cfg(feature = "sleepy")]
pub(crate) const ANSWER_POLL_MAX_MS: u32 = 3_000;
#[cfg(feature = "sleepy")]
const PERSISTENCE_MS: u32 = 7_680;
#[cfg(feature = "sleepy")]
const _: () = assert!(
    ANSWER_POLL_MAX_MS <= 3_000 && ANSWER_POLL_MAX_MS < PERSISTENCE_MS && super::bdb::TC_LINK_KEY_EXCHANGE_TIMEOUT_MS < PERSISTENCE_MS,
    "BDB 6.8: while it waits for an answer a sleepy device polls at least every 3 s, so an answer of the Trust Center is fetched before its parent drops it after nwkTransactionPersistenceTime, within one try of bdbcTCLinkKeyExchangeTimeout"
);

#[cfg(feature = "sleepy")]
const _: () = assert!(
    super::PollRate::DEFAULT.short_ms + ANSWER_POLL_MS < super::aps::ACK_WAIT_MS,
    "a sleeping end device waiting for a block or an acknowledgement polls before its sender sends again"
);

#[cfg(feature = "sleepy")]
#[derive(Debug, Clone, Copy)]
pub(crate) struct Poll {
    pub(crate) last: u32,
    soon: Option<u32>,
    window: Option<u32>,
    missed: u16,
    stale_key: bool,
}

#[cfg(not(feature = "sleepy"))]
#[derive(Debug, Clone, Copy)]
pub(crate) struct Poll;

#[cfg(not(feature = "sleepy"))]
const _: () = assert!(core::mem::size_of::<Poll>() == 0, "without the sleepy feature the receive window and the rates of polling take no octet");

impl<H: Hal> Core<H> {
    pub(crate) fn poll_parent(&mut self, src: Addr) -> TxStatus {
        self.listen_for_poll();
        let status = self.data_request(src);
        self.polled(status);
        self.parent_polled(status);
        status
    }
}

#[cfg(feature = "sleepy")]
impl Poll {
    pub(crate) const fn new(now: u32) -> Poll {
        Poll { last: now, soon: None, window: None, missed: 0, stale_key: false }
    }
}

#[cfg(feature = "sleepy")]
impl<H: Hal> Core<H> {
    pub fn missed_frames(&self) -> u16 {
        self.poll.missed
    }

    fn sleeps(&self) -> bool {
        self.role() == Role::EndDevice { rx_on_when_idle: false }
    }

    fn polls(&self) -> bool {
        let rejoining = self.state == State::Rejoin && self.rejoin_wait.is_some();
        self.sleeps() && (matches!(self.state, State::Up | State::WaitKey) || rejoining)
    }

    pub(crate) fn rests_between_polls(&self) -> bool {
        self.sleeps() && matches!(self.state, State::Up | State::Rejoin)
    }

    pub(crate) fn receive_window_open(&self) -> bool {
        self.poll.window.is_some()
    }

    pub(crate) fn listens_for_the_link_key(&self) -> bool {
        false
    }

    pub(crate) fn listens_for_the_rejoin(&self) -> bool {
        false
    }

    fn listen_for_poll(&mut self) {
        if self.rests_between_polls() {
            self.hal.receiver(true);
        }
    }

    fn polled(&mut self, status: TxStatus) {
        let now = self.hal.now_ms();
        self.poll.last = now;
        self.poll.soon = self.poll.soon.filter(|&at| !due(now, at));
        self.poll.window = matches!(status, TxStatus::Acked { frame_pending: true }).then(|| now.wrapping_add(WINDOW_MS));
        self.poll.stale_key = false;
        self.rest();
    }

    pub(crate) fn stale_key_counts(&mut self) -> bool {
        !self.sleeps() || !core::mem::replace(&mut self.poll.stale_key, true)
    }

    fn rest(&mut self) {
        if self.rests_between_polls() && self.poll.window.is_none() {
            self.hal.receiver(false);
        }
    }

    pub(crate) fn listen_while_joining(&mut self) {
        if self.sleeps() {
            self.hal.receiver(true);
        }
    }

    pub(crate) fn poll_heard(&mut self, h: &mac::Header) {
        let to_us = h.dst == Addr::Short(self.nib.short) || h.dst == Addr::Ext(self.ext);
        if !(to_us && self.sleeps()) {
            return;
        }
        self.poll.window = None;
        if h.pending {
            self.poll.soon = Some(self.hal.now_ms());
        }
        self.rest();
    }

    pub(crate) fn expect_answer(&mut self, now: u32) {
        self.poll.last = now;
        self.poll.soon = soonest(now, self.poll.soon.into_iter().chain([now.wrapping_add(ANSWER_POLL_MS)]));
    }

    fn waits_for_an_answer(&self) -> bool {
        let waits = [self.ed_timeout.wait.is_some(), self.rejoin_wait.is_some(), self.tclk_step != 0, self.frag.receiving(), self.frag.sending(), self.acked_waits(), self.ota_state() == OtaState::Downloading, self.fb.active()];
        self.state == State::WaitKey || waits.contains(&true)
    }

    fn next_poll(&self, now: u32) -> Option<u32> {
        let waits = self.waits_for_an_answer();
        let fast = self.awake.fast_until(now).is_some() || waits;
        let period = match waits {
            true => self.awake.period(fast).min(ANSWER_POLL_MAX_MS),
            false => self.awake.period(fast),
        };
        let regular = self.poll.last.wrapping_add(period);
        soonest(now, self.poll.soon.into_iter().chain([regular]))
    }

    pub(crate) fn poll_timers(&mut self, now: u32) {
        if self.poll.window.is_some_and(|at| due(now, at)) {
            self.poll.window = None;
            self.poll.missed = self.poll.missed.saturating_add(1);
            self.rest();
        }
        if self.polls() && self.poll.window.is_none() && self.next_poll(now).is_some_and(|at| due(now, at)) {
            self.poll_now(now);
        }
    }

    fn poll_now(&mut self, now: u32) {
        match (self.state, self.nib.parent_info & KEEPALIVE_POLL) {
            (State::Up, KEEPALIVE_POLL) => self.keep_alive(now),
            _ => {
                self.poll_parent(Addr::Short(self.nib.short));
            }
        }
    }

    pub(crate) fn poll_deadline(&self, now: u32) -> Option<u32> {
        let next = self.polls().then(|| self.next_poll(now)).flatten();
        soonest(now, self.poll.window.or(next))
    }

    pub(crate) fn poll_fresh(&mut self, now: u32) {
        (self.poll.last, self.poll.soon, self.poll.window) = (now, None, None);
    }

    pub(crate) fn polled_at(&self) -> u32 {
        self.poll.last
    }

    pub(crate) fn thaw_poll(&mut self, at: u32) {
        self.poll.last = at;
    }
}

#[cfg(not(feature = "sleepy"))]
impl Poll {
    #[inline(always)]
    pub(crate) const fn new(_now: u32) -> Poll {
        Poll
    }
}

#[cfg(not(feature = "sleepy"))]
impl<H: Hal> Core<H> {
    pub fn missed_frames(&self) -> u16 {
        0
    }

    #[inline(always)]
    pub(crate) fn rests_between_polls(&self) -> bool {
        false
    }

    #[inline(always)]
    pub(crate) fn receive_window_open(&self) -> bool {
        false
    }

    #[inline(always)]
    pub(crate) fn listens_for_the_link_key(&self) -> bool {
        self.tclk_step != 0
    }

    #[inline(always)]
    pub(crate) fn listens_for_the_rejoin(&self) -> bool {
        self.state == super::State::Rejoin && self.rejoin_wait.is_some()
    }

    #[inline(always)]
    fn listen_for_poll(&mut self) {}

    #[inline(always)]
    fn polled(&mut self, _status: TxStatus) {}

    #[inline(always)]
    pub(crate) fn listen_while_joining(&mut self) {}

    #[inline(always)]
    pub(crate) fn stale_key_counts(&mut self) -> bool {
        true
    }

    #[inline(always)]
    pub(crate) fn poll_heard(&mut self, _h: &mac::Header) {}

    #[inline(always)]
    pub(crate) fn expect_answer(&mut self, _now: u32) {}

    #[inline(always)]
    pub(crate) fn poll_timers(&mut self, _now: u32) {}

    #[inline(always)]
    pub(crate) fn poll_deadline(&self, _now: u32) -> Option<u32> {
        None
    }

    #[inline(always)]
    pub(crate) fn poll_fresh(&mut self, _now: u32) {}

    #[inline(always)]
    pub(crate) fn polled_at(&self) -> u32 {
        0
    }

    #[inline(always)]
    pub(crate) fn thaw_poll(&mut self, _at: u32) {}
}
