use super::limits::HEARD;
use super::nv::{digest, Blob, ITEM_MAX, OWED_END_DEVICE};
use super::timeout::EndDeviceTimeout;
use super::Core;
use crate::hal::{Hal, NvItem};
use crate::util::Reader;

const RECORD_VERSION: u8 = 1;
const NOT_AGREED: u8 = 0xFF;
pub(crate) const RECORD_LEN: usize = 1 + 2 + 8 + 1 + 1 + 1;
const _: () = assert!(RECORD_LEN <= ITEM_MAX, "the end device's record fits a record");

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
    pub(crate) stored: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Record {
    pub parent: u16,
    pub ext: u64,
    pub parent_info: u8,
    pub wanted: EndDeviceTimeout,
    pub agreed: Option<EndDeviceTimeout>,
}

impl Record {
    pub(crate) fn encode(&self) -> Blob {
        let mut b = Blob::new();
        b.u8(RECORD_VERSION);
        b.u16(self.parent);
        b.u64(self.ext);
        b.u8(self.parent_info);
        b.u8(self.wanted as u8);
        b.u8(self.agreed.map_or(NOT_AGREED, |t| t as u8));
        b
    }

    pub(crate) fn decode(raw: &[u8]) -> Option<Record> {
        let mut r = Reader::new(raw);
        if r.u8()? != RECORD_VERSION {
            return None;
        }
        let (parent, ext, parent_info, wanted, agreed) = (r.u16()?, r.u64()?, r.u8()?, r.u8()?, r.u8()?);
        let agreed = match agreed {
            NOT_AGREED => None,
            v => Some(EndDeviceTimeout::of(v)?),
        };
        Some(Record { parent, ext, parent_info, wanted: EndDeviceTimeout::of(wanted)?, agreed })
    }
}

impl Upstream {
    pub(crate) const fn new() -> Upstream {
        Upstream { parent: None, heard: [None; HEARD], stored: None }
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

    fn end_device_record(&self) -> Record {
        Record {
            parent: self.nib.parent,
            ext: self.upstream.ext_of(self.nib.parent).unwrap_or(0),
            parent_info: self.nib.parent_info,
            wanted: self.ed_timeout.wanted,
            agreed: self.ed_timeout.agreed,
        }
    }

    pub(crate) fn store_end_device(&mut self) {
        let b = self.end_device_record().encode();
        let d = Some(digest(b.slice()));
        match d == self.upstream.stored || self.nv_put(NvItem::EndDevice, b.slice()) {
            true => {
                self.upstream.stored = d;
                self.nv_owed &= !OWED_END_DEVICE;
            }
            false => self.nv_owed |= OWED_END_DEVICE,
        }
    }

    pub(crate) fn load_end_device(&mut self) {
        let mut raw = [0u8; ITEM_MAX];
        let loaded = self.hal.nv_load(NvItem::EndDevice.into(), &mut raw).and_then(|n| raw.get(..n));
        self.upstream.stored = loaded.map(digest);
        let record = loaded.and_then(Record::decode).filter(|r| r.parent == self.nib.parent);
        self.upstream.parent = Some(ParentLink { short: self.nib.parent, ext: record.map_or(0, |r| r.ext), lqi: 0, fc_next: 0, fc_seq: 0 });
        if let Some(r) = record {
            self.nib.parent_info = r.parent_info;
            (self.ed_timeout.wanted, self.ed_timeout.agreed) = (r.wanted, r.agreed);
        }
    }

    pub(crate) fn leave_upstream(&mut self) {
        self.upstream = Upstream::new();
        self.nv_owed &= !OWED_END_DEVICE;
    }
}

#[cfg(test)]
mod tests;
