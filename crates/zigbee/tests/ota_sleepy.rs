#![cfg(all(feature = "sleepy", feature = "ota-client"))]

use std::cell::RefCell;

use crate::sim::sleep::slept;
use crate::sim::*;
use zigbee::hal::{Depth, Hal, NvItem, ResetCause};
use zigbee::mac::{self, Role};
use zigbee::stack::{run_once, Application, Attr, AttrInfo, CommissioningStatus, Cx, Endpoint, NodeInfo, OtaPolicy, OtaStage, OtaState, PollRate, Stack, State, Status, ZclCommand};
use zigbee::util::Long;

const EXT: u64 = 0x00124B00_0000_07A1;
const EP: u8 = 1;
const OTA: u16 = 0x0019;
const NEW: u32 = 0x0002_0000;
const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };
const SLOW_MS: u32 = 7_500;
const FAST_MS: u32 = 500;
const POLLS: PollRate = PollRate { long_ms: SLOW_MS, short_ms: FAST_MS };
const ANSWER_POLL_MS: u32 = 100;
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: 0x0104, device_id: 0x0302, device_version: 0, in_clusters: &[], out_clusters: &[OTA] }];
const FIELD_BLOCK_PERIOD: u8 = 0x02;
const MINIMUM_BLOCK_PERIOD: u16 = 0x0009;
const HOUR_MS: u32 = 3_600_000;

struct Updater {
    refuse: Option<OtaStage>,
    asked: RefCell<Vec<OtaStage>>,
}

impl Application for Updater {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, _ep: u8, _cluster: u16, _mfr: Option<u16>, _each: &mut dyn FnMut(u16, AttrInfo)) {}

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _out: &mut Long) {}

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, _joined: bool) {
        cx.set_poll(POLLS);
    }

    fn ota_allowed(&self, stage: OtaStage) -> bool {
        self.asked.borrow_mut().push(stage);
        self.refuse != Some(stage)
    }
}

fn node() -> NodeInfo {
    NodeInfo { role: SLEEPY, mains_powered: false, ..IDENTITY }
}

fn updater(_now: u32) -> Updater {
    Updater { refuse: None, asked: RefCell::new(vec![]) }
}

struct Rig {
    net: Net,
    port: usize,
    stack: Stack<SimHal, Updater>,
    policy: Option<OtaPolicy>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Request {
    at: u32,
    control: u8,
    offset: u32,
    period: Option<u16>,
}

impl Rig {
    fn joined(policy: Option<OtaPolicy>) -> Rig {
        let mut net = Net::new();
        net.coord.holds_for_sleepy = true;
        let port = net.air.borrow_mut().add_port(EXT);
        {
            let mut air = net.air.borrow_mut();
            let p = &mut air.ports[port];
            (p.retain_every, p.measures_noise, p.no_black_box) = (None, false, true);
        }
        let hal = SimHal { air: net.air.clone(), id: port, bx: Box::new(zigbee::BlackBox::EMPTY) };
        let stack = Stack::with(hal, node(), updater);
        let mut rig = Rig { net, port, stack, policy };
        rig.choose();
        for _ in 0..30_000 {
            let commissioned = rig.stack.commissioning_status() == CommissioningStatus::Success;
            if rig.stack.state() == State::Up && commissioned && rig.net.coord.devices.iter().any(|d| d.ext == EXT && d.announced && d.verified) {
                while rig.stack.fast_poll_until(rig.now()).is_some() {
                    rig.run(1);
                }
                rig.run(40_000);
                slept(rig.port);
                return rig;
            }
            rig.run(1);
        }
        panic!("the updater did not join");
    }

    fn choose(&mut self) {
        if let Some(p) = self.policy {
            self.stack.set_ota_policy(p);
        }
    }

    fn run(&mut self, ms: u32) {
        for _ in 0..ms {
            self.net.run(1);
            self.stack.step();
        }
    }

    fn turn(&mut self) {
        run_once(&mut self.stack);
        self.net.coord.poll();
    }

    fn turns_until(&mut self, max_ms: u32, what: &str, done: impl Fn(&Rig) -> bool) {
        let end = self.now() + max_ms;
        while !done(self) {
            assert!(self.now() < end, "timed out waiting for: {what}");
            self.turn();
        }
    }

