use super::{AttrInfo, Cx, Dest, Event, Holder, PollRate, SendOptions, Status, ZclCommand};
use crate::hal::Hal;
use crate::util::{due, elapsed, Long};

pub const CLUSTER: u16 = 0x0020;
pub const REVISION: u16 = 3;

pub const CHECK_IN_INTERVAL: u16 = 0x0000;
pub const LONG_POLL_INTERVAL: u16 = 0x0001;
pub const SHORT_POLL_INTERVAL: u16 = 0x0002;
pub const FAST_POLL_TIMEOUT: u16 = 0x0003;
pub const CHECK_IN_INTERVAL_MIN: u16 = 0x0004;
pub const LONG_POLL_INTERVAL_MIN: u16 = 0x0005;
pub const FAST_POLL_TIMEOUT_MAX: u16 = 0x0006;

pub const CHECK_IN: u8 = 0x00;
pub const CHECK_IN_RESPONSE: u8 = 0x00;
pub const FAST_POLL_STOP: u8 = 0x01;
pub const SET_LONG_POLL_INTERVAL: u8 = 0x02;
pub const SET_SHORT_POLL_INTERVAL: u8 = 0x03;

pub const MAX_QS: u32 = 0x6E_0000;
pub const LONG_POLL_LOWEST_QS: u32 = 0x04;
pub const QUARTER_MS: u32 = 250;
pub const CHECK_IN_WAIT_MS: u32 = 7_680;
pub const CLIENTS: usize = 4;
pub const RECORD_LEN: usize = 13;

const RECORD_VERSION: u8 = 1;
const T_U16: u8 = 0x21;
const T_U32: u8 = 0x23;

#[doc = include_str!("../../docs/poll-control-attributes.md")]
pub const ATTRIBUTES: [(u16, AttrInfo); 8] = [
    (CHECK_IN_INTERVAL, AttrInfo { ty: T_U32, writable: true, reportable: false }),
    (LONG_POLL_INTERVAL, AttrInfo { ty: T_U32, writable: false, reportable: false }),
    (SHORT_POLL_INTERVAL, AttrInfo { ty: T_U16, writable: false, reportable: false }),
    (FAST_POLL_TIMEOUT, AttrInfo { ty: T_U16, writable: true, reportable: false }),
    (CHECK_IN_INTERVAL_MIN, AttrInfo { ty: T_U32, writable: false, reportable: false }),
    (LONG_POLL_INTERVAL_MIN, AttrInfo { ty: T_U32, writable: false, reportable: false }),
    (FAST_POLL_TIMEOUT_MAX, AttrInfo { ty: T_U16, writable: false, reportable: false }),
    (super::zcl::CLUSTER_REVISION, AttrInfo { ty: T_U16, writable: false, reportable: false }),
];

#[doc = include_str!("../../docs/poll-control-ms.md")]
pub const fn ms(qs: u32) -> u32 {
    qs.saturating_mul(QUARTER_MS)
}

#[doc = include_str!("../../docs/poll-limits.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PollLimits {
    pub check_in_min_qs: u32,
    pub long_poll_min_qs: u32,
    pub fast_poll_timeout_max_qs: u16,
}

#[doc = include_str!("../../docs/poll-intervals.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Intervals {
    pub check_in_qs: u32,
    pub long_qs: u32,
    pub short_qs: u16,
    pub fast_timeout_qs: u16,
}

impl Intervals {
    pub const DEFAULT: Intervals = Intervals { check_in_qs: 0x3840, long_qs: 0x14, short_qs: 0x02, fast_timeout_qs: 0x28 };

    #[doc = include_str!("../../docs/poll-intervals-valid.md")]
    pub const fn valid(&self, limits: &PollLimits) -> bool {
        let Intervals { check_in_qs, long_qs, short_qs, fast_timeout_qs } = *self;
        let check_in = check_in_qs == 0 || (check_in_qs <= MAX_QS && check_in_qs >= limits.check_in_min_qs && check_in_qs >= long_qs);
        let long = long_qs >= LONG_POLL_LOWEST_QS && long_qs <= MAX_QS && long_qs >= limits.long_poll_min_qs && long_qs >= short_qs as u32;
        let fast = fast_timeout_qs >= 1 && fast_timeout_qs <= limits.fast_poll_timeout_max_qs;
        check_in && long && short_qs >= 1 && fast
    }

