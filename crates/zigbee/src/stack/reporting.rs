use super::deadline::soonest;
use super::diag;
use super::{Application, Attr, Core, Cx, ReportDefault, BINDINGS};
use crate::hal::{Hal, NvItem};
use crate::util::{due, elapsed, fresh, le, Long, Reader};

pub(crate) const DEFAULT_REPORTS: usize = 3;
pub(crate) const CONFIGURED_REPORTS: usize = REPORT_RECORDS.len() * PER_RECORD;
pub(crate) const REPORTS: usize = DEFAULT_REPORTS + CONFIGURED_REPORTS;
#[doc = include_str!("../../docs/default-reports-max.md")]
pub const DEFAULT_REPORTS_MAX: usize = if EXTRA_DEFAULTS { REPORTS } else { DEFAULT_REPORTS };
const EXTRA_DEFAULTS: bool = cfg!(feature = "extra-default-reports");
const REPORTS_VERSION: u8 = 1;
const REPORT_LEN: usize = 14;
const PER_RECORD: usize = 11;
const REPORTS_LEN: usize = 155;
const REPORT_RECORDS: [NvItem; 2] = [NvItem::Reports, NvItem::Reports1];
const _: () = assert!(REPORTS_LEN == 1 + PER_RECORD * REPORT_LEN && REPORTS_LEN <= super::nv::ITEM_MAX, "the configured reports of one record fit it");
const _: () = assert!(BINDINGS <= u16::BITS as usize, "a report keeps the bindings it still owes in a u16");
const _: () = assert!(REPORTS <= u32::BITS as usize, "the reports of one frame are one bit each of a u32");
const NEVER: u16 = 0xFFFF;
pub(crate) const TICK_MS: u32 = 1000;
pub(crate) const JOIN_EARLY_MS: u32 = 30_000;
const FRAME_ROOM: usize = 64;
const RECORD_MAX: usize = 7;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Report {
    pub ep: u8,
    pub cluster: u16,
    pub attr: u16,
    pub mfr: bool,
    pub min_s: u16,
    pub max_s: u16,
    pub change: u32,
    pub last: u32,
    pub last_sent: u32,
    pub pending: bool,
    pub owed: u16,
}

fn ms(seconds: u16) -> u32 {
    seconds as u32 * 1000
}

impl Report {
    pub(crate) const EMPTY: Report = Report { ep: 0, cluster: 0, attr: 0, mfr: false, min_s: 0, max_s: 0, change: 0, last: 0, last_sent: 0, pending: false, owed: 0 };

    fn of(d: &ReportDefault) -> Report {
        Report { ep: d.at.ep, cluster: d.at.cluster, attr: d.at.id, mfr: d.at.mfr.is_some(), min_s: d.min_s, max_s: d.max_s, change: d.change, ..Report::EMPTY }
    }

    fn is(&self, ep: u8, cluster: u16, attr: u16, mfr: bool) -> bool {
        (self.ep, self.cluster, self.attr, self.mfr) == (ep, cluster, attr, mfr)
    }

    fn active(&self) -> bool {
        self.ep != 0 && self.max_s != NEVER
    }

    pub(crate) fn deadline(&self, now: u32) -> Option<u32> {
        let since = elapsed(now, self.last_sent);
        let after = |seconds: u16| now.wrapping_add(ms(seconds).saturating_sub(since));
        let periodic = (self.max_s != 0).then(|| after(self.max_s));
        let on_change = self.pending.then(|| after(self.min_s));
        soonest(now, [periodic, on_change].into_iter().flatten().filter(|_| self.active()))
    }
}

fn signed(value: u32, bits: u32) -> i64 {
    ((value << (32 - bits)) as i32 >> (32 - bits)) as i64
}

fn half(h: u32) -> f32 {
    let (sign, exponent, mantissa) = ((h & 0x8000) << 16, (h >> 10) & 0x1F, h & 0x03FF);
    let magnitude = match exponent {
        0 => (mantissa as f32 / 16_777_216.0).to_bits(),
        31 => 0x7F80_0000 | mantissa << 13,
        e => (e + 112) << 23 | mantissa << 13,
    };
    f32::from_bits(sign | magnitude)
}

