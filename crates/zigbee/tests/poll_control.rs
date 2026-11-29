#![cfg(feature = "poll-control")]

use crate::application::Rig;
use crate::sim::*;
use zigbee::hal::{AppItem, Hal};
use zigbee::mac::{self, Role};
use zigbee::nwk;
use zigbee::stack::poll_control::{self as pc, Intervals, PollControl, PollLimits, CHECK_IN_WAIT_MS};
use zigbee::stack::{Application, Attr, AttrInfo, CommissioningStatus, Cx, Endpoint, Event, Holder, NodeInfo, PollRate, Stack, State, Status, ZclCommand};
use zigbee::util::Long;

const EP: u8 = 1;
const POLL: u16 = pc::CLUSTER;
const OTHER_CLUSTER: u16 = 0xFC01;
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: 0x0104, device_id: 0x0302, device_version: 0, in_clusters: &[POLL, OTHER_CLUSTER], out_clusters: &[POLL] }];
const RECORD: AppItem = AppItem::new(20);
const LIMITS: PollLimits = PollLimits { check_in_min_qs: 40, long_poll_min_qs: 8, fast_poll_timeout_max_qs: 120 };
const SET: Intervals = Intervals { check_in_qs: 80, long_qs: 20, short_qs: 2, fast_timeout_qs: 16 };
const CHECK_IN_MS: u32 = 20_000;
const LONG_MS: u32 = 5_000;
const SHORT_MS: u32 = 500;
const DEVICE_EXT: u64 = 0x00124B00_0000_5A20;
const COORDINATOR: u16 = 0x0000;
const OTHER: u16 = 0x6B6B;
const OTHER_EXT: u64 = 0x00124B00_0000_6B6B;
const STRANGER: u16 = 0x7C7C;
const GROUP: u16 = 0x2B2B;
const FAILURE: u8 = 0x01;
const INVALID_FIELD: u8 = 0x85;
const INVALID_VALUE: u8 = 0x87;
const T_U16: u8 = 0x21;
const T_U32: u8 = 0x23;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Heard {
    at: u32,
    src: u16,
    id: u8,
    status: Option<Status>,
}

struct Device {
    poll: PollControl,
    heard: Vec<Heard>,
    stored: usize,
}

impl Device {
    fn new() -> Device {
        Device { poll: PollControl::new(EP, LIMITS).with_intervals(SET), heard: Vec::new(), stored: 0 }
    }

    fn store<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        cx.nv_store(RECORD, &self.poll.record());
        self.stored += 1;
    }
}

impl Application for Device {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if (ep, cluster, mfr) == (EP, POLL, None) {
            pc::attributes(each);
        }
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        assert_eq!(self.poll.read(at.id, out), Status::SUCCESS, "{at:?}");
    }

    fn check(&self, at: Attr, value: &[u8]) -> Status {
        self.poll.check(at.id, value)
    }

    fn write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, value: &[u8]) {
        self.poll.write(cx, at.id, value);
        self.store(cx);
    }

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        let before = self.poll.record();
        let at = cx.now();
        let status = self.poll.command(cx, c);
        self.heard.push(Heard { at, src: c.src, id: c.id, status });
        if self.poll.record() != before {
            self.store(cx);
        }
        status
    }

    fn tick<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        self.poll.tick(cx, now);
    }

    fn next_deadline(&self, _now: u32, joined: bool) -> Option<u32> {
        self.poll.next_deadline(joined)
    }

    fn event<H: Hal>(&mut self, cx: &mut Cx<'_, H>, event: Event<'_>) {
        self.poll.event(cx, &event);
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, _joined: bool) {
        let mut record = [0u8; pc::RECORD_LEN];
        if let Some(n) = cx.nv_load(RECORD, &mut record) {
            self.poll.restore(&record[..n]);
        }
        self.poll.start(cx);
    }

    fn factory_reset<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.poll.reset(cx);
    }
}

type Dev = Rig<Device>;

fn node() -> NodeInfo {
    NodeInfo { role: Role::EndDevice { rx_on_when_idle: false }, mains_powered: false, ..IDENTITY }
}

fn run_until(rig: &mut Dev, most_ms: u32, what: &str, done: impl Fn(&Dev) -> bool) {
    for _ in 0..most_ms {
        if done(rig) {
            return;
        }
        rig.run(1);
    }
    assert!(done(rig), "{what} within {most_ms} ms");
}

fn zdo(rig: &mut Dev, cluster: u16, payload: &[u8]) -> Vec<u8> {
    let short = rig.short();
    let before = rig.net.coord.zdo_rx.len();
    rig.net.coord.zdo(short, cluster, payload);
    run_until(rig, 2 * LONG_MS, "a ZDO response", |rig| rig.net.coord.zdo_rx[before..].iter().any(|(s, c, _)| *s == short && *c == cluster | 0x8000));
    rig.net.coord.last_zdo(short, cluster | 0x8000).unwrap()[1..].to_vec()
}

fn bind(rig: &mut Dev, ext: u64) -> u8 {
    binding(rig, 0x0021, ext)
}

fn binding(rig: &mut Dev, req: u16, ext: u64) -> u8 {
    let mut p = DEVICE_EXT.to_le_bytes().to_vec();
    p.push(EP);
    p.extend_from_slice(&POLL.to_le_bytes());
    p.push(3);
    p.extend_from_slice(&ext.to_le_bytes());
    p.push(1);
    zdo(rig, req, &p)[0]
}

fn bind_group(rig: &mut Dev, group: u16) -> u8 {
    let mut p = DEVICE_EXT.to_le_bytes().to_vec();
    p.push(EP);
    p.extend_from_slice(&POLL.to_le_bytes());
    p.push(1);
    p.extend_from_slice(&group.to_le_bytes());
    zdo(rig, 0x0021, &p)[0]
}

fn introduce(rig: &mut Dev, short: u16, ext: u64) {
    let mut p = short.to_le_bytes().to_vec();
    p.extend_from_slice(&ext.to_le_bytes());
    p.push(0x80);
    let dst = rig.short();
    rig.net.coord.zdo(dst, 0x0013, &p);
    rig.run(2 * LONG_MS);
}

