use super::nv::digest;
use super::reporting::REPORTS;
use super::timeout::EndDeviceTimeout;
use super::bdb::Rejoining;
use super::{Core, Neighbor, State};
use crate::hal::{Hal, NvItem, ResetCause};
use crate::util::{Buffer, Reader};

const VERSION: u8 = 5;
const PARENT_LEN: usize = 1 + 2 + 8 + 1 + 4 + 1;
const TIMES: usize = 13;
const REJOIN_PARENT: usize = 2 + 1;
const REJOINING: u8 = 1 << 2;
const SCANNED: u8 = 1 << 3;
const WAITING: u8 = 1 << 4;
const NOT_AGREED: u8 = 0xFF;
const REPORT_KEPT: usize = 4 + 4 + 1 + 1;
#[doc = include_str!("../../docs/hibernate-max.md")]
pub const HIBERNATE_MAX: usize = 1 + 3 * 4 + PARENT_LEN + 5 + 2 + 4 + 2 + TIMES * 4 + REJOIN_PARENT + REPORTS * REPORT_KEPT + 4;
const _: () = assert!(HIBERNATE_MAX == 242, "the version, the counters, the parent, the sequence numbers, the key exchange, the parent's timeout and keep-alive, the times, the rejoin, the reports and the digest");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ParentLink {
    pub short: u16,
    pub ext: u64,
    pub lqi: u8,
    pub fc_next: u32,
    pub fc_seq: u8,
}

