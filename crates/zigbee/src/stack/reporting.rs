use super::deadline::soonest;
use super::diag;
use super::objects::T_SINGLE;
use super::{Application, Attr, Core, Cx, ReportDefault};
use crate::hal::{Hal, NvItem};
use crate::util::{due, elapsed, le, Long, Reader};

pub(crate) const DEFAULT_REPORTS: usize = 3;
pub(crate) const CONFIGURED_REPORTS: usize = 11;
pub(crate) const REPORTS: usize = DEFAULT_REPORTS + CONFIGURED_REPORTS;
const REPORTS_VERSION: u8 = 1;
const REPORT_LEN: usize = 14;
const REPORTS_LEN: usize = 155;
const _: () = assert!(REPORTS_LEN == 1 + CONFIGURED_REPORTS * REPORT_LEN && REPORTS_LEN <= super::nv::ITEM_MAX, "the configured reports fit one record");
const NEVER: u16 = 0xFFFF;
pub(crate) const TICK_MS: u32 = 1000;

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
}

impl Report {
    pub(crate) const EMPTY: Report = Report { ep: 0, cluster: 0, attr: 0, mfr: false, min_s: 0, max_s: 0, change: 0, last: 0, last_sent: 0 };

    fn of(d: &ReportDefault) -> Report {
        Report { ep: d.at.ep, cluster: d.at.cluster, attr: d.at.id, mfr: d.at.mfr.is_some(), min_s: d.min_s, max_s: d.max_s, change: d.change, ..Report::EMPTY }
    }

    fn is(&self, ep: u8, cluster: u16, attr: u16, mfr: bool) -> bool {
        (self.ep, self.cluster, self.attr, self.mfr) == (ep, cluster, attr, mfr)
    }

    pub(crate) fn deadline(&self, now: u32, value: Option<u16>) -> Option<u32> {
        let changed = value.is_none_or(|value| (value as u32).abs_diff(self.last) >= self.change.max(1));
        let after = |seconds: u16| self.last_sent.wrapping_add(seconds as u32 * 1000);
        let periodic = (self.max_s != 0).then(|| after(self.max_s));
        let on_change = changed.then(|| after(self.min_s));
        soonest(now, [periodic, on_change].into_iter().flatten().filter(|_| self.max_s != NEVER))
    }
}

fn served(app: &impl Application, r: &Report) -> bool {
    super::zcl::clusters_of(app, r.ep).contains(&r.cluster)
}