fn device_with(app: Device, clients: &[u64], group: bool) -> Dev {
    let mut net = Net::new();
    net.coord.holds_for_sleepy = true;
    let port = net.air.borrow_mut().add_port(DEVICE_EXT);
    let hal = crate::sim::rig::hal(&net, port);
    let stack = Stack::with(hal, node(), |_| app);
    let mut rig = Rig { net, port, stack, seq: 0x80 };
    run_until(&mut rig, 30_000, "the sleepy end device joined", |rig| rig.stack.state() == State::Up && rig.stack.commissioning_status() == CommissioningStatus::Success);
    for &ext in clients {
        if ext == OTHER_EXT {
            introduce(&mut rig, OTHER, OTHER_EXT);
        }
        assert_eq!(bind(&mut rig, ext), 0x00, "bound to {ext:#x}");
    }
    if group {
        assert_eq!(bind_group(&mut rig, GROUP), 0x00);
    }
    rig.stack.release(Holder::Commissioning);
    run_until(&mut rig, 20_000, "the fast polling after the join ended", |rig| rig.stack.fast_poll_until(rig.net.now()).is_none());
    rig.stack.app_mut().heard.clear();
    rig
}

fn device(clients: &[u64]) -> Dev {
    device_with(Device::new(), clients, false)
}

fn polls(rig: &Dev, since: u32) -> Vec<u32> {
    let air = rig.net.air.borrow();
    let sent = air.log.iter().filter(|e| e.1 == rig.port && e.0 >= since).filter_map(|(at, _, f)| mac::Header::parse(f).map(|(h, off)| (*at, h, f.get(off).copied())));
    sent.filter(|(_, h, cmd)| h.frame_type == mac::FRAME_CMD && *cmd == Some(mac::CMD_DATA_REQ)).map(|(at, _, _)| at).collect()
}

fn gaps(at: &[u32]) -> Vec<u32> {
    at.windows(2).map(|w| w[1] - w[0]).collect()
}

struct Zcl {
    at: u32,
    dst: u16,
    cluster: u16,
    zcl: Vec<u8>,
}

fn sent(rig: &Dev, since: u32) -> Vec<Zcl> {
    let mut seqs = Vec::new();
    let mut out = Vec::new();
    for (at, _, h, p) in rig.net.timed_nwk_sent_by(rig.port, since) {
        if h.frame_type != nwk::FRAME_DATA || h.src != rig.short() || p.first().is_none_or(|fc| fc & 3 != 0) || seqs.contains(&h.seq) {
            continue;
        }
        let at_cluster = if p[0] & 0x0C == 0x0C { 3 } else { 2 };
        if p.len() < at_cluster + 6 || u16::from_le_bytes([p[at_cluster + 2], p[at_cluster + 3]]) != 0x0104 {
            continue;
        }
        seqs.push(h.seq);
        out.push(Zcl { at, dst: h.dst, cluster: u16::from_le_bytes([p[at_cluster], p[at_cluster + 1]]), zcl: p[at_cluster + 6..].to_vec() });
    }
    out
}

fn check_ins(rig: &Dev, since: u32) -> Vec<(u32, u16)> {
    sent(rig, since).into_iter().filter(|f| f.cluster == POLL && f.zcl.len() == 3 && f.zcl[0] == 0x19 && f.zcl[2] == pc::CHECK_IN).map(|f| (f.at, f.dst)).collect()
}

fn next_check_in(rig: &mut Dev) -> u32 {
    let at = rig.stack.app().poll.next_check_in();
    let now = rig.net.now();
    assert!(at > now, "the check-in at {at} is ahead of {now}");
    rig.run(at - now + 1);
    assert!(!check_ins(rig, at).is_empty(), "a check-in at {at}");
    at
}

fn from(rig: &mut Dev, src: u16, zcl: &[u8]) {
    let aps = rig.net.coord.aps_frame(0x40, EP, POLL, 0x0104, 1, zcl);
    let mut h = rig.net.coord.header(nwk::FRAME_DATA, rig.short(), 30);
    h.src = src;
    rig.net.coord.nwk_send(h, &aps, None);
}

fn ask(rig: &mut Dev, src: u16, cmd: u8, payload: &[u8]) -> Heard {
    rig.seq = rig.seq.wrapping_add(1);
    let mut zcl = vec![0x01, rig.seq, cmd];
    zcl.extend_from_slice(payload);
    let before = rig.stack.app().heard.len();
    from(rig, src, &zcl);
    run_until(rig, 25_000, "the command handled", |rig| rig.stack.app().heard.len() > before);
    rig.stack.app().heard[before]
}

fn respond(rig: &mut Dev, src: u16, start: bool, timeout_qs: u16) -> Heard {
    let t = timeout_qs.to_le_bytes();
    ask(rig, src, pc::CHECK_IN_RESPONSE, &[start as u8, t[0], t[1]])
}

fn fast_until(rig: &Dev) -> Option<u32> {
    rig.stack.fast_poll_until(rig.net.now())
}

fn write(rig: &mut Dev, id: u16, ty: u8, value: &[u8]) -> Vec<u8> {
    let short = rig.short();
    let mut p = id.to_le_bytes().to_vec();
    p.push(ty);
    p.extend_from_slice(value);
    let seq = rig.net.coord.zcl(short, POLL, 0x00, 0x02, &p);
    run_until(rig, 25_000, "the Write Attributes Response", |rig| rig.net.coord.last_zcl(short, POLL, 0x04).is_some_and(|f| f[1] == seq));
    rig.net.coord.last_zcl(short, POLL, 0x04).unwrap()[3..].to_vec()
}

fn read(rig: &mut Dev, ids: &[u16]) -> Vec<u8> {
    let short = rig.short();
    let p: Vec<u8> = ids.iter().flat_map(|id| id.to_le_bytes()).collect();
    let seq = rig.net.coord.zcl(short, POLL, 0x00, 0x00, &p);
    run_until(rig, 25_000, "the Read Attributes Response", |rig| rig.net.coord.last_zcl(short, POLL, 0x01).is_some_and(|f| f[1] == seq));
    rig.net.coord.last_zcl(short, POLL, 0x01).unwrap()[3..].to_vec()
}

#[test]
fn quarter_seconds_become_milliseconds_without_overflow_up_to_the_largest_interval() {
    assert_eq!(pc::ms(1), 250);
    assert_eq!(pc::ms(0x3840), 3_600_000, "the default check-in, one hour");
    assert_eq!(pc::ms(pc::MAX_QS), 1_802_240_000, "0x6E0000 quarter seconds fit a u32");
    assert_eq!(pc::ms(u32::MAX), u32::MAX, "saturates instead of wrapping");
    assert_eq!(Intervals { long_qs: pc::MAX_QS, check_in_qs: pc::MAX_QS, ..Intervals::DEFAULT }.rate(), PollRate { long_ms: 1_802_240_000, short_ms: 500 });
    assert_eq!(Intervals::DEFAULT.rate(), PollRate::DEFAULT, "Table 3-132's defaults are the core's");
}