fn moved_float(from: f32, to: f32, change: f32) -> bool {
    to != from && (to - from).abs() >= change.abs()
}

pub(crate) fn moved(ty: u8, from: u32, to: u32, change: u32) -> bool {
    let bits = |first: u8| 8 * (ty - first + 1).min(4) as u32;
    match ty {
        0x20..=0x27 | 0xE0..=0xE2 => to.abs_diff(from) >= change.max(1),
        0x28..=0x2F => {
            let b = bits(0x28);
            signed(to, b).abs_diff(signed(from, b)) >= signed(change, b).unsigned_abs().max(1)
        }
        0x38 => moved_float(half(from), half(to), half(change)),
        0x39 => moved_float(f32::from_bits(from), f32::from_bits(to), f32::from_bits(change)),
        _ => to != from,
    }
}

fn served(app: &impl Application, r: &Report) -> bool {
    super::zcl::clusters_of(app, r.ep).contains(&r.cluster)
}

impl<H: Hal> Core<H> {
    pub(crate) fn report_value(&mut self, app: &mut impl Application, r: &Report) -> Option<(u32, u8)> {
        if r.cluster == super::zcl::DIAGNOSTICS {
            match diag::attribute(r.mfr, r.attr) {
                Some(a) => {
                    let (ty, src) = a.number()?;
                    return Some((self.diag_value(src), ty));
                }
                None if r.mfr => {}
                None => return None,
            }
        }
        if !served(app, r) {
            return None;
        }
        let at = self.report_attr(r);
        let ty = super::zcl::attribute_of(app, at).filter(|a| a.reportable)?.ty;
        let mut value = Long::new();
        app.read(&mut Cx::new(self), at, &mut value);
        Some((le(value.as_slice()), ty))
    }

    fn report_attr(&self, r: &Report) -> Attr {
        Attr { ep: r.ep, cluster: r.cluster, id: r.attr, mfr: r.mfr.then_some(self.node.manufacturer_code) }
    }

    fn announced(&self, app: &impl Application, r: &Report) -> bool {
        r.ep != 0 && app.announces(self.report_attr(r))
    }

    fn bound(&self, r: &Report) -> bool {
        self.bindings.iter().any(|b| b.used && (b.src_ep, b.cluster) == (r.ep, r.cluster))
    }

    fn told(&self, app: &impl Application, r: &Report) -> bool {
        served(app, r) && self.bound(r) && self.announced(app, r)
    }

    pub(crate) fn report_configure(&mut self, app: &mut impl Application, ep: u8, cluster: u16, attr: u16, mfr: bool, min_s: u16, max_s: u16, change: u32) -> Option<()> {
        let at = self.reports.iter().position(|r| r.is(ep, cluster, attr, mfr));
        if let Some(i) = at.filter(|i| *i < DEFAULT_REPORTS) {
            let r = &mut self.reports[i];
            (r.min_s, r.max_s, r.change) = match self.report_defaults.get(i) {
                Some(d) if (min_s, max_s) == (NEVER, 0) => (d.min_s, d.max_s, d.change),
                _ => (min_s, max_s, change),
            };
            r.pending = true;
            self.tables_dirty = true;
            return Some(());
        }
        let now = self.hal.now_ms();
        if max_s == NEVER || (min_s, max_s) == (NEVER, 0) {
            if let Some(i) = at {
                self.reports[i] = Report::EMPTY;
                self.reports_dirty = true;
            }
            return Some(());
        }
        let free = || self.reports.iter().skip(DEFAULT_REPORTS).position(|r| r.ep == 0).map(|i| i + DEFAULT_REPORTS);
        let i = at.or_else(free)?;
        let mut r = Report { ep, cluster, attr, mfr, min_s, max_s, change, last_sent: now, ..Report::EMPTY };
        r.last = self.report_value(app, &r).map_or(0, |v| v.0);
        self.reports[i] = r;
        self.reports_dirty = true;
        Some(())
    }