    fn turns_for(&mut self, ms: u32) {
        let end = self.now() + ms;
        while self.now() < end {
            self.turn();
        }
    }

    fn now(&self) -> u32 {
        self.net.now()
    }

    fn short(&self) -> u16 {
        self.stack.short_address()
    }

    fn offer(&mut self, image: &[u8]) {
        let (manufacturer, image_type) = (node().manufacturer_code, node().image_type);
        self.net.coord.ota_file = Some(OtaFile { manufacturer, image_type, version: NEW, data: make_ota_file(image, manufacturer, image_type, NEW, 0, false) });
    }

    fn notify(&mut self) {
        let short = self.short();
        self.net.coord.ota_notify(short);
    }

    fn requests(&self) -> Vec<Request> {
        let air = self.net.air.borrow();
        let data: Vec<(u32, u8)> = air.log.iter().filter(|e| e.1 == self.port).filter_map(|e| mac::Header::parse(&e.2).filter(|(h, _)| h.frame_type == mac::FRAME_DATA).map(|(h, _)| (e.0, h.seq))).collect();
        let sent = |handled: u32, seq: u8| data.iter().rev().find(|&&(t, s)| t <= handled && s == seq).map(|e| e.0).expect("the request on the air");
        let parse = |(at, seq, b): &(u32, u8, Vec<u8>)| Request {
            at: sent(*at, *seq),
            control: b[0],
            offset: u32::from_le_bytes(b[9..13].try_into().unwrap()),
            period: (b[0] & FIELD_BLOCK_PERIOD != 0).then(|| u16::from_le_bytes([b[14], b[15]])),
        };
        self.net.coord.ota_requests.iter().map(parse).collect()
    }

    fn polls(&self, from: u32, to: u32) -> Vec<u32> {
        let air = self.net.air.borrow();
        let sent = air.log.iter().filter(|e| e.1 == self.port && e.0 > from && e.0 < to).filter_map(|(at, _, f)| mac::Header::parse(f).map(|(h, off)| (*at, h, f.get(off).copied())));
        sent.filter(|(_, h, cmd)| h.frame_type == mac::FRAME_CMD && *cmd == Some(mac::CMD_DATA_REQ)).map(|(at, _, _)| at).collect()
    }

    fn frames(&self, from: u32, to: u32) -> Vec<(u32, bool)> {
        let air = self.net.air.borrow();
        let sent = air.log.iter().filter(|e| e.1 == self.port && e.0 > from && e.0 < to).filter_map(|(at, _, f)| mac::Header::parse(f).map(|(h, off)| (*at, h, f.get(off).copied())));
        sent.map(|(at, h, cmd)| (at, h.frame_type == mac::FRAME_CMD && cmd == Some(mac::CMD_DATA_REQ))).collect()
    }

    fn staged(&self, len: usize) -> Vec<u8> {
        self.net.air.borrow().ports[self.port].staging[..len].to_vec()
    }

    fn activated(&self) -> bool {
        self.net.air.borrow().ports[self.port].activated
    }

    fn read(&mut self, id: u16) -> Vec<u8> {
        let short = self.short();
        let seq = self.net.coord.zcl(short, OTA, 0x08, 0x00, &id.to_le_bytes());
        let answered = |rig: &Rig| rig.net.coord.last_zcl(short, OTA, 0x01).is_some_and(|f| f[1] == seq);
        self.turns_until(2 * SLOW_MS, "the answer to Read Attributes", answered);
        let f = self.net.coord.last_zcl(short, OTA, 0x01).unwrap();
        assert_eq!(f[..5], [0x10, seq, 0x01, id as u8, (id >> 8) as u8], "a Read Attributes Response of the client, toward the server, without a default response");
        f[5..].to_vec()
    }

