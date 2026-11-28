use zigbee::hal::{AppItem, Hal};
use zigbee::mac::{self, Role};
use zigbee::nwk;
use zigbee::stack::{Application, Attr, AttrInfo, CommissioningStatus, Cx, Endpoint, Event, NodeInfo, Peer, PollRate, Request, Stack, State, Status, ZclCommand};
use zigbee::util::Long;
use zigbee_sensors::ias_zone::{self as zone, Enroll, IasZone, Told};
use zigbee_sim::plain::{Net, Plain, NODE};
use zigbee_sim::rig::hal;
use zigbee_sim::COORD_EXT;

const EP: u8 = 1;
const ZONE: u16 = IasZone::CLUSTER;
const RECORD: AppItem = AppItem::new(30);
const DEVICE_EXT: u64 = 0x00124B00_0000_1A50;
const STRANGER: u16 = 0x7C7C;
const POLLS: PollRate = PollRate { long_ms: 30_000, short_ms: 500 };
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: 0x0104, device_id: 0x0402, device_version: 0, in_clusters: &[ZONE], out_clusters: &[] }];
const NOT_AUTHORIZED: u8 = 0x7E;
const ZDO_NOT_AUTHORIZED: u8 = 0x8D;
const T_EUI64: u8 = 0xF0;
const FC_TO_SERVER: u8 = 0x01;
const FC_TO_CLIENT: u8 = 0x09;

struct Sensor {
    zone: IasZone,
    told: Vec<Told>,
}

impl Sensor {
    fn new(method: Enroll) -> Sensor {
        Sensor { zone: IasZone::new(EP, RECORD, zone::CONTACT, method, zone::RESTORE_NOTIFY), told: Vec::new() }
    }
}

fn ours(ep: u8, cluster: u16) -> bool {
    (ep, cluster) == (EP, ZONE)
}

impl Application for Sensor {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if ours(ep, cluster) && mfr.is_none() {
            self.zone.attributes(each);
        }
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        assert_eq!(self.zone.read(at.id, out), Status::SUCCESS, "{at:?}");
    }

    fn check(&self, at: Attr, _value: &[u8]) -> Status {
        self.zone.check(at.id)
    }

    fn write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, value: &[u8]) {
        self.zone.write(cx, at.id, value);
    }

    fn commands(&self, ep: u8, cluster: u16, generated: bool) -> &[u8] {
        match ours(ep, cluster) {
            true => self.zone.commands(generated),
            false => &[],
        }
    }

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        let status = self.zone.command(cx, c);
        self.told.extend(self.zone.take_told());
        status
    }

    fn accepts(&self, ep: u8, cluster: u16, request: Request, from: Peer) -> bool {
        self.zone.accepts(ep, cluster, request, from)
    }

    fn event<H: Hal>(&mut self, cx: &mut Cx<'_, H>, event: Event<'_>) {
        self.zone.event(cx, &event);
        self.told.extend(self.zone.take_told());
    }

    fn tick<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        self.zone.tick(cx, now);
    }

    fn next_deadline(&self, _now: u32, _joined: bool) -> Option<u32> {
        self.zone.next_deadline()
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, joined: bool) {
        cx.set_poll(POLLS);
        self.zone.restore(cx, joined);
    }

    fn factory_reset<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.zone.reset(cx);
    }
}

type Rig = zigbee_sim::rig::Rig<Plain, Sensor>;

fn node() -> NodeInfo {
    NodeInfo { role: Role::EndDevice { rx_on_when_idle: false }, mains_powered: false, ..NODE }
}

fn run_until(rig: &mut Rig, most_ms: u32, what: &str, done: impl Fn(&Rig) -> bool) {
    for _ in 0..most_ms {
        if done(rig) {
            return;
        }
        rig.run(1);
    }
    assert!(done(rig), "{what} within {most_ms} ms");
}

fn up(rig: &Rig) -> bool {
    rig.stack.state() == State::Up && rig.stack.commissioning_status() == CommissioningStatus::Success
}

fn sensor(method: Enroll) -> Rig {
    let mut net = Net::new();
    net.coord.holds_for_sleepy = true;
    let port = net.air.borrow_mut().add_port(DEVICE_EXT);
    let stack = Stack::with(hal(&net, port), node(), |_| Sensor::new(method));
    let mut rig = Rig { net, port, stack, seq: 0x80 };
    run_until(&mut rig, 30_000, "the sleepy zone joined", up);
    rig
}