    pub(crate) fn report_find(&self, ep: u8, cluster: u16, attr: u16, mfr: bool) -> Option<Report> {
        self.reports.iter().find(|r| r.is(ep, cluster, attr, mfr)).copied()
    }

    pub(crate) fn reset_default_reports(&mut self) {
        for (i, r) in self.reports[..DEFAULT_REPORTS].iter_mut().enumerate() {
            let d = self.report_defaults.get(i).map_or(Report::EMPTY, Report::of);
            *r = Report { last: r.last, last_sent: r.last_sent, pending: true, ..d };
        }
        if EXTRA_DEFAULTS {
            for d in self.report_defaults.iter().skip(DEFAULT_REPORTS) {
                let r = Report::of(d);
                let at = self.reports[DEFAULT_REPORTS..].iter().position(|q| q.is(r.ep, r.cluster, r.attr, r.mfr)).or_else(|| self.reports[DEFAULT_REPORTS..].iter().position(|q| q.ep == 0));
                if let Some(slot) = at.map(|i| &mut self.reports[DEFAULT_REPORTS + i]) {
                    *slot = Report { last: slot.last, last_sent: slot.last_sent, pending: true, ..r };
                    self.reports_dirty = true;
                }
            }
        }
    }

    pub(crate) fn report_changed(&mut self, at: Attr) {
        self.reports.iter_mut().filter(|r| r.is(at.ep, at.cluster, at.id, at.mfr.is_some())).for_each(|r| r.pending = true);
    }

    pub(crate) fn reports_rebound(&mut self, app: &mut impl Application, slot: usize) {
        let (b, now) = (self.bindings[slot], self.hal.now_ms());
        for i in 0..REPORTS {
            let r = self.reports[i];
            self.reports[i].owed &= !(1 << slot);
            if !b.used || (b.src_ep, b.cluster) != (r.ep, r.cluster) {
                continue;
            }
            let first = !self.bindings.iter().enumerate().any(|(j, o)| j != slot && o.used && (o.src_ep, o.cluster) == (r.ep, r.cluster));
            if first {
                self.reports[i].pending = false;
                if let Some((value, _)) = self.report_value(app, &r) {
                    self.reports[i].last = value;
                }
            }
            if r.max_s != 0 && elapsed(now, r.last_sent) >= ms(r.max_s) {
                self.reports[i].last_sent = now;
            }
        }
    }

    fn report_take(&mut self, app: &mut impl Application, i: usize, now: u32, early: bool) -> Option<(u16, (u16, u8, u32))> {
        let r = self.reports[i];
        let since = elapsed(now, r.last_sent);
        let minimum = since >= ms(r.min_s);
        let periodic = r.max_s != 0 && since >= ms(r.max_s);
        if !(minimum || periodic || early) {
            return None;
        }
        self.reports[i].pending = false;
        let (Some((value, ty)), Some(profile)) = (self.report_value(app, &r), super::zcl::profile_of(app, r.ep)) else {
            self.reports[i].last_sent = now;
            return None;
        };
        if !(early || periodic || (minimum && moved(ty, r.last, value, r.change))) {
            return None;
        }
        self.reports[i].last_sent = now;
        self.reports[i].last = value; crate::fwlog!(self.hal, report(r.ep, r.cluster, r.attr, value));
        Some((profile, (r.attr, ty, value)))
    }

    fn report_send(&mut self, r: &Report, profile: u16, f: &Long, members: u32) {
        let owed = self.send_to_bindings(r.ep, profile, r.cluster, f.as_slice());
        crate::fwlog!(if owed != 0, self.hal, report_held(r.ep, r.cluster, owed));
        for (_, q) in self.reports.iter_mut().enumerate().filter(|(i, _)| members & 1 << i != 0) {
            q.owed = owed;
        }
    }

