use super::limits::HEARD;
use super::Core;
use crate::hal::Hal;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ParentLink {
    pub short: u16,
    pub ext: u64,
    pub lqi: u8,
    pub fc_next: u32,
    pub fc_seq: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Heard {
    pub short: u16,
    pub ext: u64,
    pub lqi: u8,
    pub fc_next: u32,
    pub fc_seq: u8,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Upstream {
    pub(crate) parent: Option<ParentLink>,
    pub(crate) heard: [Option<Heard>; HEARD],
}

impl Upstream {
    pub(crate) const fn new() -> Upstream {
        Upstream { parent: None, heard: [None; HEARD] }
    }

    pub(crate) fn routers(&self) -> impl Iterator<Item = (u64, u16, u8)> + '_ {
        let parent = self.parent.iter().map(|p| (p.ext, p.short, p.lqi));
        parent.chain(self.heard.iter().flatten().map(|h| (h.ext, h.short, h.lqi)))
    }

    pub(crate) fn forget(&mut self) {
        self.parent = None;
        self.heard = [None; HEARD];
    }

    pub(crate) fn counter(&self, ext: u64) -> Option<(u8, u32)> {
        let parent = self.parent.filter(|p| p.ext == ext).map(|p| (p.fc_seq, p.fc_next));
        parent.or_else(|| self.heard.iter().flatten().find(|h| h.ext == ext).map(|h| (h.fc_seq, h.fc_next)))
    }

    pub(crate) fn ext_of(&self, short: u16) -> Option<u64> {
        let parent = self.parent.filter(|p| p.short == short).map(|p| p.ext);
        parent.or_else(|| self.heard.iter().flatten().find(|h| h.short == short).map(|h| h.ext)).filter(|&e| e != 0)
    }

    pub(crate) fn short_of(&self, ext: u64) -> Option<u16> {
        let parent = self.parent.filter(|p| p.ext == ext).map(|p| p.short);
        parent.or_else(|| self.heard.iter().flatten().find(|h| h.ext == ext).map(|h| h.short))
    }

    pub(crate) fn forget_counters(&mut self, seq: u8) {
        for p in self.parent.iter_mut().filter(|p| p.fc_seq == seq) {
            p.fc_next = 0;
        }
        for h in self.heard.iter_mut().flatten().filter(|h| h.fc_seq == seq) {
            h.fc_next = 0;
        }
    }

    fn unhear(&mut self, short: u16) -> Option<Heard> {
        let at = self.heard.iter().position(|e| e.is_some_and(|e| e.short == short))?;
        let heard = self.heard[at];
        self.heard.copy_within(at + 1.., at);
        if let Some(last) = self.heard.last_mut() {
            *last = None;
        }
        heard
    }

    fn hear(&mut self, heard: Heard) {
        let at = self.heard.iter().position(|e| e.is_some_and(|e| e.ext == heard.ext)).unwrap_or(HEARD.saturating_sub(1));
        if let Some(newer) = self.heard.get_mut(..=at) {
            newer.copy_within(..at, 1);
            newer[0] = Some(heard);
        }
    }
}

impl<H: Hal> Core<H> {
    #[doc = include_str!("../../docs/parent-ieee.md")]
    pub fn parent_ieee(&self) -> Option<u64> {
        self.ext_of(self.nib.parent)
    }
    #[doc = include_str!("../../docs/heard-routers.md")]
    pub fn heard_routers(&self) -> usize {
        self.upstream.heard.iter().flatten().count()
    }

    pub(crate) fn takes_secured_from(&self, mac_src: u16) -> bool {
        self.listens() || mac_src == self.nib.parent || self.rejoin_wait.is_some_and(|w| w.2 == mac_src)
    }

    pub(crate) fn upstream_heard(&mut self, mac_src: u16, ext: u64, lqi: u8, counter: u32, fc_seq: u8) {
        let fc_next = counter.wrapping_add(1);
        let listens = self.listens();
        match self.upstream.parent.as_mut().filter(|p| p.short == mac_src) {
            Some(p) => *p = ParentLink { short: mac_src, ext, lqi: ((p.lqi as u16 * 3 + lqi as u16) / 4) as u8, fc_next, fc_seq },
            None if listens => self.upstream.hear(Heard { short: mac_src, ext, lqi, fc_next, fc_seq }),
            None => {}
        }
    }

    pub(crate) fn adopt_parent(&mut self, short: u16, ext: u64, lqi: u8) {
        let kept = self.upstream.parent.filter(|p| p.short == short && [0, p.ext].contains(&ext));
        let heard = self.upstream.unhear(short).filter(|h| [0, h.ext].contains(&ext));
        let fresh = heard.map_or(ParentLink { short, ext, lqi, fc_next: 0, fc_seq: 0 }, |h| ParentLink { short, ext: h.ext, lqi, fc_next: h.fc_next, fc_seq: h.fc_seq });
        self.upstream.parent = Some(kept.unwrap_or(fresh));
    }
}

#[cfg(test)]
mod tests;
