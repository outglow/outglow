use super::app::endpoints;
use super::bdb::CommissioningStatus;
use super::deadline::soonest;
use super::zcl::{self, IDENTIFY};
use super::{Application, Binding, Core, Cx, Endpoint, Event, State, BINDINGS};
use crate::hal::Hal;
use crate::nwk;
use crate::util::{due, Buf, Reader};

pub const RESPONDENTS: usize = 4;
pub const QUERY_WINDOW_MS: u32 = 4_000;
pub const ZDO_WAIT_MS: u32 = 5_000;
pub const NOT_BOUND: [u16; 6] = [zcl::BASIC, IDENTIFY, zcl::GROUPS_CLUSTER, zcl::SCENES_CLUSTER, super::ota::OTA, zcl::TOUCHLINK];

const IEEE_ADDR_REQ: u16 = 0x0001;
const SIMPLE_DESC_REQ: u16 = 0x0004;
const ZDO_RESPONSE: u16 = 0x8000;
const PROFILE_ZDO: u16 = 0x0000;
const IDENTIFY_QUERY: u8 = 0x01;
#[cfg(feature = "groups")]
const ADD_GROUP: u8 = 0x00;
const FC_TO_SERVER: u8 = 0x01;
const ZDO_SUCCESS: u8 = 0x00;

#[doc = include_str!("../../docs/finding-binding-fits.md")]
pub const fn fits(e: &Endpoint) -> bool {
    bound_clusters(e.in_clusters) + bound_clusters(e.out_clusters) <= BINDINGS
}

const fn bound_clusters(list: &[u16]) -> usize {
    let (mut i, mut n) = (0, 0);
    while i < list.len() {
        if bindable(list[i]) {
            n += 1;
        }
        i += 1;
    }
    n
}