#[test]
fn the_settings_hold_check_in_over_long_over_short_and_the_limits() {
    let cases = [
        (SET, true, "the test's settings"),
        (Intervals { check_in_qs: 0, ..SET }, true, "no check-in is outside the order"),
        (Intervals { check_in_qs: 39, long_qs: 8, ..SET }, false, "below Check-inIntervalMin"),
        (Intervals { check_in_qs: 40, long_qs: 8, ..SET }, true, "at Check-inIntervalMin"),
        (Intervals { check_in_qs: 40, long_qs: 41, ..SET }, false, "check-in below long"),
        (Intervals { check_in_qs: pc::MAX_QS + 1, long_qs: 20, ..SET }, false, "beyond Table 3-132"),
        (Intervals { check_in_qs: pc::MAX_QS, long_qs: pc::MAX_QS, ..SET }, true, "the largest of both"),
        (Intervals { long_qs: 7, ..SET }, false, "below LongPollIntervalMin"),
        (Intervals { long_qs: 8, short_qs: 9, ..SET }, false, "long below short"),
        (Intervals { short_qs: 0, ..SET }, false, "ShortPollInterval 0"),
        (Intervals { fast_timeout_qs: 0, ..SET }, false, "FastPollTimeout 0"),
        (Intervals { fast_timeout_qs: 121, ..SET }, false, "beyond FastPollTimeoutMax"),
        (Intervals { fast_timeout_qs: 120, ..SET }, true, "at FastPollTimeoutMax"),
    ];
    for (set, valid, case) in cases {
        assert_eq!(set.valid(&LIMITS), valid, "{case}: {set:?}");
    }
    let low = PollLimits { check_in_min_qs: 0, long_poll_min_qs: 0, fast_poll_timeout_max_qs: 0x28 };
    assert!(Intervals { long_qs: 4, short_qs: 1, ..Intervals::DEFAULT }.valid(&low) && !Intervals { long_qs: 3, short_qs: 1, ..Intervals::DEFAULT }.valid(&low), "the table's lowest long poll interval, 1 s");
    assert!(Intervals::DEFAULT.valid(&low), "the defaults under the smallest limits that take them");
}

#[test]
fn the_record_keeps_the_four_settings_and_a_bad_one_is_refused() {
    let mut a = PollControl::new(EP, LIMITS).with_intervals(Intervals { check_in_qs: 0x0001_2345, long_qs: 0x30, short_qs: 3, fast_timeout_qs: 100 });
    let record = a.record();
    assert_eq!(record, [1, 0x45, 0x23, 0x01, 0x00, 0x30, 0, 0, 0, 3, 0, 100, 0]);
    let mut b = PollControl::new(EP, LIMITS);
    assert!(b.restore(&record));
    assert_eq!(b.intervals(), a.intervals());
    let mut bad = record;
    bad[11] = 121;
    assert!(!a.restore(&bad) && !a.restore(&record[..12]) && !a.restore(&[2, 0x45, 0x23, 0x01, 0x00, 0x30, 0, 0, 0, 3, 0, 100, 0]), "over the maximum, short, another version");
    assert_eq!(a.intervals().fast_timeout_qs, 100, "a refused record changes nothing");
}

#[test]
fn the_attributes_read_as_table_3_132_with_the_device_limits() {
    let mut rig = device(&[]);
    let ids = [0x0000, 0x0001, 0x0002, 0x0003, 0x0004, 0x0005, 0x0006, 0xFFFD];
    let mut want = Vec::new();
    for (id, ty, value) in [(0u16, T_U32, 80u32), (1, T_U32, 20), (2, T_U16, 2), (3, T_U16, 16), (4, T_U32, 40), (5, T_U32, 8), (6, T_U16, 120), (0xFFFD, T_U16, 3)] {
        want.extend_from_slice(&id.to_le_bytes());
        want.extend_from_slice(&[0x00, ty]);
        want.extend_from_slice(&value.to_le_bytes()[..if ty == T_U32 { 4 } else { 2 }]);
    }
    assert_eq!(read(&mut rig, &ids), want);
    assert_eq!(rig.stack.poll_interval(rig.net.now()), Some(LONG_MS), "the long interval is the core's");
}

#[test]
fn a_bound_client_gets_a_check_in_every_interval_to_the_millisecond() {
    let mut rig = device(&[COORD_EXT]);
    let first = next_check_in(&mut rig);
    rig.run(3_000);
    let second = next_check_in(&mut rig);
    assert_eq!(respond(&mut rig, COORDINATOR, false, 0).status, Some(Status::SUCCESS));
    let third = next_check_in(&mut rig);
    rig.run(6_000);
    assert_eq!(respond(&mut rig, COORDINATOR, true, 4).status, Some(Status::SUCCESS), "late in the wait, and asking for fast polling");
    let fourth = next_check_in(&mut rig);
    let at: Vec<(u32, u16)> = check_ins(&rig, first);
    assert_eq!(at, [(first, COORDINATOR), (second, COORDINATOR), (third, COORDINATOR), (fourth, COORDINATOR)], "one Check-in to the coordinator each time, none else");
    assert_eq!(gaps(&[first, second, third, fourth]), [CHECK_IN_MS; 3], "unanswered, answered at once, answered late: the same interval (ZCL8 3.16.6.1)");
}

#[test]
fn a_check_in_made_late_keeps_the_next_one_on_its_interval() {
    let mut rig = device(&[COORD_EXT]);
    for (late, intervals) in [(1_000, 1), (CHECK_IN_MS + 1_000, 2)] {
        let due = rig.stack.app().poll.next_check_in();
        rig.stack.with_app(|app, cx| app.poll.tick(cx, due + late));
        assert_eq!(rig.stack.app().poll.next_check_in(), due + intervals * CHECK_IN_MS, "a check-in {late} ms late: the next one where it would have been, not counted from the late one");
    }
}