    fn restart(&mut self, cause: ResetCause) {
        self.net.air.borrow_mut().ports[self.port].reset_cause = cause;
        let hal = SimHal { air: self.net.air.clone(), id: self.port, bx: Box::new(zigbee::BlackBox::EMPTY) };
        self.stack = Stack::with(hal, node(), updater);
        self.choose();
    }
}

fn whole(image: &[u8]) -> usize {
    (image.len() + 62).div_ceil(48)
}

fn spacing(r: &[Request]) -> Vec<u32> {
    r.windows(2).map(|w| w[1].at - w[0].at).collect()
}

fn ended(rig: &Rig) -> bool {
    rig.net.coord.ota_end.is_some()
}

#[test]
fn a_sleepy_client_downloads_through_its_parent_and_the_image_is_whole() {
    let mut rig = Rig::joined(None);
    let image = make_image(3000, 21);
    rig.offer(&image);
    rig.notify();
    rig.turns_until(10 * 60_000, "upgrade end", ended);
    assert_eq!(rig.net.coord.ota_end, Some(0x00));
    rig.turns_until(60_000, "the image activated after the Upgrade End Response", Rig::activated);
    assert_eq!(rig.staged(image.len()), image, "byte for byte, boot marker included");
    let r = rig.requests();
    assert_eq!(r.len(), whole(&image), "each block asked for once");
    assert!(r.iter().all(|q| q.control == FIELD_BLOCK_PERIOD && q.period == Some(0)), "the field MinimumBlockPeriod of a client with the attribute, 0 as the server set none: {:?}", r[0]);
    assert_eq!(rig.stack.ota_policy(), OtaPolicy::SLEEPY);
    assert_eq!(*rig.stack.app().asked.borrow(), [OtaStage::Start, OtaStage::Continue], "asked before the download and before its only burst");
}

#[test]
fn fast_polling_lasts_only_from_a_block_request_to_its_response() {
    let gap = 2_000;
    let mut rig = Rig::joined(Some(OtaPolicy { block_gap_ms: gap, ..OtaPolicy::SLEEPY }));
    let image = make_image(1000, 3);
    rig.offer(&image);
    rig.notify();
    rig.turns_until(10 * 60_000, "upgrade end", ended);
    let r = rig.requests();
    assert_eq!(r.len(), whole(&image));
    for w in r.windows(2) {
        let polls = rig.polls(w[0].at, w[1].at);
        assert_eq!(w[1].at - w[0].at, gap, "the next request exactly the gap after the one before");
        let answer = ANSWER_POLL_MS.div_ceil(FAST_MS) + 1;
        let fast: Vec<u32> = polls.iter().copied().filter(|&p| p - w[0].at < ANSWER_POLL_MS + FAST_MS).collect();
        assert_eq!(fast, [w[0].at + ANSWER_POLL_MS], "one poll for the answer, 100 ms after the request: {polls:?}");
        assert!(fast.len() as u32 <= answer);
        assert_eq!(polls.len(), fast.len(), "no poll in the gap, which is shorter than the long period: {polls:?}");
    }
    let last = r.last().unwrap().at;
    rig.turns_for(4 * SLOW_MS);
    let after = rig.polls(last + 1_000, rig.now());
    assert!(after.windows(2).all(|w| w[1] - w[0] >= SLOW_MS || w[1] - w[0] < FAST_MS + ANSWER_POLL_MS), "slow again once no block waits: {after:?}");
}

#[test]
fn the_block_period_of_the_server_spaces_the_requests() {
    let mut rig = Rig::joined(None);
    let image = make_image(1500, 5);
    rig.offer(&image);
    rig.net.coord.ota_wait = (1, 0);
    rig.net.coord.ota_wait_period = Some(500);
    rig.notify();
    rig.turns_until(10 * 60_000, "a few blocks", |rig| rig.net.coord.ota_blocks >= 6);
    assert_eq!(rig.read(MINIMUM_BLOCK_PERIOD), [0x00, 0x21, 0xF4, 0x01], "the attribute took the field of WAIT_FOR_DATA");
    rig.turns_until(10 * 60_000, "upgrade end", ended);
    let r = rig.requests();
    assert_eq!(r[0].period, Some(0));
    assert!(r[1..].iter().all(|q| q.control == FIELD_BLOCK_PERIOD && q.period == Some(500)), "every request after the wait carries 500: {:?}", &r[..3]);
    let gaps = spacing(&r);
    assert_eq!(gaps.iter().min(), Some(&500), "never closer than 500 ms, and 500 ms when the answer came sooner: {gaps:?}");
    assert_eq!(gaps[0], 500, "the same offset asked again 500 ms after the wait with equal times");
    assert_eq!(r[1].offset, r[0].offset, "the block of the wait asked for again");
}

#[test]
fn a_wait_without_the_period_field_means_no_period() {
    let mut rig = Rig::joined(None);
    let image = make_image(2000, 6);
    rig.offer(&image);
    rig.net.coord.ota_wait = (1, 0);
    rig.net.coord.ota_wait_period = Some(500);
    rig.notify();
    rig.turns_until(10 * 60_000, "a few blocks", |rig| rig.net.coord.ota_blocks >= 4);
    rig.net.coord.ota_wait = (1, 0);
    rig.net.coord.ota_wait_period = None;
    let waited = rig.net.coord.ota_blocks;
    rig.turns_until(10 * 60_000, "upgrade end", ended);
    assert_eq!(rig.read(MINIMUM_BLOCK_PERIOD), [0x00, 0x21, 0x00, 0x00], "a WAIT_FOR_DATA without the field set the attribute to 0");
    let r = rig.requests();
    let late = spacing(&r[waited as usize + 1..]);
    assert!(late.iter().all(|&g| g < 500), "the answers set the pace again: {late:?}");
    assert!(r[waited as usize + 1..].iter().all(|q| q.period == Some(0)));
}

#[test]
fn the_client_may_be_slower_than_the_server_asks_but_never_faster() {
    let mut rig = Rig::joined(Some(OtaPolicy { block_gap_ms: 2_000, ..OtaPolicy::SLEEPY }));
    let image = make_image(800, 8);
    rig.offer(&image);
    rig.net.coord.ota_wait = (1, 0);
    rig.net.coord.ota_wait_period = Some(500);
    rig.notify();
    rig.turns_until(10 * 60_000, "upgrade end", ended);
    let gaps = spacing(&rig.requests());
    assert!(gaps.iter().all(|&g| g == 2_000), "the policy's 2 s, longer than the server's 500 ms: {gaps:?}");
    let mut rig = Rig::joined(Some(OtaPolicy { block_gap_ms: 200, ..OtaPolicy::SLEEPY }));
    rig.offer(&image);
    rig.net.coord.ota_wait = (1, 0);
    rig.net.coord.ota_wait_period = Some(500);
    rig.notify();
    rig.turns_until(10 * 60_000, "upgrade end", ended);
    let gaps = spacing(&rig.requests());
    assert!(gaps.iter().all(|&g| g == 500), "the server's 500 ms, longer than the policy's 200 ms: {gaps:?}");
}

const BURST: u16 = 8;
const REST_MS: u32 = 30_000;

fn bursting() -> OtaPolicy {
    OtaPolicy { burst_blocks: BURST, burst_rest_ms: REST_MS, ..OtaPolicy::SLEEPY }
}

#[test]
fn after_a_burst_the_radio_rests() {
    let mut rig = Rig::joined(Some(bursting()));
    let image = make_image(1200, 9);
    rig.offer(&image);
    rig.notify();
    rig.turns_until(20 * 60_000, "upgrade end", ended);
    let r = rig.requests();
    assert_eq!(r.len(), whole(&image));
    let gaps = spacing(&r);
    for (i, g) in gaps.iter().enumerate() {
        let rests = (i + 1) % BURST as usize == 0;
        assert_eq!(*g >= REST_MS, rests, "request {}: {g} ms", i + 1);
        if rests {
            let (from, to) = (r[i].at + ANSWER_POLL_MS, r[i + 1].at);
            let frames = rig.frames(from, to);
            assert!(frames.iter().all(|f| f.1), "only polls in the rest: {frames:?}");
            let at: Vec<u32> = frames.iter().map(|f| f.0).collect();
            assert!(at.windows(2).all(|w| w[1] - w[0] == SLOW_MS), "at the long period: {at:?}");
            assert!(at.len() as u32 <= REST_MS / SLOW_MS + 1, "{at:?}");
        }
    }
}

#[test]
fn a_battery_change_in_a_rest_costs_nothing_already_stored() {
    let mut rig = Rig::joined(Some(bursting()));
    let image = make_image(1200, 10);
    rig.offer(&image);
    rig.notify();
    rig.turns_until(10 * 60_000, "the first burst", |rig| rig.net.coord.ota_blocks == BURST as u32);
    rig.turns_for(2_000);
    let stored = rig.net.air.borrow().ports[rig.port].nv.get(&(NvItem::OtaProgress as u8)).cloned().expect("a checkpoint before the rest");
    let offset = u32::from_le_bytes(stored[9..13].try_into().unwrap());
    assert_eq!(offset, BURST as u32 * 48, "the place after the last block taken");
    let before = rig.requests().len();
    rig.restart(ResetCause::PowerOn);
    rig.turns_until(20 * 60_000, "upgrade end", ended);
    let r = rig.requests();
    assert_eq!(r[before].offset, offset, "resumed at the checkpoint: {:?}", &r[before..before + 2]);
    assert_eq!(r.len(), whole(&image), "no block asked for twice");
    rig.turns_until(60_000, "activated", Rig::activated);
    assert_eq!(rig.staged(image.len()), image);
}

#[test]
fn the_application_can_refuse_to_start_and_to_continue() {
    let mut rig = Rig::joined(Some(bursting()));
    rig.stack.app_mut().refuse = Some(OtaStage::Start);
    let image = make_image(1200, 11);
    rig.offer(&image);
    rig.notify();
    rig.turns_for(3 * SLOW_MS);
    assert!(rig.net.coord.ota_queries >= 1, "the server was asked");
    assert_eq!(rig.net.coord.ota_block_requests, 0, "but no block");
    assert!(rig.net.air.borrow().ports[rig.port].staging.is_empty(), "the staging area not taken");
    assert_eq!(rig.stack.ota_state(), OtaState::Idle);

    rig.stack.app_mut().refuse = None;
    rig.notify();
    rig.turns_until(10 * 60_000, "the first burst", |rig| rig.net.coord.ota_blocks == BURST as u32);
    rig.stack.app_mut().refuse = Some(OtaStage::Continue);
    rig.turns_for(REST_MS + 2 * SLOW_MS);
    assert_eq!(rig.net.coord.ota_blocks, BURST as u32, "no block after the refusal");
    assert_eq!(rig.net.coord.ota_end, None, "and no Upgrade End Request");
    assert_eq!(rig.stack.ota_state(), OtaState::Idle);
    rig.stack.app_mut().refuse = None;
    rig.turns_until(HOUR_MS + 60_000, "the download again", |rig| rig.net.coord.ota_blocks > BURST as u32);
    let r = rig.requests();
    assert_eq!(r[BURST as usize].offset, BURST as u32 * 48, "resumed from the place stored at the refusal");
    rig.turns_until(20 * 60_000, "upgrade end", ended);
    rig.turns_until(60_000, "activated", Rig::activated);
    assert_eq!(rig.staged(image.len()), image);
}

#[test]
fn a_refusal_after_a_short_rest_stores_the_place_reached_and_a_restart_resumes_there() {
    let short_rest = OtaPolicy { burst_rest_ms: 5_000, ..bursting() };
    let mut rig = Rig::joined(Some(short_rest));
    let image = make_image(1200, 12);
    rig.offer(&image);
    rig.notify();
    rig.turns_until(10 * 60_000, "the first burst", |rig| rig.net.coord.ota_blocks == BURST as u32);
    rig.stack.app_mut().refuse = Some(OtaStage::Continue);
    rig.turns_for(short_rest.burst_rest_ms + 2 * SLOW_MS);
    assert_eq!((rig.stack.ota_state(), rig.net.coord.ota_blocks), (OtaState::Idle, BURST as u32), "refused before the second burst");
    let stored = rig.net.air.borrow().ports[rig.port].nv.get(&(NvItem::OtaProgress as u8)).cloned();
    let offset = stored.filter(|s| s.len() >= 13).map(|s| u32::from_le_bytes(s[9..13].try_into().unwrap()));
    assert_eq!(offset, Some(BURST as u32 * 48), "a rest this short stores no place, the refusal does: the place after the last block taken");
    let before = rig.requests().len();
    rig.restart(ResetCause::PowerOn);
    rig.turns_until(20 * 60_000, "upgrade end", ended);
    let r = rig.requests();
    assert_eq!(r[before].offset, BURST as u32 * 48, "resumed at the place stored at the refusal: {:?}", &r[before..before + 2]);
    assert_eq!(r.len(), whole(&image), "no block asked for twice");
}

#[test]
fn a_sleepy_client_asks_for_an_image_by_itself_every_period() {
    let period = 600_000;
    let mut rig = Rig::joined(Some(OtaPolicy { query_period_ms: period, ..OtaPolicy::SLEEPY }));
    let first = rig.net.coord.ota_queries;
    assert_eq!(first, 1, "the first query half a minute after the start");
    rig.turns_for(3 * period + 30_000);
    assert_eq!(rig.net.coord.ota_queries, first + 3, "one each period, without an Image Notify");
    let image = make_image(600, 12);
    rig.offer(&image);
    rig.turns_until(period + 60_000, "upgrade end", ended);
    assert_eq!(rig.net.coord.ota_end, Some(0x00));
}

#[test]
fn the_status_and_the_offset_can_be_read_while_downloading() {
    let mut rig = Rig::joined(Some(OtaPolicy { block_gap_ms: 5_000, ..OtaPolicy::SLEEPY }));
    assert_eq!(rig.read(0x0006), [0x00, 0x30, 0x00], "ImageUpgradeStatus Normal");
    let image = make_image(1200, 13);
    rig.offer(&image);
    rig.notify();
    rig.turns_until(10 * 60_000, "a few blocks", |rig| rig.net.coord.ota_blocks >= 3);
    assert_eq!(rig.read(0x0006), [0x00, 0x30, 0x01], "ImageUpgradeStatus Download in progress");
    let offset = rig.read(0x0001);
    let blocks = rig.net.coord.ota_blocks;
    assert_eq!(offset[..2], [0x00, 0x23]);
    let asked = rig.requests().last().unwrap().offset;
    let taken = u32::from_le_bytes(offset[2..6].try_into().unwrap());
    assert!(blocks >= 3 && (taken == asked || taken == asked + 48), "FileOffset: the octets taken, {taken} with {asked} asked last");
    assert_eq!(rig.read(0x0000), [[0x00, 0xF0].as_slice(), &COORD_EXT.to_le_bytes()].concat(), "UpgradeServerID: the server's IEEE address");
    assert_eq!(rig.read(0x0002)[..2], [0x00, 0x23], "CurrentFileVersion");
    assert_eq!(rig.read(0xFFFD), [0x00, 0x21, 0x04, 0x00], "ClusterRevision 4");
    assert_eq!(rig.read(0x0007), [[0x00, 0x21].as_slice(), &node().manufacturer_code.to_le_bytes()].concat(), "ManufacturerID, the code of its Query Next Image Request (ZCL8 Table 11-10)");
    assert_eq!(rig.read(0x0008), [[0x00, 0x21].as_slice(), &node().image_type.to_le_bytes()].concat(), "ImageTypeID, the image type of the same request, which the server's file matched");
    assert_eq!(rig.read(0x0003), [0x86], "an attribute the client does not have");
    rig.turns_until(20 * 60_000, "upgrade end", ended);
}

#[test]
fn a_deep_sleep_that_loses_the_memory_resumes_at_the_block_it_was_at() {
    let mut rig = Rig::joined(None);
    let image = make_image(3000, 14);
    rig.offer(&image);
    rig.notify();
    let mut lost = 0;
    let end = rig.now() + 20 * 60_000;
    while !ended(&rig) {
        assert!(rig.now() < end, "the download did not end");
        rig.turn();
        let deep = slept(rig.port).last().is_some_and(|s| s.depth == Depth::Deep);
        if deep && rig.stack.ota_state() == OtaState::Downloading {
            rig.restart(ResetCause::Wake);
            assert_eq!(rig.stack.ota_state(), OtaState::Downloading, "the state taken back from the hibernation record");
            lost += 1;
        }
    }
    assert!(lost as usize >= whole(&image), "the memory lost in every sleep of the download: {lost}");
    assert_eq!(rig.net.coord.ota_end, Some(0x00));
    assert_eq!(rig.requests().len(), whole(&image), "no block asked for twice");
    assert!(!rig.net.air.borrow().ports[rig.port].nv_written.contains(&(NvItem::OtaProgress as u8)), "no checkpoint written for an image below 4 KB");
    rig.turns_until(60_000, "activated", Rig::activated);
    assert_eq!(rig.staged(image.len()), image);
}

#[test]
fn a_whole_download_costs_one_request_and_one_poll_per_block() {
    let mut rig = Rig::joined(None);
    let image = make_image(9000, 15);
    rig.offer(&image);
    let (t0, heard) = (rig.now(), rig.net.air.borrow().ports[rig.port].listening(rig.now()));
    rig.notify();
    rig.turns_until(30 * 60_000, "upgrade end", ended);
    let r = rig.requests();
    let (first, last) = (r[0].at, r.last().unwrap().at);
    let polls = rig.polls(first, last + ANSWER_POLL_MS + 1);
    let frames = rig.frames(first - 1, last + ANSWER_POLL_MS + 1);
    let now = rig.net.air.borrow().ports[rig.port].listening(rig.now());
    let writes = rig.net.air.borrow().ports[rig.port].nv_written.iter().filter(|&&i| i == NvItem::OtaProgress as u8).count();
    let octets = |from: usize| {
        let air = rig.net.air.borrow();
        let mut n: Vec<usize> = air.log.iter().filter(|e| e.1 == from && e.0 > first && e.0 < last && mac::Header::parse(&e.2).is_some_and(|(h, _)| h.frame_type == mac::FRAME_DATA)).map(|e| e.2.len()).collect();
        n.sort();
        n.dedup();
        n
    };
    println!("MPDU octets: requests {:?}, answers {:?}", octets(rig.port), octets(rig.net.coord.id));
    println!(
        "blocks {} in {} ms, polls {}, frames sent {}, receiver on {} ms in {} windows since the notify at {t0}, checkpoints {writes}",
        r.len(),
        last - first,
        polls.len(),
        frames.len(),
        now.ms - heard.ms,
        now.switched_on - heard.switched_on
    );
    assert_eq!(r.len(), whole(&image));
    assert_eq!(polls.len(), r.len(), "one poll for each answer, none other");
    assert_eq!(frames.len(), 2 * r.len() + 2, "the request and the poll of each block, the poll for the answer to the query and the Upgrade End Request");
    assert_eq!(writes, image.len() / 0x1000, "a checkpoint for every 4 KB of the image");
    assert!(polls.iter().zip(&r).all(|(p, q)| p - q.at == ANSWER_POLL_MS), "each poll 100 ms after its request");
}


#[test]
fn no_block_is_asked_for_or_written_while_the_flash_may_not_be_written() {
    let mut rig = Rig::joined(None);
    let image = make_image(1200, 16);
    rig.offer(&image);
    rig.notify();
    rig.turns_until(10 * 60_000, "a few blocks", |rig| rig.net.coord.ota_blocks >= 3);
    rig.net.air.borrow_mut().ports[rig.port].nv_log.ready = false;
    let (asked, at) = (rig.net.coord.ota_block_requests, rig.now());
    rig.turns_for(3 * 60_000);
    let staged = rig.net.air.borrow().ports[rig.port].staging.iter().rposition(|b| *b != 0xFF);
    rig.turns_for(60_000);
    assert_eq!(rig.net.air.borrow().ports[rig.port].staging.iter().rposition(|b| *b != 0xFF), staged, "nothing written to the staging area");
    let r = rig.requests();
    assert!(r.len() as u32 <= asked + 1, "at most the request already sent: {:?}", &r[asked as usize - 1..]);
    assert!(rig.net.air.borrow().ports[rig.port].nv_log.refused >= 3, "asked once a minute");
    assert_eq!(rig.stack.ota_state(), OtaState::Downloading, "the download only waits");
    rig.net.air.borrow_mut().ports[rig.port].nv_log.supply_back();
    rig.turns_until(10 * 60_000, "upgrade end", ended);
    let after: Vec<&Request> = r.iter().filter(|q| q.at > at).collect();
    assert!(after.iter().all(|q| q.at < at + 1_000), "no request while the flash was not ready: {after:?}");
    rig.turns_until(60_000, "activated", Rig::activated);
    assert_eq!(rig.staged(image.len()), image);
}