    pub const fn rate(&self) -> PollRate {
        PollRate { long_ms: ms(self.long_qs), short_ms: ms(self.short_qs as u32) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Request {
    short: u16,
    answered: bool,
    until: Option<u32>,
}

#[doc = include_str!("../../docs/poll-control-state.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PollControl {
    ep: u8,
    limits: PollLimits,
    set: Intervals,
    next_at: u32,
    bound: bool,
    window: Option<u32>,
    unknown: bool,
    requests: [Option<Request>; CLIENTS],
}

#[doc = include_str!("../../docs/poll-control-attributes-fn.md")]
#[inline]
pub fn attributes(each: &mut dyn FnMut(u16, AttrInfo)) {
    for (id, info) in ATTRIBUTES {
        each(id, info);
    }
}

fn later(a: Option<u32>, b: u32) -> Option<u32> {
    match a {
        Some(a) if due(b, a) => Some(b),
        Some(a) => Some(a),
        None => Some(b),
    }
}

impl PollControl {
    #[doc = include_str!("../../docs/poll-control-new.md")]
    pub const fn new(ep: u8, limits: PollLimits) -> PollControl {
        PollControl { ep, limits, set: Intervals::DEFAULT, next_at: 0, bound: false, window: None, unknown: false, requests: [None; CLIENTS] }.with_intervals(Intervals::DEFAULT)
    }

    #[doc = include_str!("../../docs/poll-control-with-intervals.md")]
    pub const fn with_intervals(self, set: Intervals) -> PollControl {
        assert!(set.valid(&self.limits), "ZCL8 3.16.4.2: the intervals hold Check-inInterval >= LongPollInterval >= ShortPollInterval and the device's limits");
        PollControl { set, ..self }
    }

    pub const fn intervals(&self) -> Intervals {
        self.set
    }

    pub const fn limits(&self) -> PollLimits {
        self.limits
    }

    pub const fn next_check_in(&self) -> u32 {
        self.next_at
    }

    #[doc = include_str!("../../docs/poll-control-fast-until.md")]
    pub fn fast_until(&self, now: u32) -> Option<u32> {
        let waiting = self.window.filter(|end| !due(now, *end));
        self.requests.iter().flatten().filter_map(|r| r.until).filter(|u| !due(now, *u)).fold(waiting, later)
    }

    fn waits(&self, now: u32) -> bool {
        self.window.is_some_and(|end| !due(now, end))
    }

    fn all_answered(&self) -> bool {
        !self.unknown && self.requests.iter().flatten().all(|r| r.answered)
    }

    fn settle<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        cx.release(Holder::PollControl);
        if let Some(end) = self.fast_until(now) {
            cx.stay_awake(Holder::PollControl, end.wrapping_sub(now));
        }
    }

    #[doc = include_str!("../../docs/poll-control-start.md")]
    pub fn start<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let now = cx.now();
        self.next_at = now.wrapping_add(ms(self.set.check_in_qs));
        self.bound = cx.has_binding(self.ep, CLUSTER);
        self.window = None;
        self.unknown = false;
        self.requests = [None; CLIENTS];
        cx.set_poll(self.set.rate());
        cx.release(Holder::PollControl);
    }