    pub(crate) fn report_timers(&mut self, app: &mut impl Application, now: u32) {
        if self.reports_dirty {
            self.reports_dirty = false;
            self.store_reports();
        }
        self.reports_owed(app);
        let tick = self.reports_sampled(app) && due(now, fresh(now, self.report_at, TICK_MS));
        if tick {
            self.report_at = now.wrapping_add(TICK_MS);
        }
        let mut seen = 0u32;
        for i in 0..REPORTS {
            let r = self.reports[i];
            let told = self.announced(app, &r);
            let time = match told {
                true => self.told(app, &r) && r.deadline(now).is_some_and(|at| due(now, at)),
                false => tick && r.active() && self.bound(&r),
            };
            if !time || seen & 1 << i != 0 {
                continue;
            }
            let Some((profile, record)) = self.report_take(app, i, now, false) else {
                continue;
            };
            let mut f = self.report_header(r.mfr);
            super::zcl::report_record(&mut f, record);
            let mut members = 1u32 << i;
            for j in (i + 1..REPORTS).filter(|_| told) {
                let q = self.reports[j];
                let early = q.deadline(now).is_some_and(|at| due(now.wrapping_add(JOIN_EARLY_MS), at));
                if !early || (q.ep, q.cluster, q.mfr) != (r.ep, r.cluster, r.mfr) || !self.announced(app, &q) {
                    continue;
                }
                seen |= 1 << j;
                let Some((_, record)) = self.report_take(app, j, now, true) else {
                    continue;
                };
                if f.len() + RECORD_MAX > FRAME_ROOM {
                    self.report_send(&r, profile, &f, members);
                    (f, members) = (self.report_header(r.mfr), 0);
                }
                super::zcl::report_record(&mut f, record);
                members |= 1 << j;
            }
            self.report_send(&r, profile, &f, members);
        }
    }

    #[cfg(test)]
    pub(crate) fn report_one(&mut self, app: &mut impl Application, i: usize, now: u32) {
        let r = self.reports[i];
        if let Some((profile, record)) = self.report_take(app, i, now, false).filter(|_| r.active()) {
            let mut f = self.report_header(r.mfr);
            super::zcl::report_record(&mut f, record);
            self.report_send(&r, profile, &f, 1 << i);
        }
    }

    fn reports_owed(&mut self, app: &mut impl Application) {
        for i in 0..REPORTS {
            let r = self.reports[i];
            if r.owed == 0 {
                continue;
            }
            let (mut late, mut kept) = ([None; BINDINGS], 0u16);
            for (slot, b) in self.bindings.iter().enumerate().filter(|(slot, _)| r.owed & 1 << slot != 0) {
                match (b.used && !b.group && (b.src_ep, b.cluster) == (r.ep, r.cluster), self.resolve(b.dst)) {
                    (true, Some(short)) => late[slot] = Some((short, b.dst_ep)),
                    (true, None) => kept |= 1 << slot,
                    (false, _) => {}
                }
            }
            self.reports[i].owed = kept;
            if late.iter().all(Option::is_none) {
                continue;
            }
            let (Some((value, ty)), Some(profile)) = (self.report_value(app, &r), super::zcl::profile_of(app, r.ep)) else {
                continue;
            };
            let mut f = self.report_header(r.mfr);
            super::zcl::report_record(&mut f, (r.attr, ty, value));
            for (short, dst_ep) in late.into_iter().flatten() {
                crate::fwlog!(self.hal, report_late(r.ep, r.cluster, short, r.attr));
                self.aps_data(short, dst_ep, r.cluster, profile, r.ep, f.as_slice());
            }
        }
    }

    fn reports_sampled(&self, app: &impl Application) -> bool {
        self.reports.iter().any(|r| r.active() && !self.announced(app, r) && self.bound(r))
    }

    pub(crate) fn report_deadline(&self, app: &impl Application, now: u32) -> Option<u32> {
        let told = self.reports.iter().filter(|r| self.told(app, r));
        let tick = self.reports_sampled(app).then_some(fresh(now, self.report_at, TICK_MS));
        soonest(now, told.filter_map(|r| r.deadline(now)).chain(tick))
    }