const fn bindable(cluster: u16) -> bool {
    let mut i = 0;
    while i < NOT_BOUND.len() {
        if NOT_BOUND[i] == cluster {
            return false;
        }
        i += 1;
    }
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Start,
    Querying,
    Describing,
    Described,
    Addressing,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct FindBind {
    phase: Phase,
    ep: u8,
    group: Option<u16>,
    profile: u16,
    ins: &'static [u16],
    outs: &'static [u16],
    seq: u8,
    until: u32,
    respondents: [(u16, u8); RESPONDENTS],
    found: u8,
    next: u8,
    matched: [u16; BINDINGS],
    matches: u8,
    overflow: bool,
}

impl FindBind {
    pub(crate) const fn new() -> FindBind {
        FindBind {
            phase: Phase::Idle,
            ep: 0,
            group: None,
            profile: 0,
            ins: &[],
            outs: &[],
            seq: 0,
            until: 0,
            respondents: [(0, 0); RESPONDENTS],
            found: 0,
            next: 0,
            matched: [0; BINDINGS],
            matches: 0,
            overflow: false,
        }
    }

    pub(crate) fn active(&self) -> bool {
        self.phase != Phase::Idle
    }

    #[cfg(test)]
    pub(crate) const fn querying(ep: u8, until: u32) -> FindBind {
        FindBind { phase: Phase::Querying, ep, until, ..FindBind::new() }
    }

    #[cfg(test)]
    pub(crate) const fn describing(ep: u8, until: u32) -> FindBind {
        FindBind { phase: Phase::Describing, ep, until, respondents: [(0x4444, 7); RESPONDENTS], found: 2, ..FindBind::new() }
    }

    #[cfg(test)]
    pub(crate) const fn starting(ep: u8) -> FindBind {
        FindBind { phase: Phase::Start, ep, ..FindBind::new() }
    }

    #[cfg(test)]
    pub(crate) const fn described(ep: u8) -> FindBind {
        FindBind { phase: Phase::Described, ep, respondents: [(0x0000, 1); RESPONDENTS], found: 1, ..FindBind::new() }
    }

    #[cfg(test)]
    pub(crate) const fn addressing(ep: u8, until: u32) -> FindBind {
        FindBind { phase: Phase::Addressing, until, ..FindBind::described(ep) }
    }

    pub(crate) fn reset(&mut self) {
        self.phase = Phase::Idle;
    }

    fn respondent(&self) -> (u16, u8) {
        self.respondents[self.next as usize]
    }

    fn matched(&mut self, cluster: u16) {
        if !bindable(cluster) || self.matched[..self.matches as usize].contains(&cluster) {
            return;
        }
        match self.matched.get_mut(self.matches as usize) {
            Some(slot) => {
                *slot = cluster;
                self.matches += 1;
            }
            None => self.overflow = true,
        }
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn fb_start(&mut self, ep: u8, group: Option<u16>) {
        if !self.is_on_a_network() {
            self.fb_finish(CommissioningStatus::NotOnANetwork);
            return;
        }
        if self.fb.active() {
            return;
        }
        self.bdb.status = CommissioningStatus::InProgress;
        self.fb = FindBind { phase: Phase::Start, ep, group, ..FindBind::new() };
    }

    fn fb_finish(&mut self, status: CommissioningStatus) {
        self.fb.phase = Phase::Idle;
        self.bdb.status = status;
        self.bdb.finished = Some(status);
    }

    fn fb_wait(&mut self, phase: Phase, ms: u32) {
        let now = self.hal.now_ms();
        self.fb.phase = phase;
        self.fb.until = now.wrapping_add(ms);
        self.expect_answer(now);
    }

    pub(crate) fn fb_respondent(&mut self, ep: u8, seq: u8, src: u16, src_ep: u8) -> bool {
        let fb = &mut self.fb;
        if fb.phase != Phase::Querying || ep != fb.ep || seq != fb.seq {
            return false;
        }
        let found = &fb.respondents[..fb.found as usize];
        if !found.contains(&(src, src_ep)) && (fb.found as usize) < RESPONDENTS {
            fb.respondents[fb.found as usize] = (src, src_ep);
            fb.found += 1;
        }
        true
    }

    pub(crate) fn fb_zdo_response(&mut self, src: u16, cluster: u16, seq: u8, mut r: Reader) -> Option<()> {
        if !matches!(self.fb.phase, Phase::Describing | Phase::Addressing) || seq != self.fb.seq || src != self.fb.respondent().0 {
            return None;
        }
        let status = r.u8()?;
        match (cluster, self.fb.phase) {
            (c, Phase::Describing) if c == SIMPLE_DESC_REQ | ZDO_RESPONSE => {
                if status != ZDO_SUCCESS {
                    self.fb.until = self.hal.now_ms();
                    return None;
                }
                let (of, _len, ep) = (r.u16()?, r.u8()?, r.u8()?);
                if (of, ep) != self.fb.respondent() {
                    return None;
                }
                r.skip(5)?;
                let (ins, outs) = (self.fb.ins, self.fb.outs);
                for ours in [outs, ins] {
                    for _ in 0..r.u8()? {
                        let cluster = r.u16()?;
                        if ours.contains(&cluster) {
                            self.fb.matched(cluster);
                        }
                    }
                }
                self.fb.phase = Phase::Described;
            }
            (c, Phase::Addressing) if c == IEEE_ADDR_REQ | ZDO_RESPONSE && status == ZDO_SUCCESS => {
                let (ext, short) = (r.u64()?, r.u16()?);
                if short == src {
                    self.learn_address(ext, short);
                }
            }
            _ => {}
        }
        Some(())
    }

    fn fb_ext_of(&self, short: u16) -> Option<u64> {
        let tc = (short == 0x0000 && self.nib.tc_ext != super::NO_TRUST_CENTER).then_some(self.nib.tc_ext);
        let mapped = || self.addr_map.iter().find(|e| e.1 == short).map(|e| e.0);
        tc.or_else(|| self.ext_of(short)).or_else(mapped)
    }

    pub(crate) fn fb_timers(&mut self, app: &mut impl Application, now: u32) {
        if self.state != State::Up {
            return;
        }
        match self.fb.phase {
            Phase::Idle => {}
            Phase::Start => self.fb_query(app),
            Phase::Querying if due(now, self.fb.until) => match self.fb.found {
                0 => self.fb_finish(CommissioningStatus::NoIdentifyQueryResponse),
                _ => self.fb_describe(),
            },
            Phase::Describing if due(now, self.fb.until) => self.fb_advance(),
            Phase::Described => match self.fb_target() {
                Some(dst) => self.fb_bind(app, dst),
                None => self.fb_ask_address(),
            },
            Phase::Addressing => match self.fb_target() {
                Some(dst) => self.fb_bind(app, dst),
                None if due(now, self.fb.until) => self.fb_advance(),
                None => {}
            },
            Phase::Querying | Phase::Describing => {}
        }
    }

    pub(crate) fn fb_deadline(&self, now: u32) -> Option<u32> {
        let at = match self.fb.phase {
            Phase::Idle => return None,
            Phase::Start | Phase::Described => now,
            Phase::Addressing if self.fb_target().is_some() => now,
            Phase::Querying | Phase::Describing | Phase::Addressing => self.fb.until,
        };
        soonest(now, [at])
    }

    fn fb_query(&mut self, app: &impl Application) {
        let Some(e) = endpoints(app).find(|e| e.id == self.fb.ep) else {
            self.fb_finish(CommissioningStatus::NoIdentifyQueryResponse);
            return;
        };
        (self.fb.profile, self.fb.ins, self.fb.outs) = (e.profile, e.in_clusters, e.out_clusters);
        let seq = self.fb_zcl_seq();
        self.fb.seq = seq;
        self.aps_data(nwk::BROADCAST_ALL, 0xFF, IDENTIFY, e.profile, e.id, &[FC_TO_SERVER, seq, IDENTIFY_QUERY]);
        self.fb_wait(Phase::Querying, QUERY_WINDOW_MS);
    }

    fn fb_describe(&mut self) {
        let (short, ep) = self.fb.respondent();
        let seq = self.next_zdo_seq();
        (self.fb.seq, self.fb.matches, self.fb.overflow) = (seq, 0, false);
        let mut p = Buf::new();
        p.u8(seq);
        p.u16(short);
        p.u8(ep);
        self.aps_data(short, 0, SIMPLE_DESC_REQ, PROFILE_ZDO, 0, p.as_slice());
        self.fb_wait(Phase::Describing, ZDO_WAIT_MS);
    }

    fn fb_ask_address(&mut self) {
        let short = self.fb.respondent().0;
        let seq = self.next_zdo_seq();
        self.fb.seq = seq;
        let mut p = Buf::new();
        p.u8(seq);
        p.u16(short);
        p.bytes(&[0, 0]);
        self.aps_data(short, 0, IEEE_ADDR_REQ, PROFILE_ZDO, 0, p.as_slice());
        self.fb_wait(Phase::Addressing, ZDO_WAIT_MS);
    }

    fn fb_advance(&mut self) {
        self.fb.next += 1;
        match self.fb.next < self.fb.found {
            true => self.fb_describe(),
            false => self.fb_finish(CommissioningStatus::Success),
        }
    }

    fn fb_target(&self) -> Option<(bool, u64)> {
        match self.fb.group {
            Some(group) if cfg!(feature = "groups") => Some((true, group as u64)),
            _ => self.fb_ext_of(self.fb.respondent().0).map(|ext| (false, ext)),
        }
    }

    fn fb_bind(&mut self, app: &mut impl Application, (group, dst): (bool, u64)) {
        let (ep, dst_ep) = (self.fb.ep, self.fb.respondent().1);
        let mut bound = false;
        for i in 0..self.fb.matches as usize {
            let cluster = self.fb.matched[i];
            let entry = Binding { used: true, src_ep: ep, cluster, group, dst, dst_ep: if group { 0 } else { dst_ep } };
            match self.binding_add(app, entry) {
                None => return self.fb_finish(CommissioningStatus::BindingTableFull),
                Some(new) => {
                    bound = true;
                    if new {
                        app.event(&mut Cx::new(self), Event::Bound { ep, cluster });
                    }
                }
            }
        }
        if self.fb.overflow {
            return self.fb_finish(CommissioningStatus::BindingTableFull);
        }
        if group && bound {
            self.fb_add_group(dst as u16);
        }
        self.fb_advance();
    }

    #[cfg(feature = "groups")]
    fn fb_add_group(&mut self, group: u16) {
        let (short, ep) = self.fb.respondent();
        let seq = self.fb_zcl_seq();
        let g = group.to_le_bytes();
        self.aps_data(short, ep, zcl::GROUPS_CLUSTER, self.fb.profile, self.fb.ep, &[FC_TO_SERVER, seq, ADD_GROUP, g[0], g[1], 0]);
    }

    #[cfg(not(feature = "groups"))]
    fn fb_add_group(&mut self, _group: u16) {}

    fn fb_zcl_seq(&mut self) -> u8 {
        self.zcl_seq = self.zcl_seq.wrapping_add(1);
        self.zcl_seq
    }
}