    #[doc = include_str!("../../docs/poll-control-reset.md")]
    pub fn reset<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.set = Intervals::DEFAULT;
        self.start(cx);
    }

    #[doc = include_str!("../../docs/poll-control-next-deadline.md")]
    pub fn next_deadline(&self, joined: bool) -> Option<u32> {
        (joined && self.bound && self.set.check_in_qs != 0).then_some(self.next_at)
    }

    #[doc = include_str!("../../docs/poll-control-event.md")]
    pub fn event<H: Hal>(&mut self, cx: &mut Cx<'_, H>, event: &Event<'_>) {
        if let Event::Bound { ep, cluster: CLUSTER } = *event {
            if ep == self.ep {
                self.bound = cx.has_binding(self.ep, CLUSTER);
            }
        }
    }

    #[doc = include_str!("../../docs/poll-control-tick.md")]
    pub fn tick<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        if self.set.check_in_qs == 0 || !due(now, self.next_at) {
            return;
        }
        let interval = ms(self.set.check_in_qs);
        let missed = elapsed(now, self.next_at) / interval;
        self.next_at = self.next_at.wrapping_add((missed + 1).wrapping_mul(interval));
        self.bound = cx.has_binding(self.ep, CLUSTER);
        if cx.joined() && self.bound {
            self.check_in(cx, now);
        }
    }

    fn check_in<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        let options = SendOptions { server: true, disable_default_response: true, ..SendOptions::default() };
        if cx.send(self.ep, Dest::Bindings, CLUSTER, CHECK_IN, &[], options).is_err() {
            return;
        }
        let before = self.requests;
        let mut requests: [Option<Request>; CLIENTS] = [None; CLIENTS];
        let mut unknown = false;
        for node in cx.bound_nodes(self.ep, CLUSTER) {
            let Some(short) = node else {
                unknown = true;
                continue;
            };
            if requests.iter().flatten().any(|r| r.short == short) {
                continue;
            }
            let until = before.iter().flatten().find(|r| r.short == short).and_then(|r| r.until).filter(|u| !due(now, *u));
            match requests.iter().position(Option::is_none) {
                Some(i) => requests[i] = Some(Request { short, answered: false, until }),
                None => unknown = true,
            }
        }
        self.requests = requests;
        self.unknown = unknown;
        self.window = Some(now.wrapping_add(CHECK_IN_WAIT_MS));
        self.settle(cx, now);
    }

    #[doc = include_str!("../../docs/poll-control-command.md")]
    pub fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>) -> Option<Status> {
        if c.to_client || c.mfr.is_some() || c.cluster != CLUSTER {
            return Some(Status::UNSUP_COMMAND);
        }
        let now = cx.now();
        Some(match (c.id, c.payload) {
            (CHECK_IN_RESPONSE, &[start, lo, hi, ..]) => self.check_in_response(cx, now, c.src, start, u16::from_le_bytes([lo, hi])),
            (FAST_POLL_STOP, _) => self.fast_poll_stop(cx, now, c.src),
            (SET_LONG_POLL_INTERVAL, &[a, b, d, e, ..]) => self.set(cx, Intervals { long_qs: u32::from_le_bytes([a, b, d, e]), ..self.set }),
            (SET_SHORT_POLL_INTERVAL, &[lo, hi, ..]) => self.set(cx, Intervals { short_qs: u16::from_le_bytes([lo, hi]), ..self.set }),
            (CHECK_IN_RESPONSE | SET_LONG_POLL_INTERVAL | SET_SHORT_POLL_INTERVAL, _) => return None,
            _ => Status::UNSUP_COMMAND,
        })
    }

    fn check_in_response<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32, src: u16, start: u8, timeout_qs: u16) -> Status {
        if !cx.bound_to(self.ep, CLUSTER, src) || !self.waits(now) {
            return Status::FAILURE;
        }
        let start = match start {
            0 => false,
            1 => true,
            _ => return Status::INVALID_FIELD,
        };
        if start && timeout_qs > self.limits.fast_poll_timeout_max_qs {
            return Status::INVALID_FIELD;
        }
        let Some(slot) = self.requests.iter().position(|r| r.is_some_and(|r| r.short == src)).or_else(|| self.requests.iter().position(Option::is_none)) else {
            return Status::FAILURE;
        };
        let qs = if timeout_qs == 0 { self.set.fast_timeout_qs } else { timeout_qs };
        let until = start.then(|| now.wrapping_add(ms(qs as u32)));
        self.requests[slot] = Some(Request { short: src, answered: true, until });
        if self.all_answered() {
            self.window = None;
        }
        self.settle(cx, now);
        Status::SUCCESS
    }

    fn fast_poll_stop<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32, src: u16) -> Status {
        if !cx.bound_to(self.ep, CLUSTER, src) {
            return Status::FAILURE;
        }
        let active = |r: &Request| r.until.is_some_and(|u| !due(now, u));
        let Some(mine) = self.requests.iter_mut().flatten().find(|r| r.short == src && active(r)) else {
            return Status::FAILURE;
        };
        mine.until = None;
        let others = self.requests.iter().flatten().any(active);
        self.settle(cx, now);
        match others {
            true => Status::FAILURE,
            false => Status::SUCCESS,
        }
    }

    fn set<H: Hal>(&mut self, cx: &mut Cx<'_, H>, to: Intervals) -> Status {
        if !to.valid(&self.limits) {
            return Status::INVALID_VALUE;
        }
        self.set = to;
        cx.set_poll(to.rate());
        Status::SUCCESS
    }

    fn with(&self, id: u16, value: &[u8]) -> Option<Intervals> {
        match (id, value) {
            (CHECK_IN_INTERVAL, &[a, b, c, d, ..]) => Some(Intervals { check_in_qs: u32::from_le_bytes([a, b, c, d]), ..self.set }),
            (FAST_POLL_TIMEOUT, &[lo, hi, ..]) => Some(Intervals { fast_timeout_qs: u16::from_le_bytes([lo, hi]), ..self.set }),
            _ => None,
        }
    }

    #[doc = include_str!("../../docs/poll-control-read.md")]
    pub fn read(&self, id: u16, out: &mut Long) -> Status {
        match id {
            CHECK_IN_INTERVAL => out.u32(self.set.check_in_qs),
            LONG_POLL_INTERVAL => out.u32(self.set.long_qs),
            SHORT_POLL_INTERVAL => out.u16(self.set.short_qs),
            FAST_POLL_TIMEOUT => out.u16(self.set.fast_timeout_qs),
            CHECK_IN_INTERVAL_MIN => out.u32(self.limits.check_in_min_qs),
            LONG_POLL_INTERVAL_MIN => out.u32(self.limits.long_poll_min_qs),
            FAST_POLL_TIMEOUT_MAX => out.u16(self.limits.fast_poll_timeout_max_qs),
            super::zcl::CLUSTER_REVISION => out.u16(REVISION),
            _ => return Status::UNSUPPORTED_ATTRIBUTE,
        }
        Status::SUCCESS
    }

    #[doc = include_str!("../../docs/poll-control-check.md")]
    pub fn check(&self, id: u16, value: &[u8]) -> Status {
        match self.with(id, value) {
            None => Status::READ_ONLY,
            Some(to) if to.valid(&self.limits) => Status::SUCCESS,
            Some(_) => Status::INVALID_VALUE,
        }
    }

    #[doc = include_str!("../../docs/poll-control-write.md")]
    pub fn write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, id: u16, value: &[u8]) {
        let Some(to) = self.with(id, value) else {
            return;
        };
        if self.set(cx, to) == Status::SUCCESS && id == CHECK_IN_INTERVAL {
            self.next_at = cx.now().wrapping_add(ms(to.check_in_qs));
        }
    }

    #[doc = include_str!("../../docs/poll-control-record.md")]
    pub fn record(&self) -> [u8; RECORD_LEN] {
        let Intervals { check_in_qs, long_qs, short_qs, fast_timeout_qs } = self.set;
        let [c0, c1, c2, c3] = check_in_qs.to_le_bytes();
        let [l0, l1, l2, l3] = long_qs.to_le_bytes();
        let [s0, s1] = short_qs.to_le_bytes();
        let [f0, f1] = fast_timeout_qs.to_le_bytes();
        [RECORD_VERSION, c0, c1, c2, c3, l0, l1, l2, l3, s0, s1, f0, f1]
    }

    #[doc = include_str!("../../docs/poll-control-restore.md")]
    pub fn restore(&mut self, record: &[u8]) -> bool {
        let &[RECORD_VERSION, c0, c1, c2, c3, l0, l1, l2, l3, s0, s1, f0, f1] = record else {
            return false;
        };
        let set = Intervals {
            check_in_qs: u32::from_le_bytes([c0, c1, c2, c3]),
            long_qs: u32::from_le_bytes([l0, l1, l2, l3]),
            short_qs: u16::from_le_bytes([s0, s1]),
            fast_timeout_qs: u16::from_le_bytes([f0, f1]),
        };
        if !set.valid(&self.limits) {
            return false;
        }
        self.set = set;
        true
    }
}