impl ParentLink {
    const NONE: ParentLink = ParentLink { short: 0, ext: 0, lqi: 0, fc_next: 0, fc_seq: 0 };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rejoin {
    pub at: u32,
    pub interval: u32,
    pub scanned: bool,
    pub waiting: Option<(u16, u8)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Hibernation {
    pub fc_out: u32,
    pub aps_fc_out: u32,
    pub tc_fc_next: u32,
    pub parent: Option<ParentLink>,
    pub mac_seq: u8,
    pub nwk_seq: u8,
    pub aps_counter: u8,
    pub zdo_seq: u8,
    pub zcl_seq: u8,
    pub tclk_step: u8,
    pub tclk_tries: u8,
    pub parent_info: u8,
    pub timeout_agreed: Option<EndDeviceTimeout>,
    pub lapsed: bool,
    pub parent_failures: u8,
    pub announce_at: Option<u32>,
    pub keepalive_at: Option<u32>,
    pub kept_until: Option<u32>,
    pub tclk_at: u32,
    pub booted: u32,
    pub heard_at: u32,
    pub started: u32,
    pub ota_at: u32,
    pub report_at: u32,
    pub snapshot_at: u32,
    pub polled_at: u32,
    pub rejoin: Option<Rejoin>,
    pub reports: [(u32, u32, bool, u8); REPORTS],
}

impl Hibernation {
    pub(crate) fn encode(&self) -> Buffer<HIBERNATE_MAX> {
        let mut b = Buffer::new();
        b.u8(VERSION);
        for v in [self.fc_out, self.aps_fc_out, self.tc_fc_next] {
            b.u32(v);
        }
        let p = self.parent.unwrap_or(ParentLink::NONE);
        b.u8(self.parent.is_some() as u8);
        b.u16(p.short);
        b.u64(p.ext);
        b.u8(p.lqi);
        b.u32(p.fc_next);
        b.u8(p.fc_seq);
        let agreed = self.timeout_agreed.map_or(NOT_AGREED, |t| t as u8);
        b.bytes(&[self.mac_seq, self.nwk_seq, self.aps_counter, self.zdo_seq, self.zcl_seq, self.tclk_step, self.tclk_tries, self.parent_info, agreed, self.lapsed as u8, self.parent_failures]);
        b.u8(self.announce_at.is_some() as u8);
        let rejoin = self.rejoin.unwrap_or(Rejoin { at: 0, interval: 0, scanned: false, waiting: None });
        let rejoining = self.rejoin.map_or(0, |r| REJOINING | if r.scanned { SCANNED } else { 0 } | if r.waiting.is_some() { WAITING } else { 0 });
        b.u8(self.keepalive_at.is_some() as u8 | (self.kept_until.is_some() as u8) << 1 | rejoining);
        let (keepalive_at, kept_until) = (self.keepalive_at.unwrap_or(0), self.kept_until.unwrap_or(0));
        for v in [self.announce_at.unwrap_or(0), self.tclk_at, self.booted, self.heard_at, self.started, self.ota_at, self.report_at, self.snapshot_at, keepalive_at, kept_until, self.polled_at, rejoin.at, rejoin.interval] {
            b.u32(v);
        }
        let (parent, depth) = rejoin.waiting.unwrap_or((0, 0));
        b.u16(parent);
        b.u8(depth);
        for (last, sent, pending, owed) in self.reports {
            b.u32(last);
            b.u32(sent);
            b.bytes(&[pending as u8, owed]);
        }
        b.u32(digest(b.as_slice()));
        b
    }

    pub(crate) fn decode(b: &[u8]) -> Option<Hibernation> {
        let body = b.get(..HIBERNATE_MAX - 4)?;
        let stored = b.get(HIBERNATE_MAX - 4..HIBERNATE_MAX)?;
        if u32::from_le_bytes(stored.try_into().ok()?) != digest(body) {
            return None;
        }
        let mut r = Reader::new(body);
        if r.u8()? != VERSION {
            return None;
        }
        let (fc_out, aps_fc_out, tc_fc_next) = (r.u32()?, r.u32()?, r.u32()?);
        let linked = r.u8()? == 1;
        let parent = ParentLink { short: r.u16()?, ext: r.u64()?, lqi: r.u8()?, fc_next: r.u32()?, fc_seq: r.u8()? };
        let [mac_seq, nwk_seq, aps_counter, zdo_seq, zcl_seq, tclk_step, tclk_tries, parent_info, agreed, lapsed, parent_failures] = r.take(11)?.try_into().ok()?;
        let timeout_agreed = match agreed {
            NOT_AGREED => None,
            v => Some(EndDeviceTimeout::of(v)?),
        };
        let announcing = r.u8()? == 1;
        let keeping = r.u8()?;
        let announce_at = r.u32()?;
        let mut h = Hibernation {
            fc_out,
            aps_fc_out,
            tc_fc_next,
            parent: linked.then_some(parent),
            mac_seq,
            nwk_seq,
            aps_counter,
            zdo_seq,
            zcl_seq,
            tclk_step,
            tclk_tries,
            parent_info,
            timeout_agreed,
            lapsed: lapsed == 1,
            parent_failures,
            announce_at: announcing.then_some(announce_at),
            keepalive_at: None,
            kept_until: None,
            tclk_at: r.u32()?,
            booted: r.u32()?,
            heard_at: r.u32()?,
            started: r.u32()?,
            ota_at: r.u32()?,
            report_at: r.u32()?,
            snapshot_at: r.u32()?,
            polled_at: 0,
            rejoin: None,
            reports: [(0, 0, false, 0); REPORTS],
        };
        let (keepalive_at, kept_until) = (r.u32()?, r.u32()?);
        h.polled_at = r.u32()?;
        let (at, interval, parent, depth) = (r.u32()?, r.u32()?, r.u16()?, r.u8()?);
        let waiting = (keeping & WAITING != 0).then_some((parent, depth));
        h.rejoin = (keeping & REJOINING != 0).then_some(Rejoin { at, interval, scanned: keeping & SCANNED != 0, waiting });
        h.keepalive_at = (keeping & 1 != 0).then_some(keepalive_at);
        h.kept_until = (keeping & 2 != 0).then_some(kept_until);
        for slot in h.reports.iter_mut() {
            *slot = (r.u32()?, r.u32()?, r.u8()? == 1, r.u8()?);
        }
        Some(h)
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn hibernation(&self) -> Hibernation {
        let parent = self.neighbor_index(self.nib.parent).map(|i| {
            let n = &self.neighbors[i];
            ParentLink { short: n.short, ext: n.ext, lqi: n.lqi, fc_next: n.fc_next, fc_seq: n.fc_seq }
        });
        let mut reports = [(0, 0, false, 0); REPORTS];
        for (slot, r) in reports.iter_mut().zip(self.reports.iter()) {
            *slot = (r.last, r.last_sent, r.pending, r.owed);
        }
        Hibernation {
            fc_out: self.fc_out,
            aps_fc_out: self.aps_fc_out,
            tc_fc_next: self.tc_fc_next,
            parent,
            mac_seq: self.mac_seq,
            nwk_seq: self.nwk_seq,
            aps_counter: self.aps_counter,
            zdo_seq: self.zdo_seq,
            zcl_seq: self.zcl_seq,
            tclk_step: self.tclk_step,
            tclk_tries: self.tclk_tries,
            parent_info: self.nib.parent_info,
            timeout_agreed: self.ed_timeout.agreed,
            lapsed: self.ed_timeout.lapsed,
            parent_failures: self.ed_timeout.failures,
            announce_at: self.announce_at,
            keepalive_at: self.ed_timeout.keepalive_at,
            kept_until: self.ed_timeout.kept_until,
            tclk_at: self.tclk_at,
            booted: self.booted,
            heard_at: self.heard_at,
            started: self.diag.started,
            ota_at: self.ota.at,
            report_at: self.report_at,
            snapshot_at: self.diag.snapshot_at,
            polled_at: self.polled_at(),
            rejoin: self.bdb.rejoining.filter(|_| self.state == State::Rejoin).map(|r| Rejoin {
                at: self.rejoin_wait.map_or(self.timer, |w| w.1),
                interval: r.interval,
                scanned: r.scanned,
                waiting: self.rejoin_wait.map(|w| (w.2, w.3)),
            }),
            reports,
        }
    }

    pub(crate) fn hibernate(&mut self) {
        let b = self.hibernation().encode();
        self.hal.hibernate(b.as_slice());
    }

    #[inline(always)]
    pub(crate) fn thaw_counters(&mut self) -> Option<Hibernation> {
        let thawed = self.hibernated();
        match thawed {
            Some(h) => {
                (self.fc_out, self.aps_fc_out) = (h.fc_out, h.aps_fc_out);
                self.diag_thaw();
            }
            None => self.load_counters(),
        }
        thawed
    }

    #[inline(always)]
    fn hibernated(&mut self) -> Option<Hibernation> {
        let mut buf = [0u8; HIBERNATE_MAX];
        let n = self.hal.hibernated(&mut buf)?;
        let h = Hibernation::decode(buf.get(..n)?)?;
        let mut raw = [0u8; 8];
        let (ResetCause::Wake, Some(8)) = (self.hal.reset_cause(), self.hal.nv_load(NvItem::Counters.into(), &mut raw)) else {
            return None;
        };
        let mut r = Reader::new(&raw);
        let reserved = (r.u32()?, r.u32()?);
        if h.fc_out >= reserved.0 || h.aps_fc_out >= reserved.1 {
            return None;
        }
        self.hal.hibernate(&[]);
        (self.fc_stored, self.aps_fc_stored) = reserved;
        Some(h)
    }

    fn thaw_rejoin(&mut self, r: Rejoin) {
        crate::fwlog!(self.hal, state(self.state, State::Rejoin, crate::fwlog::why::RESUMED));
        self.state = State::Rejoin;
        self.timer = r.at;
        self.bdb.rejoining = Some(Rejoining { interval: r.interval, scanned: r.scanned });
        self.rejoin_wait = r.waiting.map(|(parent, depth)| (true, r.at, parent, depth));
    }

    pub(crate) fn thaw(&mut self, h: Hibernation) {
        self.tc_fc_next = h.tc_fc_next;
        (self.mac_seq, self.nwk_seq, self.aps_counter, self.zdo_seq, self.zcl_seq) = (h.mac_seq, h.nwk_seq, h.aps_counter, h.zdo_seq, h.zcl_seq);
        (self.tclk_step, self.tclk_tries, self.tclk_at, self.announce_at) = (h.tclk_step, h.tclk_tries, h.tclk_at, h.announce_at);
        (self.booted, self.heard_at, self.ota.at, self.report_at) = (h.booted, h.heard_at, h.ota_at, h.report_at);
        (self.diag.started, self.diag.snapshot_at) = (h.started, h.snapshot_at);
        (self.nib.parent_info, self.ed_timeout.agreed) = (h.parent_info, h.timeout_agreed);
        (self.ed_timeout.keepalive_at, self.ed_timeout.kept_until) = (h.keepalive_at, h.kept_until);
        (self.ed_timeout.lapsed, self.ed_timeout.failures) = (h.lapsed, h.parent_failures);
        self.thaw_poll(h.polled_at);
        if let Some(r) = h.rejoin {
            self.thaw_rejoin(r);
        }
        if let (Some(p), Some(slot)) = (h.parent, self.neighbors.iter_mut().find(|n| !n.used)) {
            *slot = Neighbor { used: true, short: p.short, ext: p.ext, lqi: p.lqi, fc_next: p.fc_next, fc_seq: p.fc_seq, ..Neighbor::EMPTY };
        }
        for (r, (last, sent, pending, owed)) in self.reports.iter_mut().zip(h.reports) {
            (r.last, r.last_sent, r.pending, r.owed) = (last, sent, pending, owed);
        }
    }
}

#[cfg(test)]
mod tests;
