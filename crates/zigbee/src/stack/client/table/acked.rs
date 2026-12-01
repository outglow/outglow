use super::super::super::aps::{ACK_WAIT_MS, MAX_FRAME_RETRIES, SINGLE_MAX};
use super::super::super::diag::k;
use super::super::super::frag::Addressing;
use super::super::super::limits::APS_ACKED;
use super::super::super::{Core, Outcome};
use super::worse;
use crate::hal::Hal;
use crate::nwk;
use crate::util::due;

pub(crate) const WAITS_FOR_A_PARENT: bool = false;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Waiting {
    handle: u8,
    a: Addressing,
    secure: bool,
    len: u8,
    frame: [u8; SINGLE_MAX],
    tries: u8,
    at: u32,
}

pub(crate) type Acked = [Option<Waiting>; APS_ACKED];

pub(crate) const NONE: Acked = [None; APS_ACKED];

impl<H: Hal> Core<H> {
    pub(super) fn acked_room(&self) -> usize {
        self.client.acked.iter().filter(|w| w.is_none()).count()
    }

    pub(super) fn aps_acked(&mut self, handle: u8, short: u16, dst_ep: u8, cluster: u16, profile: u16, src_ep: u8, frame: &[u8]) -> (Option<Outcome>, u8) {
        let free = self.client.acked.iter().position(Option::is_none);
        let Some(slot) = free.filter(|_| frame.len() <= SINGLE_MAX && !nwk::is_broadcast(short)) else {
            self.client.seen = None;
            self.aps_data(short, dst_ep, cluster, profile, src_ep, frame);
            return (self.client.seen.take(), 0);
        };
        self.aps_counter = self.aps_counter.wrapping_add(1);
        let a = Addressing { peer: short, dst_ep, src_ep, cluster, profile, counter: self.aps_counter };
        let mut copy = [0u8; SINGLE_MAX];
        copy[..frame.len()].copy_from_slice(frame);
        let secure = self.reply_secured && short == 0x0000;
        self.client.acked[slot] = Some(Waiting { handle, a, secure, len: frame.len() as u8, frame: copy, tries: 0, at: 0 });
        match self.acked_try(slot) {
            Some(outcome) => (Some(outcome), 0),
            None => (None, 1),
        }
    }

    fn acked_try(&mut self, slot: usize) -> Option<Outcome> {
        let w = self.client.acked[slot]?;
        self.client.seen = None;
        self.aps_single(w.a, &w.frame[..w.len as usize], w.secure, true);
        let now = self.hal.now_ms();
        match self.client.seen.take() {
            Some(Outcome::NoParent) if !WAITS_FOR_A_PARENT => {
                self.client.acked[slot] = None;
                Some(Outcome::NoParent)
            }
            _ => {
                if let Some(w) = self.client.acked[slot].as_mut() {
                    w.at = now.wrapping_add(ACK_WAIT_MS);
                }
                self.expect_answer(now);
                None
            }
        }
    }

    pub(super) fn acked_timers(&mut self) {
        let now = self.hal.now_ms();
        for slot in 0..APS_ACKED {
            let Some(w) = self.client.acked[slot].filter(|w| due(now, w.at)) else {
                continue;
            };
            let outcome = match w.tries < MAX_FRAME_RETRIES {
                true => {
                    self.client.acked[slot] = Some(Waiting { tries: w.tries + 1, ..w });
                    self.diag.add(k::APS_TX_UCAST_RETRY);
                    self.acked_try(slot)
                }
                false => {
                    self.client.acked[slot] = None;
                    self.diag.add(k::APS_TX_UCAST_FAIL);
                    Some(Outcome::NoAck)
                }
            };
            if let Some(outcome) = outcome {
                self.acked_done(w.handle, outcome);
            }
        }
    }

    fn acked_done(&mut self, handle: u8, outcome: Outcome) {
        if let Some(t) = self.client.open.iter_mut().flatten().find(|t| t.seq == handle && t.acks != 0) {
            t.acks -= 1;
            t.sent = worse(t.sent, Some(outcome));
        }
    }

    pub(crate) fn on_plain_ack(&mut self, a: Addressing) {
        let Some((slot, w)) = self.client.acked.iter().enumerate().find_map(|(i, w)| w.filter(|w| w.a == a).map(|w| (i, w))) else {
            return;
        };
        self.client.acked[slot] = None;
        self.acked_done(w.handle, Outcome::Delivered);
    }

    pub(super) fn acked_answered(&mut self, handle: u8) {
        for w in self.client.acked.iter_mut().filter(|w| w.is_some_and(|w| w.handle == handle)) {
            *w = None;
        }
    }

    #[cfg(any(feature = "sleepy", all(test, feature = "ota-client")))]
    pub(crate) fn acked_waits(&self) -> bool {
        self.client.acked.iter().any(Option::is_some)
    }

    pub(super) fn acked_deadline(&self) -> impl Iterator<Item = u32> + '_ {
        self.client.acked.iter().flatten().map(|w| w.at)
    }
}