fn restart(rig: &mut Rig, method: Enroll) {
    rig.net.air.borrow_mut().ports[rig.port].queue.clear();
    rig.stack = Stack::with(hal(&rig.net, rig.port), node(), |_| Sensor::new(method));
    run_until(rig, 30_000, "the zone back on its network", up);
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Frame {
    at: u32,
    dst: u16,
    fc: u8,
    seq: u8,
    cmd: u8,
    payload: Vec<u8>,
}

fn sent(rig: &Rig, since: u32, cluster: u16) -> Vec<Frame> {
    let mut seqs = Vec::new();
    let mut out = Vec::new();
    for (at, _, h, p) in rig.net.timed_nwk_sent_by(rig.port, since) {
        if h.frame_type != nwk::FRAME_DATA || h.src != rig.short() || p.first().is_none_or(|fc| fc & 3 != 0) || seqs.contains(&h.seq) {
            continue;
        }
        if p.len() < 11 || u16::from_le_bytes([p[2], p[3]]) != cluster || u16::from_le_bytes([p[4], p[5]]) != 0x0104 {
            continue;
        }
        seqs.push(h.seq);
        out.push(Frame { at, dst: h.dst, fc: p[8], seq: p[9], cmd: p[10], payload: p[11..].to_vec() });
    }
    out
}

fn zone_sent(rig: &Rig, since: u32, cmd: u8) -> Vec<Frame> {
    sent(rig, since, ZONE).into_iter().filter(|f| f.fc & 0x0B == FC_TO_CLIENT && f.cmd == cmd).collect()
}

fn requests(rig: &Rig, since: u32) -> Vec<Frame> {
    zone_sent(rig, since, zone::ZONE_ENROLL_REQUEST)
}

fn notifications(rig: &Rig, since: u32) -> Vec<Frame> {
    zone_sent(rig, since, zone::ZONE_STATUS_CHANGE_NOTIFICATION)
}

fn from(rig: &mut Rig, src: u16, cluster: u16, zcl: &[u8]) {
    let (ep, profile, src_ep) = if cluster == 0x0021 { (0, 0x0000, 0) } else { (EP, 0x0104, 1) };
    let aps = rig.net.coord.aps_frame(0x40, ep, cluster, profile, src_ep, zcl);
    let mut h = rig.net.coord.header(nwk::FRAME_DATA, rig.short(), 30);
    h.src = src;
    rig.net.coord.nwk_send(h, &aps, None);
}

fn to_zone(rig: &mut Rig, src: u16, seq: u8, cmd: u8, payload: &[u8]) {
    let zcl = [&[FC_TO_SERVER, seq, cmd][..], payload].concat();
    from(rig, src, ZONE, &zcl);
}

fn enroll_response(rig: &mut Rig, src: u16, seq: u8, code: u8, zone_id: u8) {
    to_zone(rig, src, seq, zone::ZONE_ENROLL_RESPONSE, &[code, zone_id]);
    rig.run(zone::UNENROLLED_POLL_MS + 1_000);
}

fn global(rig: &mut Rig, cmd: u8, payload: &[u8]) -> Vec<u8> {
    let short = rig.short();
    let before = rig.net.coord.zcl_rx.len();
    let seq = rig.net.coord.zcl_ep(short, EP, ZONE, 0x00, cmd, payload);
    run_until(rig, 20_000, "the answer of the zone", |rig| rig.net.coord.zcl_rx[before..].iter().any(|(s, c, f)| *s == short && *c == ZONE && f.get(1) == Some(&seq)));
    let (_, _, f) = rig.net.coord.zcl_rx[before..].iter().find(|(s, c, f)| *s == short && *c == ZONE && f.get(1) == Some(&seq)).unwrap();
    f[2..].to_vec()
}

fn write_cie(rig: &mut Rig, ext: u64) -> Vec<u8> {
    let record = [&zone::IAS_CIE_ADDRESS.to_le_bytes()[..], &[T_EUI64], &ext.to_le_bytes()].concat();
    let rsp = global(rig, 0x02, &record);
    assert_eq!(rsp[0], 0x04, "Write Attributes Response");
    rsp[1..].to_vec()
}

fn read(rig: &mut Rig, id: u16) -> Vec<u8> {
    let rsp = global(rig, 0x00, &id.to_le_bytes());
    assert_eq!(rsp[..4], [&[0x01][..], &id.to_le_bytes(), &[0x00]].concat(), "Read Attributes Response, SUCCESS");
    rsp[5..].to_vec()
}

fn state(rig: &mut Rig) -> (u8, u8, u64) {
    let state = read(rig, zone::ZONE_STATE)[0];
    let id = read(rig, zone::ZONE_ID)[0];
    let cie = u64::from_le_bytes(read(rig, zone::IAS_CIE_ADDRESS).try_into().unwrap());
    (state, id, cie)
}

fn asked(rig: &mut Rig, since: u32) -> Frame {
    run_until(rig, 20_000, "a Zone Enroll Request", |rig| !requests(rig, since).is_empty());
    requests(rig, since).remove(0)
}

fn enrolled(method: Enroll, zone_id: u8) -> Rig {
    let mut rig = sensor(method);
    assert_eq!(write_cie(&mut rig, COORD_EXT), [0x00]);
    enroll_response(&mut rig, 0x0000, 0x33, 0, zone_id);
    assert_eq!(state(&mut rig), (zone::ENROLLED, zone_id, COORD_EXT));
    rig
}

fn polls(rig: &Rig, since: u32) -> Vec<u32> {
    let air = rig.net.air.borrow();
    let sent = air.log.iter().filter(|e| e.1 == rig.port && e.0 >= since).filter_map(|(at, _, f)| mac::Header::parse(f).map(|(h, off)| (*at, h, f.get(off).copied())));
    sent.filter(|(_, h, cmd)| h.frame_type == mac::FRAME_CMD && *cmd == Some(mac::CMD_DATA_REQ)).map(|(at, _, _)| at).collect()
}

fn longest_gap(at: &[u32]) -> u32 {
    at.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(0)
}

fn set_status(rig: &mut Rig, bits: u16) {
    rig.stack.with_app(|app, cx| app.zone.set_status(cx, bits));
}

#[test]
fn auto_enroll_request_asks_as_soon_as_the_address_is_written() {
    let mut rig = sensor(Enroll::AutoRequest);
    rig.run(20_000);
    assert!(requests(&rig, 0).is_empty(), "no request before IAS_CIE_Address is written: the zone never looks for a CIE itself (ZCL8 8.2.2.1.3)");
    let since = rig.net.now();
    assert_eq!(write_cie(&mut rig, COORD_EXT), [0x00]);
    let request = asked(&mut rig, since);
    assert_eq!(request.dst, 0x0000, "to IAS_CIE_Address (ZCL8 8.2.2.1.2.1)");
    assert_eq!(request.payload, [&zone::CONTACT.to_le_bytes()[..], &NODE.manufacturer_code.to_le_bytes()].concat(), "ZoneType and the manufacturer code (ZCL8 8.2.2.3.2)");
    assert_eq!(state(&mut rig), (zone::NOT_ENROLLED, zone::NO_ZONE_ID, COORD_EXT));
    enroll_response(&mut rig, 0x0000, request.seq, 0, 7);
    assert_eq!(state(&mut rig), (zone::ENROLLED, 7, COORD_EXT));
    assert_eq!(rig.stack.app().told, [Told::Enrolled { zone_id: 7 }]);
    assert_eq!(requests(&rig, since).len(), 1, "one request");
}

#[test]
fn trip_to_pair_asks_only_when_tripped() {
    let mut rig = sensor(Enroll::TripToPair);
    rig.stack.with_app(|app, cx| app.zone.trip(cx));
    rig.run(5_000);
    assert!(requests(&rig, 0).is_empty(), "no CIE to ask yet");
    let since = rig.net.now();
    assert_eq!(write_cie(&mut rig, COORD_EXT), [0x00]);
    rig.run(60_000);
    assert!(requests(&rig, since).is_empty(), "the address alone asks nothing");
    let tripped = rig.net.now();
    rig.stack.with_app(|app, cx| app.zone.trip(cx));
    let request = asked(&mut rig, tripped);
    assert_eq!(request.payload[..2], zone::CONTACT.to_le_bytes());
    enroll_response(&mut rig, 0x0000, request.seq, 0, 4);
    assert_eq!(state(&mut rig), (zone::ENROLLED, 4, COORD_EXT));
    let after = rig.net.now();
    rig.stack.with_app(|app, cx| app.zone.trip(cx));
    rig.run(5_000);
    assert!(requests(&rig, after).is_empty(), "an enrolled zone does not ask again");
}

#[test]
fn an_unasked_enroll_response_enrolls() {
    let mut rig = sensor(Enroll::TripToPair);
    assert_eq!(write_cie(&mut rig, COORD_EXT), [0x00]);
    enroll_response(&mut rig, 0x0000, 0x51, 0, 3);
    assert_eq!(state(&mut rig), (zone::ENROLLED, 3, COORD_EXT), "auto-enroll-response (ZCL8 8.2.2.1.3)");
    assert_eq!(rig.stack.app().told, [Told::Enrolled { zone_id: 3 }]);
    assert!(requests(&rig, 0).is_empty());
}

#[test]
fn a_refusing_enroll_response_leaves_the_zone_unenrolled() {
    for code in [1, 2, 3] {
        let mut rig = sensor(Enroll::AutoRequest);
        let since = rig.net.now();
        assert_eq!(write_cie(&mut rig, COORD_EXT), [0x00]);
        let request = asked(&mut rig, since);
        enroll_response(&mut rig, 0x0000, request.seq, code, 9);
        assert_eq!(state(&mut rig), (zone::NOT_ENROLLED, zone::NO_ZONE_ID, COORD_EXT), "code {code} (ZCL8 Table 8-10)");
        assert_eq!(rig.stack.app().told, [Told::Refused { code }]);
        set_status(&mut rig, zone::ALARM1);
        rig.run(5_000);
        assert!(notifications(&rig, since).is_empty(), "code {code}: not enrolled, nothing notified");
    }
}

#[test]
fn an_enroll_response_from_anyone_but_the_cie_changes_nothing() {
    let mut rig = sensor(Enroll::TripToPair);
    let since = rig.net.now();
    enroll_response(&mut rig, 0x0000, 0x40, 0, 5);
    assert_eq!(state(&mut rig), (zone::NOT_ENROLLED, zone::NO_ZONE_ID, 0), "no IAS_CIE_Address to check the sender against");
    assert_eq!(write_cie(&mut rig, COORD_EXT), [0x00]);
    enroll_response(&mut rig, STRANGER, 0x41, 0, 6);
    assert_eq!(state(&mut rig), (zone::NOT_ENROLLED, zone::NO_ZONE_ID, COORD_EXT), "ZCL8 8.2.2.2.1.2: the sender is checked against IAS_CIE_Address");
    assert!(rig.stack.app().told.is_empty());
    let refusals: Vec<(u16, Vec<u8>)> = sent(&rig, since, ZONE).into_iter().filter(|f| f.fc & 3 == 0 && f.cmd == 0x0B).map(|f| (f.dst, f.payload)).collect();
    assert_eq!(refusals, [(0x0000, vec![zone::ZONE_ENROLL_RESPONSE, NOT_AUTHORIZED]), (STRANGER, vec![zone::ZONE_ENROLL_RESPONSE, NOT_AUTHORIZED])], "Default Response NOT_AUTHORIZED");
    let stranger_write = [&zone::IAS_CIE_ADDRESS.to_le_bytes()[..], &[T_EUI64], &0x1122u64.to_le_bytes()].concat();
    from(&mut rig, STRANGER, ZONE, &[&[0x00, 0x42, 0x02][..], &stranger_write].concat());
    rig.run(3_000);
    assert_eq!(state(&mut rig).2, COORD_EXT, "nor may a stranger write another address");
    let read_since = rig.net.now();
    from(&mut rig, STRANGER, ZONE, &[0x00, 0x43, 0x00, 0x00, 0x00]);
    rig.run(zone::UNENROLLED_POLL_MS + 1_000);
    let answers: Vec<(u16, u8, Vec<u8>)> = sent(&rig, read_since, ZONE).into_iter().map(|f| (f.dst, f.cmd, f.payload)).collect();
    assert_eq!(answers, [(STRANGER, 0x01, vec![0x00, 0x00, 0x00, 0x30, zone::NOT_ENROLLED])], "anyone may read the zone");
}

#[test]
fn a_status_change_is_notified_to_the_cie_with_the_zone_id_and_the_delay() {
    let mut rig = enrolled(Enroll::AutoRequest, 7);
    rig.run(20_000);
    let since = rig.net.now();
    set_status(&mut rig, zone::ALARM1 | zone::SUPERVISION_NOTIFY);
    run_until(&mut rig, 10_000, "a notification", |rig| !notifications(rig, since).is_empty());
    let first = notifications(&rig, since).remove(0);
    assert_eq!(first.dst, 0x0000);
    assert_eq!(first.payload, [0x21, 0x00, 0x00, 7, 0x00, 0x00], "ZoneStatus Alarm1 with the zone's Restore Notify and not Supervision Notify, Extended Status 0, Zone ID 7, Delay 0 (ZCL8 8.2.2.3.1)");
    assert_eq!(read(&mut rig, zone::ZONE_STATUS), [0x21, 0x00]);
    rig.run(10_000);
    set_status(&mut rig, zone::ALARM1 | zone::RESTORE_NOTIFY);
    rig.run(5_000);
    assert_eq!(notifications(&rig, since).len(), 1, "no change, no notification");
    let coord = rig.net.coord.id;
    rig.net.air.borrow_mut().ports[coord].powered = false;
    let changed = rig.net.now();
    set_status(&mut rig, zone::TAMPER);
    rig.run(3_000);
    rig.net.air.borrow_mut().ports[coord].powered = true;
    let short = rig.short();
    let heard = |rig: &Rig| rig.net.coord.zcl_rx.iter().filter(|(s, c, f)| *s == short && *c == ZONE && f[2] == zone::ZONE_STATUS_CHANGE_NOTIFICATION && f[3] == 0x24).map(|(_, _, f)| f[3..].to_vec()).collect::<Vec<_>>();
    run_until(&mut rig, 60_000, "the notification of the tamper heard", |rig| !heard(rig).is_empty());
    let got = heard(&rig).remove(0);
    let delay = u16::from_le_bytes([got[4], got[5]]);
    assert_eq!(got[..4], [0x24, 0x00, 0x00, 7]);
    assert!(delay >= 12, "the parent away for 3 s: Delay {delay} quarter-seconds from the change to the frame that got through");
    assert!(notifications(&rig, changed).len() >= 2, "tried again: {:?}", notifications(&rig, changed));
}

#[test]
fn a_change_before_enrollment_is_readable_but_not_notified() {
    let mut rig = sensor(Enroll::TripToPair);
    assert_eq!(write_cie(&mut rig, COORD_EXT), [0x00]);
    set_status(&mut rig, zone::ALARM1);
    rig.run(10_000);
    assert_eq!(read(&mut rig, zone::ZONE_STATUS), [0x21, 0x00]);
    assert!(notifications(&rig, 0).is_empty());
}

#[test]
fn an_unenrolled_sleepy_zone_polls_at_least_every_seven_seconds() {
    let mut rig = sensor(Enroll::TripToPair);
    let joined = rig.net.now();
    rig.run(3_600_000);
    let unenrolled = polls(&rig, joined);
    assert!(longest_gap(&unenrolled) <= zone::UNENROLLED_POLL_MS, "ZCL8 8.2.2.1.3: an hour unenrolled, the longest gap {} ms", longest_gap(&unenrolled));
    let fast: Vec<u32> = unenrolled.iter().copied().filter(|at| *at < joined + zone::FAST_AFTER_JOIN_MS - 1_000).collect();
    assert!(longest_gap(&fast) <= 2_000, "every 2 s or less after the join (should): {}", longest_gap(&fast));
    assert_eq!(write_cie(&mut rig, COORD_EXT), [0x00]);
    enroll_response(&mut rig, 0x0000, 0x60, 0, 2);
    assert!(rig.stack.app().zone.enrolled(), "enrolled; read back from the zone: a frame held for it lives 7.68 s, its long period is 30 s");
    rig.run(30_000);
    let since = rig.net.now();
    rig.run(300_000);
    let after = polls(&rig, since);
    assert!(after.windows(2).all(|w| w[1] - w[0] == POLLS.long_ms), "enrolled, the long period again: {after:?}");
}

#[test]
fn a_bind_request_for_the_zone_cluster_from_a_stranger_is_not_authorized() {
    let mut rig = sensor(Enroll::TripToPair);
    assert_eq!(write_cie(&mut rig, COORD_EXT), [0x00]);
    let bind = [&[0x70][..], &DEVICE_EXT.to_le_bytes(), &[EP], &ZONE.to_le_bytes(), &[3], &0x00124B00_0000_7C7Cu64.to_le_bytes(), &[1]].concat();
    let since = rig.net.now();
    from(&mut rig, STRANGER, 0x0021, &bind);
    rig.run(5_000);
    let answers: Vec<(u16, Vec<u8>)> = rig.net.timed_nwk_sent_by(rig.port, since).into_iter().filter(|(_, _, h, p)| h.frame_type == nwk::FRAME_DATA && p.len() > 9 && u16::from_le_bytes([p[2], p[3]]) == 0x8021).map(|(_, _, h, p)| (h.dst, p[8..].to_vec())).collect();
    assert_eq!(answers[0], (STRANGER, vec![0x70, ZDO_NOT_AUTHORIZED]), "ZCL8 8.2.2.1.3");
    assert!(!rig.stack.with_app(|_, cx| cx.has_binding(EP, ZONE)));
    let mut by_cie = DEVICE_EXT.to_le_bytes().to_vec();
    by_cie.extend_from_slice(&[EP]);
    by_cie.extend_from_slice(&ZONE.to_le_bytes());
    by_cie.push(3);
    by_cie.extend_from_slice(&COORD_EXT.to_le_bytes());
    by_cie.push(1);
    rig.net.coord.zdo(rig.short(), 0x0021, &by_cie);
    rig.run(5_000);
    assert!(rig.stack.with_app(|_, cx| cx.has_binding(EP, ZONE)), "the CIE binds");
}

#[test]
fn the_enrollment_survives_a_battery_change_and_a_reset_to_factory_forgets_it() {
    let mut rig = enrolled(Enroll::AutoRequest, 7);
    restart(&mut rig, Enroll::AutoRequest);
    assert_eq!(state(&mut rig), (zone::ENROLLED, 7, COORD_EXT), "from the zone's record in NV");
    let since = rig.net.now();
    set_status(&mut rig, zone::ALARM2);
    run_until(&mut rig, 10_000, "a notification after the restart", |rig| !notifications(rig, since).is_empty());
    assert_eq!(notifications(&rig, since)[0].payload[..4], [0x22, 0x00, 0x00, 7]);
    assert!(requests(&rig, 0).iter().all(|r| r.at < since), "an enrolled zone does not ask after a restart");
    rig.stack.with_app(|_, cx| cx.factory_reset());
    rig.run(1_000);
    run_until(&mut rig, 120_000, "the zone joined again", up);
    assert_eq!(state(&mut rig), (zone::NOT_ENROLLED, zone::NO_ZONE_ID, 0), "a reset forgets the enrollment");
    let again = rig.net.now();
    assert_eq!(write_cie(&mut rig, COORD_EXT), [0x00], "a new CIE address taken again");
    let request = asked(&mut rig, again);
    enroll_response(&mut rig, 0x0000, request.seq, 0, 9);
    assert_eq!(state(&mut rig), (zone::ENROLLED, 9, COORD_EXT), "enrolled again");
    restart(&mut rig, Enroll::AutoRequest);
    assert_eq!(state(&mut rig), (zone::ENROLLED, 9, COORD_EXT));
}

#[test]
fn an_enrolled_zone_refuses_a_new_cie_address() {
    let mut rig = enrolled(Enroll::TripToPair, 1);
    assert_eq!(write_cie(&mut rig, 0x00124B00_0000_9999), [NOT_AUTHORIZED, 0x10, 0x00], "ZCL8 8.2.2.1.2.1: the implementation's choice");
    assert_eq!(state(&mut rig), (zone::ENROLLED, 1, COORD_EXT));
}

#[test]
fn the_attributes_and_commands_of_the_zone_can_be_discovered() {
    let mut rig = sensor(Enroll::TripToPair);
    let rsp = global(&mut rig, 0x0C, &[0x00, 0x00, 10]);
    assert_eq!(rsp, [0x0D, 1, 0x00, 0x00, 0x30, 0x01, 0x00, 0x31, 0x02, 0x00, 0x19, 0x10, 0x00, 0xF0, 0x11, 0x00, 0x20, 0xFD, 0xFF, 0x21]);
    assert_eq!(read(&mut rig, zone::CLUSTER_REVISION), [2, 0]);
    assert_eq!(read(&mut rig, zone::ZONE_TYPE), zone::CONTACT.to_le_bytes());
    assert_eq!(global(&mut rig, 0x11, &[0x00, 10]), [0x12, 1, 0x00]);
    assert_eq!(global(&mut rig, 0x13, &[0x00, 10]), [0x14, 1, 0x00, 0x01]);
}