    pub(crate) fn store_reports(&mut self) {
        let mut b = [[0u8; REPORTS_LEN]; 2];
        let mut n = [1usize; 2];
        b[0][0] = REPORTS_VERSION;
        b[1][0] = REPORTS_VERSION;
        for (k, r) in self.reports[DEFAULT_REPORTS..].iter().filter(|r| r.ep != 0).enumerate() {
            let (b, n) = (&mut b[k / PER_RECORD], &mut n[k / PER_RECORD]);
            b[*n] = r.ep;
            b[*n + 1] = r.mfr as u8;
            b[*n + 2..*n + 4].copy_from_slice(&r.cluster.to_le_bytes());
            b[*n + 4..*n + 6].copy_from_slice(&r.attr.to_le_bytes());
            b[*n + 6..*n + 8].copy_from_slice(&r.min_s.to_le_bytes());
            b[*n + 8..*n + 10].copy_from_slice(&r.max_s.to_le_bytes());
            b[*n + 10..*n + 14].copy_from_slice(&r.change.to_le_bytes());
            *n += REPORT_LEN;
        }
        let spill = n[1] > 1;
        if !(spill || self.reports_spilled) {
            if !self.nv_put(REPORT_RECORDS[0], &b[0][..n[0]]) {
                self.reports_dirty = true;
            }
            return;
        }
        if !self.nv_room(2, n[0] + n[1]) {
            self.reports_dirty = true;
            return;
        }
        let [a, c] = REPORT_RECORDS;
        self.hal.nv_store_pair(a.into(), &b[0][..n[0]], c.into(), &b[1][..n[1]]);
        self.nv_written();
        self.reports_spilled = spill;
    }

    pub(crate) fn load_reports(&mut self, app: &impl Application, now: u32) {
        let mut raw = [[0u8; REPORTS_LEN]; 2];
        let mut len = [None; 2];
        for (k, item) in REPORT_RECORDS.iter().enumerate() {
            len[k] = self.hal.nv_load((*item).into(), &mut raw[k]);
        }
        self.reports_spilled = len[1].is_some();
        let Some(first) = len[0] else {
            return;
        };
        let mut readers = [Reader::new(&raw[0][..first.min(REPORTS_LEN)]), Reader::new(&raw[1][..len[1].unwrap_or(0).min(REPORTS_LEN)])];
        if readers[0].u8() != Some(REPORTS_VERSION) {
            return;
        }
        if readers[1].u8() != Some(REPORTS_VERSION) {
            readers[1] = Reader::new(&[]);
        }
        if EXTRA_DEFAULTS {
            self.reports_dirty = false;
            self.reports[DEFAULT_REPORTS..].fill(Report::EMPTY);
        }
        let mut i = DEFAULT_REPORTS;
        for r in readers.iter_mut() {
            while i < REPORTS {
                let (Some(ep), Some(flags), Some(cluster), Some(attr), Some(min_s), Some(max_s), Some(change)) =
                    (r.u8(), r.u8(), r.u16(), r.u16(), r.u16(), r.u16(), r.u32())
                else {
                    break;
                };
                let r = Report { ep, cluster, attr, mfr: flags & 1 != 0, min_s, max_s, change, last_sent: now, ..Report::EMPTY };
                if !served(app, &r) {
                    self.reports_dirty = true;
                    continue;
                }
                self.reports[i] = r;
                i += 1;
            }
        }
    }

    pub(crate) fn reports_take_values(&mut self, app: &mut impl Application) {
        for i in DEFAULT_REPORTS..REPORTS {
            let r = self.reports[i];
            self.reports[i].last = self.report_value(app, &r).map_or(0, |v| v.0);
        }
    }

    pub(crate) fn reports_restarted(&mut self, app: &mut impl Application, now: u32, joined: bool) {
        self.reports_take_values(app);
        if !(joined && app.spreads_reports()) {
            return;
        }
        for r in self.reports.iter_mut().filter(|r| r.active() && r.max_s != 0) {
            let max = ms(r.max_s);
            r.last_sent = now.wrapping_sub(max).wrapping_add(self.hal.random() % max);
        }
    }
}

#[cfg(test)]
mod tests;