#[test]
fn without_a_binding_no_check_in_is_sent_and_no_wakeup_is_asked_for() {
    let mut rig = device(&[]);
    let since = rig.net.now();
    assert_eq!(rig.stack.app().next_deadline(since, true), None, "no binding, no deadline");
    rig.run(3 * CHECK_IN_MS);
    assert_eq!(check_ins(&rig, since), [], "no Check-in (ZCL8 3.16.3)");
    assert!(gaps(&polls(&rig, since)).iter().all(|g| *g == LONG_MS), "only the long polls: {:?}", polls(&rig, since));
    assert!(rig.stack.app().poll.next_check_in() > rig.net.now(), "the time of the check-in still advances");
    assert_eq!(bind(&mut rig, COORD_EXT), 0x00);
    let next = rig.stack.app().poll.next_check_in();
    assert_eq!(rig.stack.app().next_deadline(rig.net.now(), true), Some(next), "the first binding brings the deadline");
    assert_eq!(rig.stack.app().next_deadline(rig.net.now(), false), None, "but not off a network");
    next_check_in(&mut rig);
    let mut p = DEVICE_EXT.to_le_bytes().to_vec();
    p.push(EP);
    p.extend_from_slice(&POLL.to_le_bytes());
    p.push(3);
    p.extend_from_slice(&COORD_EXT.to_le_bytes());
    p.push(1);
    assert_eq!(zdo(&mut rig, 0x0022, &p)[0], 0x00, "unbound");
    assert_eq!(rig.stack.app().next_deadline(rig.net.now(), true), None, "the last binding gone, the deadline too");
}

#[test]
fn a_check_in_the_stack_cannot_send_opens_no_wait_and_the_next_keeps_its_interval() {
    use zigbee::stack::{Dest, SendError, SendOptions};
    let mut rig = device(&[COORD_EXT]);
    let at = next_check_in(&mut rig);
    rig.run(CHECK_IN_WAIT_MS + 1_000);
    let due = rig.stack.app().poll.next_check_in();
    rig.run(due - rig.net.now() - 1);
    let since = rig.net.now();
    let to = Dest::Node { short: COORDINATOR, ep: 1 };
    let busy = rig.stack.with_app(|app, cx| {
        while cx.send(EP, to, POLL, 0x00, &[], SendOptions { disable_default_response: true, ..SendOptions::default() }).is_ok() {}
        let busy = cx.send(EP, Dest::Bindings, POLL, pc::CHECK_IN, &[], SendOptions { server: true, disable_default_response: true, ..SendOptions::default() });
        app.poll.tick(cx, due);
        busy
    });
    assert_eq!(busy, Err(SendError::Busy), "every transaction of the stack taken by the application");
    assert_eq!(check_ins(&rig, since), [], "no Check-in at {due}");
    assert_eq!(fast_until(&rig), None, "no wait for answers to a Check-in nobody got (ZCL8 3.16.5.4)");
    assert_eq!(respond(&mut rig, COORDINATOR, true, 40).status, Some(Status::FAILURE), "nor a response taken to it");
    assert_eq!(next_check_in(&mut rig), at + 2 * CHECK_IN_MS, "the next one an interval on (ZCL8 3.16.6.1)");
}

#[test]
fn an_interval_of_zero_turns_the_check_in_off() {
    let mut rig = device(&[COORD_EXT]);
    next_check_in(&mut rig);
    rig.run(CHECK_IN_WAIT_MS);
    assert_eq!(write(&mut rig, pc::CHECK_IN_INTERVAL, T_U32, &0u32.to_le_bytes()), [0x00]);
    let since = rig.net.now();
    assert_eq!(rig.stack.app().next_deadline(since, true), None);
    rig.run(3 * CHECK_IN_MS);
    assert_eq!(check_ins(&rig, since), [], "no Check-in (ZCL8 3.16.4.1.1)");
    assert_eq!(rig.stack.app().stored, 1, "the setting stored");
}

#[test]
fn a_request_for_fast_polling_outlives_the_next_check_in_left_unanswered() {
    let mut rig = device(&[COORD_EXT]);
    next_check_in(&mut rig);
    let heard = respond(&mut rig, COORDINATOR, true, 120);
    assert_eq!(heard.status, Some(Status::SUCCESS));
    let end = heard.at + 30_000;
    assert_eq!(fast_until(&rig), Some(end), "fast for 30 s, past the next check-in 20 s on");
    next_check_in(&mut rig);
    rig.run(CHECK_IN_WAIT_MS + 100);
    assert_eq!(fast_until(&rig), Some(end), "the request still runs when the wait for answers to the new check-in has ended");
}

#[test]
fn a_check_in_response_starts_fast_polling_for_the_time_it_names() {
    let mut rig = device(&[COORD_EXT]);
    let at = next_check_in(&mut rig);
    let heard = respond(&mut rig, COORDINATOR, true, 40);
    assert_eq!(heard.status, Some(Status::SUCCESS));
    let end = heard.at + 10_000;
    assert_eq!(fast_until(&rig), Some(end), "fast for 10 s from the response, past the 7.68 s of the wait");
    rig.run(end + 2 * LONG_MS - rig.net.now());
    let all: Vec<u32> = polls(&rig, at).into_iter().filter(|p| *p < at + CHECK_IN_MS).collect();
    let fast: Vec<u32> = all.iter().copied().filter(|p| *p > heard.at && *p <= end).collect();
    assert!(fast.len() as u32 >= 10_000 / SHORT_MS - 1 && gaps(&fast).iter().all(|g| *g == SHORT_MS), "a Data Request every 0.5 s: {fast:?}");
    let last = *fast.last().unwrap();
    assert!(end - last < SHORT_MS, "the last fast poll within one short period of the end: {last} for {end}");
    let after: Vec<u32> = all.iter().copied().filter(|p| *p > last).collect();
    assert_eq!(after[0] - last, LONG_MS, "then the long interval: {after:?}");
    assert!(gaps(&after).iter().all(|g| *g == LONG_MS), "{after:?}");
}

#[test]
fn a_timeout_of_zero_uses_the_attribute_and_leaves_it_unchanged() {
    let mut rig = device(&[COORD_EXT]);
    next_check_in(&mut rig);
    rig.run(CHECK_IN_WAIT_MS / 2);
    let heard = respond(&mut rig, COORDINATOR, true, 0);
    assert_eq!(heard.status, Some(Status::SUCCESS));
    assert_eq!(fast_until(&rig), Some(heard.at + 16 * 250), "FastPollTimeout, 4 s");
    assert_eq!(rig.stack.app().poll.intervals().fast_timeout_qs, 16);
    assert_eq!(rig.stack.app().stored, 0, "nothing to store");
    let rest = read(&mut rig, &[pc::FAST_POLL_TIMEOUT]);
    assert_eq!(rest, [0x03, 0x00, 0x00, T_U16, 16, 0], "the attribute as it was (ZCL8 3.16.5.3.1.2)");
}