impl<H: Hal> Core<H> {
    pub(crate) fn report_value(&mut self, app: &mut impl Application, r: &Report) -> Option<(u32, u8)> {
        #[cfg(feature = "sense")]
        if r.ep == super::aps::ENDPOINT && !r.mfr && self.sense_reportable(r.cluster, r.attr) {
            return Some(((self.sense_lines_on() != 0) as u32, super::objects::T_BITMAP8));
        }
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

    pub(crate) fn report_configure(&mut self, app: &mut impl Application, ep: u8, cluster: u16, attr: u16, mfr: bool, min_s: u16, max_s: u16, change: u32) -> Option<()> {
        let at = self.reports.iter().position(|r| r.is(ep, cluster, attr, mfr));
        if let Some(i) = at.filter(|i| *i < DEFAULT_REPORTS) {
            let r = &mut self.reports[i];
            (r.min_s, r.max_s, r.change) = match self.report_defaults.get(i) {
                Some(d) if (min_s, max_s) == (NEVER, 0) => (d.min_s, d.max_s, d.change),
                _ => (min_s, max_s, change),
            };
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
        let mut r = Report { ep, cluster, attr, mfr, min_s, max_s, change, last: 0, last_sent: now };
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
            *r = Report { last: r.last, last_sent: r.last_sent, ..d };
        }
    }

    pub(crate) fn report_check(&mut self, app: &mut impl Application, i: usize, now: u32) {
        let r = self.reports[i];
        if r.ep == 0 || r.max_s == NEVER {
            return;
        }
        let since = elapsed(now, r.last_sent);
        if since < r.min_s as u32 * 1000 {
            return;
        }
        let (Some((value, ty)), Some(profile)) = (self.report_value(app, &r), super::zcl::profile_of(app, r.ep)) else {
            return;
        };
        let changed = match ty {
            T_SINGLE => {
                let (a, b) = (f32::from_bits(value), f32::from_bits(r.last));
                let d = (a - b).abs();
                let step = f32::from_bits(r.change);
                a != b && d >= step.max(0.0)
            }
            _ => value != r.last && value.wrapping_sub(r.last).min(r.last.wrapping_sub(value)) >= r.change.max(1),
        };
        let periodic = r.max_s != 0 && since >= r.max_s as u32 * 1000;
        if !(changed || periodic) {
            return;
        }
        self.reports[i].last_sent = now;
        self.reports[i].last = value; crate::fwlog!(self.hal, report(r.ep, r.cluster, r.attr, value));
        self.send_report(r.ep, profile, r.cluster, r.mfr, r.attr, ty, value);
    }

    pub(crate) fn report_timers(&mut self, app: &mut impl Application, now: u32) {
        if self.reports_dirty {
            self.reports_dirty = false;
            self.store_reports();
        }
        let tick = self.reports_configured() && due(now, self.report_at);
        if tick {
            self.report_at = now.wrapping_add(TICK_MS);
        }
        for i in 0..REPORTS {
            if tick || i < DEFAULT_REPORTS {
                self.report_check(app, i, now);
            }
        }
    }

    fn reports_configured(&self) -> bool {
        self.reports[DEFAULT_REPORTS..].iter().any(|r| r.ep != 0)
    }

    pub(crate) fn report_deadline(&self, app: &impl Application, now: u32) -> Option<u32> {
        let defaults = self.reports[..DEFAULT_REPORTS].iter().filter(|r| served(app, r));
        let due = defaults.filter_map(|r| r.deadline(now, app.reported(self.report_attr(r))));
        soonest(now, due.chain(self.reports_configured().then_some(self.report_at)))
    }

    pub(crate) fn store_reports(&mut self) {
        let mut b = [0u8; REPORTS_LEN];
        b[0] = REPORTS_VERSION;
        let mut n = 1;
        for r in self.reports[DEFAULT_REPORTS..].iter().filter(|r| r.ep != 0) {
            b[n] = r.ep;
            b[n + 1] = r.mfr as u8;
            b[n + 2..n + 4].copy_from_slice(&r.cluster.to_le_bytes());
            b[n + 4..n + 6].copy_from_slice(&r.attr.to_le_bytes());
            b[n + 6..n + 8].copy_from_slice(&r.min_s.to_le_bytes());
            b[n + 8..n + 10].copy_from_slice(&r.max_s.to_le_bytes());
            b[n + 10..n + 14].copy_from_slice(&r.change.to_le_bytes());
            n += REPORT_LEN;
        }
        self.nv_put(NvItem::Reports, &b[..n]);
    }

    pub(crate) fn load_reports(&mut self, now: u32) {
        let mut raw = [0u8; REPORTS_LEN];
        let Some(len) = self.hal.nv_load(NvItem::Reports.into(), &mut raw) else {
            return;
        };
        let mut r = Reader::new(&raw[..len.min(raw.len())]);
        if r.u8() != Some(REPORTS_VERSION) {
            return;
        }
        for slot in self.reports[DEFAULT_REPORTS..].iter_mut() {
            let (Some(ep), Some(flags), Some(cluster), Some(attr), Some(min_s), Some(max_s), Some(change)) =
                (r.u8(), r.u8(), r.u16(), r.u16(), r.u16(), r.u16(), r.u32())
            else {
                break;
            };
            *slot = Report { ep, cluster, attr, mfr: flags & 1 != 0, min_s, max_s, change, last: 0, last_sent: now };
        }
    }

    pub(crate) fn reports_take_values(&mut self, app: &mut impl Application) {
        for i in DEFAULT_REPORTS..REPORTS {
            let r = self.reports[i];
            self.reports[i].last = self.report_value(app, &r).map_or(0, |v| v.0);
        }
    }
}
