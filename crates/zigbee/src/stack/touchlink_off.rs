use super::{Application, Core};
use crate::hal::Hal;
use crate::mac;

pub(crate) const SERVED: bool = false;

#[derive(Debug, Clone, Copy)]
pub(crate) enum Transaction {}

impl Transaction {
    pub(crate) fn until(&self) -> u32 {
        match *self {}
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn on_interpan(&mut self, _app: &mut impl Application, _h: &mac::Header, _p: &[u8], _lqi: u8) -> Option<()> {
        None
    }
}