#[test]
fn a_response_that_says_no_lets_the_device_sleep_at_once() {
    let mut rig = device(&[COORD_EXT]);
    let at = next_check_in(&mut rig);
    assert_eq!(fast_until(&rig), Some(at + CHECK_IN_WAIT_MS), "the wait for the response");
    let heard = respond(&mut rig, COORDINATOR, false, 40);
    assert_eq!(heard.status, Some(Status::SUCCESS));
    assert_eq!(fast_until(&rig), None, "the only client answered: no more fast polling, its timeout ignored");
    let fetched = *polls(&rig, at).last().unwrap();
    rig.run(fetched + LONG_MS + 1 - rig.net.now());
    assert_eq!(polls(&rig, fetched + 1), [fetched + LONG_MS], "the next poll one long interval after the one that fetched it");
}

#[test]
fn no_response_within_7680_ms_ends_the_wait() {
    let mut rig = device(&[COORD_EXT]);
    let at = next_check_in(&mut rig);
    assert_eq!(fast_until(&rig), Some(at + CHECK_IN_WAIT_MS));
    rig.run(CHECK_IN_WAIT_MS + 2 * LONG_MS);
    let all = polls(&rig, at);
    let fast: Vec<u32> = all.iter().copied().filter(|p| *p <= at + CHECK_IN_WAIT_MS).collect();
    assert!(fast.len() as u32 >= CHECK_IN_WAIT_MS / SHORT_MS - 1 && gaps(&fast).iter().all(|g| *g == SHORT_MS), "fast while it waits: {fast:?}");
    let last = *fast.last().unwrap();
    let after: Vec<u32> = all.iter().copied().filter(|p| *p > last).collect();
    assert!(!after.is_empty() && after[0] - last == LONG_MS && gaps(&after).iter().all(|g| *g == LONG_MS), "then slow: {after:?}");
    assert_eq!(fast_until(&rig), None);
}

#[test]
fn a_response_from_an_unbound_node_or_after_the_window_or_beyond_the_maximum_is_refused() {
    let mut rig = device(&[COORD_EXT]);
    let at = next_check_in(&mut rig);
    let since = rig.net.now();
    let stranger = respond(&mut rig, STRANGER, true, 40);
    assert_eq!(stranger.status, Some(Status::FAILURE), "an unbound node (ZCL8 3.16.5.3)");
    assert_eq!(fast_until(&rig), Some(at + CHECK_IN_WAIT_MS), "the polling unchanged");
    let beyond = respond(&mut rig, COORDINATOR, true, LIMITS.fast_poll_timeout_max_qs + 1);
    assert_eq!(beyond.status, Some(Status::INVALID_FIELD), "beyond FastPollTimeoutMax (ZCL8 3.16.5.3.1.2)");
    assert_eq!(fast_until(&rig), Some(at + CHECK_IN_WAIT_MS), "the polling unchanged");
    rig.run(at + CHECK_IN_WAIT_MS + 10 - rig.net.now());
    let late = respond(&mut rig, COORDINATOR, true, 40);
    assert_eq!(late.status, Some(Status::FAILURE), "after the wait, when the temporary fast poll mode is over");
    assert_eq!(fast_until(&rig), None, "no fast polling started");
    let statuses: Vec<(u16, u8)> = sent(&rig, since).into_iter().filter(|f| f.cluster == POLL && f.zcl.len() == 5 && f.zcl[2] == 0x0B).map(|f| (f.dst, f.zcl[4])).collect();
    assert_eq!(statuses, [(STRANGER, FAILURE), (COORDINATOR, INVALID_FIELD), (COORDINATOR, FAILURE)], "Default Responses on air, client to server's sender");
}

#[test]
fn a_malformed_or_unknown_command_is_refused() {
    let mut rig = device(&[COORD_EXT]);
    next_check_in(&mut rig);
    assert_eq!(ask(&mut rig, COORDINATOR, pc::CHECK_IN_RESPONSE, &[1, 40]).status, None, "a timeout cut short: MALFORMED_COMMAND");
    assert_eq!(ask(&mut rig, COORDINATOR, pc::CHECK_IN_RESPONSE, &[2, 40, 0]).status, Some(Status::INVALID_FIELD), "a boolean neither 0 nor 1");
    assert_eq!(ask(&mut rig, COORDINATOR, pc::SET_LONG_POLL_INTERVAL, &[40, 0]).status, None);
    assert_eq!(ask(&mut rig, COORDINATOR, pc::SET_SHORT_POLL_INTERVAL, &[4]).status, None);
    assert_eq!(ask(&mut rig, COORDINATOR, 0x04, &[]).status, Some(Status::UNSUP_COMMAND));
    assert_eq!(rig.stack.app().poll.intervals(), SET);
}

#[test]
fn two_clients_keep_the_device_awake_for_the_longer_request() {
    let mut rig = device(&[COORD_EXT, OTHER_EXT]);
    let at = next_check_in(&mut rig);
    assert_eq!(check_ins(&rig, at), [(at, COORDINATOR), (at, OTHER)], "a Check-in to each client at once (ZCL8 3.16.6.2)");
    let short = respond(&mut rig, COORDINATOR, true, 8);
    assert_eq!(fast_until(&rig), Some(at + CHECK_IN_WAIT_MS), "the other has not answered: the wait goes on");
    let long = respond(&mut rig, OTHER, true, 24);
    assert_eq!((short.status, long.status), (Some(Status::SUCCESS), Some(Status::SUCCESS)));
    assert_eq!(fast_until(&rig), Some(long.at + 6_000), "both answered: the longer request, 6 s, and no longer the wait");
    rig.run(long.at + 6_000 - rig.net.now());
    assert_eq!(fast_until(&rig), None);
    let fast: Vec<u32> = polls(&rig, at).into_iter().filter(|p| *p <= long.at + 6_000).collect();
    assert!(gaps(&fast).iter().all(|g| *g == SHORT_MS), "fast throughout: {fast:?}");
}

