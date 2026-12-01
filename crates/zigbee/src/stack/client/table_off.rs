use super::super::frag::Addressing;
use super::super::{Application, Core, Dest, Handle, Outcome, SendError, SendOptions, ZclCommand};
use crate::hal::Hal;

pub(crate) const ANSWERS: bool = false;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Client;

impl Client {
    pub(crate) const fn new() -> Client {
        Client
    }
}

impl<H: Hal> Core<H> {
    #[inline(always)]
    pub(crate) fn client_endpoints(&mut self, _app: &impl Application) {}

    #[inline(always)]
    pub(crate) fn tx_seen(&mut self, _outcome: Outcome) {}

    #[inline(always)]
    pub(crate) fn client_send(&mut self, _ep: u8, _to: Dest, _cluster: u16, _command: u8, _payload: &[u8], _options: SendOptions) -> Result<Handle, SendError> {
        Err(SendError::Busy)
    }

    #[inline(always)]
    pub(crate) fn client_unanswered(&self) -> u8 {
        0
    }

    #[inline(always)]
    pub(crate) fn forget_unanswered(&mut self) {}

    #[inline(always)]
    pub(crate) fn client_deadline(&self, _now: u32) -> Option<u32> {
        None
    }

    #[inline(always)]
    pub(crate) fn client_tell(&mut self, _app: &mut impl Application) {}

    #[inline(always)]
    pub(crate) fn client_answer(&mut self, _app: &mut impl Application, _c: &ZclCommand<'_>) -> bool {
        false
    }

    #[inline(always)]
    pub(crate) fn on_plain_ack(&mut self, _a: Addressing) {}

    #[cfg(feature = "sleepy")]
    #[inline(always)]
    pub(crate) fn acked_waits(&self) -> bool {
        false
    }
}