#[test]
fn a_stop_from_a_client_unbound_since_its_request_is_refused() {
    let mut rig = device(&[COORD_EXT]);
    next_check_in(&mut rig);
    let heard = respond(&mut rig, COORDINATOR, true, 120);
    assert_eq!(binding(&mut rig, 0x0022, COORD_EXT), 0x00, "unbound");
    assert_eq!(ask(&mut rig, COORDINATOR, pc::FAST_POLL_STOP, &[]).status, Some(Status::FAILURE), "no longer a client of the device");
    assert_eq!(fast_until(&rig), Some(heard.at + 30_000), "its request runs on");
}

#[test]
fn a_stop_from_one_client_does_not_end_the_fast_polling_another_asked_for() {
    let mut rig = device(&[COORD_EXT, OTHER_EXT]);
    next_check_in(&mut rig);
    respond(&mut rig, COORDINATOR, true, 40);
    let other = respond(&mut rig, OTHER, true, 80);
    let stop = ask(&mut rig, COORDINATOR, pc::FAST_POLL_STOP, &[]);
    assert_eq!(stop.status, Some(Status::FAILURE), "another client wants fast polling (ZCL8 3.16.5.4)");
    assert_eq!(fast_until(&rig), Some(other.at + 20_000), "which goes on for it");
    assert_eq!(ask(&mut rig, COORDINATOR, pc::FAST_POLL_STOP, &[]).status, Some(Status::FAILURE), "stopped once: no fast polling of its own");
    let last = ask(&mut rig, OTHER, pc::FAST_POLL_STOP, &[]);
    assert_eq!(last.status, Some(Status::SUCCESS), "the last request stopped");
    assert_eq!(fast_until(&rig), None, "and the device sleeps again (3.16.6.2, may)");
}

#[test]
fn a_stop_while_not_fast_polling_is_refused() {
    let mut rig = device(&[COORD_EXT]);
    assert_eq!(ask(&mut rig, COORDINATOR, pc::FAST_POLL_STOP, &[]).status, Some(Status::FAILURE), "not fast polling");
    assert_eq!(ask(&mut rig, STRANGER, pc::FAST_POLL_STOP, &[]).status, Some(Status::FAILURE), "from an unbound node");
    next_check_in(&mut rig);
    assert_eq!(ask(&mut rig, COORDINATOR, pc::FAST_POLL_STOP, &[]).status, Some(Status::FAILURE), "waiting for the response is no fast polling of the client's");
    let at = rig.stack.app().poll.next_check_in() - CHECK_IN_MS;
    assert_eq!(fast_until(&rig), Some(at + CHECK_IN_WAIT_MS), "the wait goes on");
}

#[test]
fn with_a_group_binding_the_wait_lasts_its_full_time() {
    let mut rig = device_with(Device::new(), &[COORD_EXT], true);
    let at = next_check_in(&mut rig);
    let frames: Vec<(u16, u16)> = sent(&rig, at).into_iter().filter(|f| f.cluster == POLL && f.zcl.get(2) == Some(&pc::CHECK_IN)).map(|f| (f.dst, f.cluster)).collect();
    assert_eq!(frames, [(COORDINATOR, POLL), (nwk::BROADCAST_RX_ON, POLL)], "to the node and to the group");
    assert_eq!(respond(&mut rig, COORDINATOR, false, 0).status, Some(Status::SUCCESS));
    assert_eq!(fast_until(&rig), Some(at + CHECK_IN_WAIT_MS), "who else of the group answers is not known");
}

fn set_long(rig: &mut Dev, qs: u32) -> Option<Status> {
    ask(rig, COORDINATOR, pc::SET_LONG_POLL_INTERVAL, &qs.to_le_bytes()).status
}

fn set_short(rig: &mut Dev, qs: u16) -> Option<Status> {
    ask(rig, COORDINATOR, pc::SET_SHORT_POLL_INTERVAL, &qs.to_le_bytes()).status
}

#[test]
fn set_long_poll_interval_below_the_minimum_or_above_the_check_in_interval_is_refused() {
    let mut rig = device(&[COORD_EXT]);
    let min = LIMITS.long_poll_min_qs;
    for (qs, status, long_qs) in [(min - 1, Status::INVALID_VALUE, 20), (SET.check_in_qs + 1, Status::INVALID_VALUE, 20), (min, Status::SUCCESS, min), (SET.check_in_qs, Status::SUCCESS, 80)] {
        assert_eq!(set_long(&mut rig, qs), Some(status), "{qs}");
        assert_eq!(rig.stack.app().poll.intervals().long_qs, long_qs, "{qs}: the attribute after it (ZCL8 3.16.5.5)");
        let now = rig.net.now();
        assert_eq!(rig.stack.poll_interval(now), rig.stack.fast_poll_until(now).is_none().then_some(pc::ms(long_qs)).or(Some(SHORT_MS)), "{qs}: the core's");
    }
    assert_eq!(rig.stack.app().stored, 2, "the two changes stored");
}

#[test]
fn set_short_poll_interval_of_zero_or_above_the_long_interval_is_refused() {
    let mut rig = device(&[COORD_EXT]);
    assert_eq!(set_long(&mut rig, 8), Some(Status::SUCCESS));
    for (qs, status, short_qs) in [(0, Status::INVALID_VALUE, 2), (9, Status::INVALID_VALUE, 2), (8, Status::SUCCESS, 8), (1, Status::SUCCESS, 1)] {
        assert_eq!(set_short(&mut rig, qs), Some(status), "{qs}");
        assert_eq!(rig.stack.app().poll.intervals().short_qs, short_qs, "{qs}: the attribute after it (ZCL8 3.16.5.6)");
    }
    next_check_in(&mut rig);
    rig.run(3_000);
    let fast = polls(&rig, rig.net.now() - 2_000);
    assert!(gaps(&fast).iter().all(|g| *g == 250), "the wait after the check-in polls at the new short interval: {fast:?}");
}

#[test]
fn writing_the_check_in_interval_restarts_its_timer() {
    let mut rig = device(&[COORD_EXT]);
    let at = next_check_in(&mut rig);
    rig.run(CHECK_IN_WAIT_MS + 1_000);
    assert_eq!(write(&mut rig, pc::CHECK_IN_INTERVAL, T_U32, &39u32.to_le_bytes()), [INVALID_VALUE, 0x00, 0x00], "below Check-inIntervalMin (ZCL8 3.16.4.1.1)");
    assert_eq!(rig.stack.app().poll.next_check_in(), at + CHECK_IN_MS, "a refused write restarts nothing");
    let short = rig.short();
    let seq = rig.net.coord.zcl(short, POLL, 0x00, 0x02, &[0x00, 0x00, T_U32, 120, 0, 0, 0]);
    let mut written = None;
    for _ in 0..25_000 {
        rig.run(1);
        if rig.net.coord.last_zcl(short, POLL, 0x04).is_some_and(|f| f[1] == seq) {
            written = Some(rig.net.now());
            break;
        }
    }
    let written = written.expect("written");
    let next = rig.stack.app().poll.next_check_in();
    assert!(next > at + CHECK_IN_MS && written - (next - 30_000) <= 1, "the next check-in 30 s after the write, {next}, written at {written} (ZCL8 3.16.6.3)");
    let second = next_check_in(&mut rig);
    assert_eq!(check_ins(&rig, at + 1).iter().map(|c| c.0).collect::<Vec<_>>(), [second], "none at the old time {}", at + CHECK_IN_MS);
    rig.run(CHECK_IN_WAIT_MS);
    let third = next_check_in(&mut rig);
    assert_eq!(third - second, 30_000);
}

#[test]
fn fast_poll_timeout_beyond_the_maximum_cannot_be_written() {
    let mut rig = device(&[]);
    assert_eq!(write(&mut rig, pc::FAST_POLL_TIMEOUT, T_U16, &121u16.to_le_bytes()), [INVALID_VALUE, 0x03, 0x00], "ZCL8 3.16.4.1.4");
    assert_eq!(write(&mut rig, pc::FAST_POLL_TIMEOUT, T_U16, &0u16.to_le_bytes()), [INVALID_VALUE, 0x03, 0x00], "out of Table 3-132's range");
    assert_eq!(write(&mut rig, pc::FAST_POLL_TIMEOUT, T_U16, &120u16.to_le_bytes()), [0x00]);
    assert_eq!(write(&mut rig, pc::LONG_POLL_INTERVAL, T_U32, &40u32.to_le_bytes()), [0x88, 0x01, 0x00], "LongPollInterval is read-only");
    assert_eq!(rig.stack.app().poll.intervals(), Intervals { fast_timeout_qs: 120, ..SET });
}

#[test]
fn the_intervals_survive_a_battery_change() {
    let mut rig = device(&[COORD_EXT]);
    assert_eq!(set_long(&mut rig, 24), Some(Status::SUCCESS));
    assert_eq!(set_short(&mut rig, 4), Some(Status::SUCCESS));
    assert_eq!(write(&mut rig, pc::CHECK_IN_INTERVAL, T_U32, &240u32.to_le_bytes()), [0x00]);
    assert_eq!(write(&mut rig, pc::FAST_POLL_TIMEOUT, T_U16, &60u16.to_le_bytes()), [0x00]);
    let kept = Intervals { check_in_qs: 240, long_qs: 24, short_qs: 4, fast_timeout_qs: 60 };
    assert_eq!(rig.stack.app().poll.intervals(), kept);
    rig.net.air.borrow_mut().ports[rig.port].queue.clear();
    let restarted = rig.net.now();
    rig.stack = Stack::with(crate::sim::rig::hal(&rig.net, rig.port), node(), |_| Device::new());
    assert_eq!(rig.stack.app().poll.intervals(), kept, "taken back from the record");
    assert_eq!(rig.stack.app().poll.next_check_in(), restarted + 60_000, "the check-in counted from the start");
    assert_eq!(rig.stack.app().poll.next_deadline(true), Some(restarted + 60_000), "and a deadline: the binding taken back with the tables is seen at the start");
    for who in Holder::ALL {
        rig.stack.release(who);
    }
    assert_eq!(rig.stack.poll_interval(rig.net.now()), Some(6_000), "the long interval in the core again");
    rig.stack.stay_awake(Holder::App, 1_000);
    assert_eq!(rig.stack.poll_interval(rig.net.now()), Some(1_000), "and the short one");
}

#[test]
fn a_reset_goes_back_to_the_defaults_of_table_3_132() {
    let mut rig = device(&[]);
    assert_eq!(set_long(&mut rig, 40), Some(Status::SUCCESS));
    rig.stack.with_app(|app, cx| app.poll.reset(cx));
    assert_eq!(rig.stack.app().poll.intervals(), Intervals::DEFAULT);
    assert_eq!(rig.stack.poll_interval(rig.net.now()), Some(5_000));
}

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }
}

fn granted(h: &Heard, asked: &[(u32, u16, bool, u16)]) -> Option<u32> {
    if h.id != pc::CHECK_IN_RESPONSE || h.status != Some(Status::SUCCESS) {
        return None;
    }
    let ask = asked.iter().rev().find(|a| a.1 == h.src && a.0 <= h.at)?;
    ask.2.then(|| pc::ms(if ask.3 == 0 { SET.fast_timeout_qs } else { ask.3 } as u32))
}

#[test]
fn whatever_two_clients_ask_the_fast_polling_never_outlasts_what_was_accepted() {
    for seed in [0x1234_5678u32, 0x0BAD_F00D, 0x5EED_0003] {
        let mut rig = device(&[COORD_EXT, OTHER_EXT]);
        let mut rng = Rng(seed);
        let mut asked: Vec<(u32, u16, bool, u16)> = Vec::new();
        let (mut fast_ms, mut windows) = (0u32, 0u32);
        for _ in 0..6 {
            let at = rig.stack.app().poll.next_check_in();
            let mut plan: Vec<(u32, u16, u8, Vec<u8>)> = Vec::new();
            for src in [COORDINATOR, OTHER] {
                if let choice @ 1.. = rng.below(4) {
                    let start = choice != 1;
                    let timeout = match rng.below(3) {
                        0 => 0,
                        _ => rng.below(LIMITS.fast_poll_timeout_max_qs as u32 + 30) as u16,
                    };
                    let t = timeout.to_le_bytes();
                    plan.push((at + rng.below(9_000), src, pc::CHECK_IN_RESPONSE, vec![start as u8, t[0], t[1]]));
                }
                if rng.below(2) == 0 {
                    plan.push((at + rng.below(CHECK_IN_MS - 1_000), src, pc::FAST_POLL_STOP, vec![]));
                }
            }
            let end = at + CHECK_IN_MS - 500;
            while rig.net.now() < end {
                let now = rig.net.now();
                for (_, src, cmd, payload) in plan.iter().filter(|p| p.0 == now) {
                    rig.seq = rig.seq.wrapping_add(1);
                    let mut zcl = vec![0x01, rig.seq, *cmd];
                    zcl.extend_from_slice(payload);
                    if *cmd == pc::CHECK_IN_RESPONSE {
                        asked.push((now, *src, payload[0] == 1, u16::from_le_bytes([payload[1], payload[2]])));
                    }
                    from(&mut rig, *src, &zcl);
                }
                rig.run(1);
                let now = rig.net.now();
                let Some(until) = fast_until(&rig) else { continue };
                fast_ms += 1;
                let latest = rig.stack.app().heard.iter().filter_map(|h| granted(h, &asked).map(|ms| h.at + ms)).max().unwrap_or(0);
                let wait = rig.stack.app().poll.next_check_in() - CHECK_IN_MS + CHECK_IN_WAIT_MS;
                assert!(until <= wait.max(latest), "seed {seed:#x}: fast until {until} at {now}, beyond the wait {wait} and the end of the latest request {latest}");
            }
            windows += 1;
        }
        let heard = &rig.stack.app().heard;
        for h in heard.iter().filter(|h| h.id == pc::CHECK_IN_RESPONSE) {
            let ask = asked.iter().rev().find(|a| a.1 == h.src && a.0 <= h.at).unwrap();
            if ask.2 && ask.3 > LIMITS.fast_poll_timeout_max_qs {
                assert_ne!(h.status, Some(Status::SUCCESS), "seed {seed:#x}: {ask:?} beyond the maximum");
            }
        }
        let total: u32 = heard.iter().filter_map(|h| granted(h, &asked)).sum();
        assert!(heard.iter().filter_map(|h| granted(h, &asked)).all(|ms| ms <= pc::ms(LIMITS.fast_poll_timeout_max_qs as u32)), "seed {seed:#x}: a request beyond FastPollTimeoutMax");
        assert!(fast_ms <= total + windows * CHECK_IN_WAIT_MS, "seed {seed:#x}: {fast_ms} ms fast, {total} ms granted and {windows} waits");
        assert!(heard.iter().any(|h| h.status == Some(Status::SUCCESS)) && heard.iter().any(|h| h.status != Some(Status::SUCCESS)), "seed {seed:#x}: both outcomes seen: {heard:?}");
    }
}

#[test]
fn the_helper_reads_writes_and_takes_only_its_own() {
    let mut rig = device(&[COORD_EXT]);
    let poll = &rig.stack.app().poll;
    assert_eq!(poll.check(pc::LONG_POLL_INTERVAL, &[40, 0, 0, 0]), Status::READ_ONLY, "set by its command only (ZCL8 3.16.4.2)");
    assert_eq!(poll.check(pc::CHECK_IN_INTERVAL, &[40, 0]), Status::READ_ONLY, "a value too short for the attribute");
    let mut out = Long::new();
    assert_eq!(poll.read(0x0042, &mut out), Status::UNSUPPORTED_ATTRIBUTE);
    rig.stack.with_app(|app, cx| app.poll.write(cx, pc::LONG_POLL_INTERVAL, &[40, 0, 0, 0]));
    assert_eq!(rig.stack.app().poll.intervals(), SET, "not written");
    next_check_in(&mut rig);
    rig.seq = rig.seq.wrapping_add(1);
    let before = rig.stack.app().heard.len();
    let seq = rig.seq;
    from(&mut rig, COORDINATOR, &[0x09, seq, pc::CHECK_IN]);
    run_until(&mut rig, 25_000, "the command handled", |rig| rig.stack.app().heard.len() > before);
    assert_eq!(rig.stack.app().heard[before].status, Some(Status::UNSUP_COMMAND), "a Check-in to the device's client is no command of the server (ZCL8 3.16.5.4)");
    let short = rig.short();
    rig.net.coord.zcl(short, OTHER_CLUSTER, 0x01, pc::CHECK_IN_RESPONSE, &[1, 40, 0]);
    run_until(&mut rig, 25_000, "the command handled", |rig| rig.stack.app().heard.len() > before + 1);
    assert_eq!(rig.stack.app().heard[before + 1].status, Some(Status::UNSUP_COMMAND), "nor one of another cluster");
}

fn bind_ep(rig: &mut Dev, ext: u64, dst_ep: u8) -> u8 {
    let p = [&DEVICE_EXT.to_le_bytes()[..], &[EP], &POLL.to_le_bytes(), &[3], &ext.to_le_bytes(), &[dst_ep]].concat();
    zdo(rig, 0x0021, &p)[0]
}

#[test]
fn a_client_bound_on_two_endpoints_is_waited_for_once() {
    let mut rig = device(&[COORD_EXT]);
    assert_eq!(bind_ep(&mut rig, COORD_EXT, 2), 0x00);
    let at = next_check_in(&mut rig);
    assert_eq!(check_ins(&rig, at).len(), 2, "a Check-in to each binding");
    assert_eq!(respond(&mut rig, COORDINATOR, false, 0).status, Some(Status::SUCCESS));
    assert_eq!(fast_until(&rig), None, "its one answer is that of the node: no more waiting");
}

#[test]
fn a_client_past_the_four_kept_is_refused_and_the_wait_lasts_its_full_time() {
    let others: Vec<(u16, u64)> = (1..=4u16).map(|i| (0x6B00 + i, 0x00124B00_0000_6B00 + i as u64)).collect();
    let mut rig = device(&[COORD_EXT]);
    for &(short, ext) in &others {
        introduce(&mut rig, short, ext);
        assert_eq!(bind(&mut rig, ext), 0x00);
    }
    rig.stack.app_mut().heard.clear();
    let at = next_check_in(&mut rig);
    if rig.stack.with_app(|_, cx| cx.bound_nodes(EP, POLL).flatten().count()) <= pc::CLIENTS {
        return;
    }
    let last = others[pc::CLIENTS - 1].0;
    assert_eq!(respond(&mut rig, last, true, 40).status, Some(Status::FAILURE), "no room to keep its request: {} clients at most", pc::CLIENTS);
    for &(short, _) in &others[..pc::CLIENTS - 1] {
        assert_eq!(respond(&mut rig, short, false, 0).status, Some(Status::SUCCESS));
    }
    assert_eq!(respond(&mut rig, COORDINATOR, false, 0).status, Some(Status::SUCCESS));
    assert_eq!(fast_until(&rig), Some(at + CHECK_IN_WAIT_MS), "a client not kept may still answer: the full wait");
}
