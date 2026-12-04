use super::*;
use zigbee::hal::{
    BlackBoxStore, Clock, Entropy, ExtraPanRadio, HalCounters, NoiseRadio, Nv, NvId, OtaStorage, ParentRadio, Platform, Radio, ResetCause, Retain, RxMeta, TimedRadio, ZclObserver,
};
use zigbee::stack::Stack;
use zigbee_light::Identity;

#[derive(Default)]
struct Scripted {
    random: Vec<u32>,
    now: u32,
    busy: bool,
    queue: Vec<Vec<u8>>,
    pan: Option<u16>,
}

impl Clock for Scripted {
    fn now_ms(&mut self) -> u32 {
        self.now
    }
}

impl Entropy for Scripted {
    fn random(&mut self) -> u32 {
        if self.random.is_empty() {
            7
        } else {
            self.random.remove(0)
        }
    }
}

impl Radio for Scripted {
    fn ieee(&mut self) -> u64 {
        0x00124B0000000042
    }
    fn set_channel(&mut self, _channel: u8) {}
    fn set_filter(&mut self, _pan: u16, _short: u16) {}
    fn transmit(&mut self, _mpdu: &[u8]) -> TxStatus {
        if self.busy {
            TxStatus::ChannelBusy
        } else {
            TxStatus::Sent
        }
    }
    fn receive(&mut self, buf: &mut [u8; 127]) -> Option<RxMeta> {
        let mpdu = self.queue.pop()?;
        buf[..mpdu.len()].copy_from_slice(&mpdu);
        Some(RxMeta { len: mpdu.len(), lqi: 255, rssi: -40, end_us: 0 })
    }
    fn tx_attempts(&mut self) -> u8 {
        1
    }
    fn energy_detect(&mut self, _channel: u8) -> u8 {
        0
    }
}

impl ParentRadio for Scripted {
    fn indirect_pending(&mut self, _short: &[u16], _ext: &[u64]) {}
    fn poll_children(&mut self, _short: &[u16]) {}
}

impl TimedRadio for Scripted {
    fn transmit_at(&mut self, _mpdu: &[u8], _at_us: u32) {}
}

impl NoiseRadio for Scripted {
    fn noise_dbm(&mut self) -> Option<i8> {
        None
    }
}

impl ExtraPanRadio for Scripted {
    fn extra_pan(&mut self, pan: u16) {
        self.pan = Some(pan);
    }
}

impl Nv for Scripted {
    fn nv_load(&mut self, _item: NvId, _buf: &mut [u8]) -> Option<usize> {
        None
    }
    fn nv_store(&mut self, _item: NvId, _data: &[u8]) {}
    fn nv_store_pair(&mut self, _a: NvId, _a_data: &[u8], _b: NvId, _b_data: &[u8]) {}
    fn nv_erase(&mut self) {}
}

impl OtaStorage for Scripted {
    fn ota_begin(&mut self, _size: u32) -> bool {
        false
    }
    fn ota_resume(&mut self, _image_len: u32) -> bool {
        false
    }
    fn ota_write(&mut self, _offset: u32, _data: &[u8]) {}
    fn ota_activate(&mut self) {}
}

impl Platform for Scripted {
    fn reset_cause(&mut self) -> ResetCause {
        ResetCause::PowerOn
    }
    fn counters(&mut self) -> HalCounters {
        HalCounters::default()
    }
}

impl Retain for Scripted {
    fn retain(&mut self, _data: &[u8]) {}
    fn retained(&mut self, _buf: &mut [u8]) -> Option<usize> {
        None
    }
}

impl BlackBoxStore for Scripted {
    fn black_box(&mut self) -> Option<&mut zigbee::BlackBox> {
        None
    }
    fn black_box_ref(&self) -> Option<&zigbee::BlackBox> {
        None
    }
}

impl ZclObserver for Scripted {
    fn zcl_received(&mut self, _src: u16, _cluster: u16, _cmd: u8, _frame_control: u8, _lqi: u8, _rssi: i8) {}
}

impl zigbee::hal::Hal for Scripted {
    type ParentRadio = zigbee::hal::Present;
    type TimedRadio = zigbee::hal::Present;
    type NoiseRadio = zigbee::hal::Present;
    type SleepyRadio = zigbee::hal::Absent;
    type ExtraPanRadio = zigbee::hal::Present;
    type OtaStorage = zigbee::hal::Present;
    type Retain = zigbee::hal::Present;
    type BlackBoxStore = zigbee::hal::Present;
    type ZclObserver = zigbee::hal::Present;
}

const IDENTITY: Identity = Identity {
    manufacturer: "t",
    model: "t",
    sw_build: "t",
    manufacturer_code: 0x1141,
    app_version: 1,
    hw_version: 1,
    color_temperature: false,
    ct_min: 153,
    ct_max: 454,
    color: false,
    image_type: 0x0390,
    file_version: 1,
    touchlink_master_key: None,
    install_code: None,
    role: zigbee::mac::Role::Router,
    mains_powered: true,
};

static ENDPOINT_1: [u16; LightApp::clusters(&IDENTITY).len() + 2] = with_sensing(LightApp::clusters(&IDENTITY));

type Bulb = Stack<Scripted, Sensing<LightApp>>;

fn bulb(now: u32) -> Bulb {
    let hal = Scripted { now, ..Scripted::default() };
    Stack::with(hal, IDENTITY.node(), |now| Sensing::new(now, LightApp::new(now, &IDENTITY), IDENTITY.manufacturer_code, &ENDPOINT_1))
}

fn sensing(random: Vec<u32>, busy: bool, drained: bool) -> Bulb {
    let mut b = bulb(100_000);
    b.hal.queue = vec![vec![0x00]; if drained { 0 } else { 5 }];
    b.step();
    let s = &mut b.app_mut().s;
    (s.rate, s.started, s.next_probe) = (5, 0, 100_000);
    (b.hal.random, b.hal.busy) = (random, busy);
    b
}

fn probe_at(b: &mut Bulb, now: u32) -> u32 {
    b.with_app(|app, cx| app.probe(cx, now));
    b.app().s.next_probe
}

#[test]
fn a_probe_waits_two_to_nine_milliseconds_for_the_radio_to_drain() {
    let mut b = sensing(vec![3], false, false);
    assert!(b.with_app(|_, cx| !cx.rx_drained()), "frames were still coming in the last step");
    assert_eq!(probe_at(&mut b, 100_000), 100_005);
}

#[test]
fn a_probe_sent_waits_a_period_less_an_eighth_plus_up_to_a_quarter_and_one_not_sent_tries_again_soon() {
    let mut b = sensing(vec![50], false, true);
    assert!(b.with_app(|_, cx| cx.rx_drained()));
    assert_eq!(probe_at(&mut b, 100_000), 100_000 + 200 - 25 + 50);
    assert_eq!(b.app().s.seq, 1, "the next probe's number");
    let mut b = sensing(vec![3], true, true);
    assert_eq!(probe_at(&mut b, 100_000), 100_005);
    assert_eq!(b.app().s.seq, 0, "the same number again");
}

#[test]
fn the_same_light_again_is_no_change() {
    let mut b = bulb(100_000);
    let light = |b: &mut Bulb, level: u8| b.with_app(|app, cx| app.light(cx, true, level, 300));
    light(&mut b, 100);
    light(&mut b, 100);
    assert_eq!(b.app().s.light_changes, 0);
    light(&mut b, 101);
    assert_eq!(b.app().s.light_changes, 1);
}

#[test]
fn the_sensing_clusters_are_those_of_endpoint_1() {
    assert!(ours(1, OCCUPANCY) && ours(1, SENSE));
    assert!(!ours(2, OCCUPANCY) && !ours(2, SENSE) && !ours(1, 0x0006));
    assert_eq!(ENDPOINT_1[ENDPOINT_1.len() - 2..], CLUSTERS);
}

#[test]
fn activity_is_reported_again_as_soon_as_probes_are_switched_back_on_however_long_after() {
    let mut b = sensing(Vec::new(), false, true);
    (b.app_mut().s.activity_rate, b.app_mut().s.next_activity) = (1, 100_000);
    b.with_app(|app, cx| app.write_value(cx, SENSE, A_RATE, &[0]));
    let later = 100_000 + 0x8000_0000 + 1_000;
    b.hal.now = later;
    b.with_app(|app, cx| app.write_value(cx, SENSE, A_RATE, &[5]));
    assert_eq!(b.app().s.next_activity, later);
    assert_eq!(b.hal.pan, Some(probe::PAN), "the radio takes the probes again");
}

#[test]
fn a_sensing_bulb_wants_every_poll_on_its_network_and_one_that_does_not_sense_the_lamp_s_deadline() {
    let mut b = bulb(1_000);
    let lamp = |b: &Bulb, now: u32, joined: bool| b.app().app().next_deadline(now, joined);
    assert_eq!(b.app().next_deadline(1_000, true), lamp(&b, 1_000, true));
    b.app_mut().s.rate = 5;
    assert_eq!(b.app().next_deadline(1_000, true), Some(1_000));
    assert_eq!(b.app().next_deadline(1_234, true), Some(1_234));
    assert_eq!(b.app().next_deadline(1_234, false), lamp(&b, 1_234, false), "off its network it does not sense");
}

#[test]
fn every_field_of_the_sensing_is_in_the_dump() {
    let dump = |b: &Bulb| {
        let mut out = String::new();
        b.app().dump_state(&mut out).unwrap();
        out
    };
    let before = dump(&bulb(1_000));
    assert!(before.lines().any(|l| l.starts_with("sense Sense")), "{before}");
    assert!(before.lines().any(|l| l.starts_with("light_known false")), "and the lamp's before it");
    let changes: [fn(&mut Sense); 13] = [
        |s| s.paused = !s.paused,
        |s| s.rate += 1,
        |s| s.started += 1,
        |s| s.next_probe += 1,
        |s| s.seq += 1,
        |s| s.light = Some((true, 1, 2)),
        |s| s.light_changes += 1,
        |s| s.reported += 1,
        |s| s.last_report += 1,
        |s| s.activity_rate += 1,
        |s| s.next_activity += 1,
        |s| s.moving = true,
        |s| s.core.hour += 1,
    ];
    for change in changes {
        let mut b = bulb(1_000);
        change(&mut b.app_mut().s);
        assert_ne!(dump(&b), before);
    }
}

#[test]
fn the_record_bound_covers_the_lamp_s_records_and_the_sensing_s() {
    assert_eq!((RECORD.get(), NV_LAST, LightApp::NV_LAST), (19, 24, 24));
}

#[test]
fn the_list_of_endpoint_1_is_the_lamp_s_and_the_sensing_s_last() {
    assert_eq!(with_sensing::<4>(&[0x0000, 0x0006]), [0x0000, 0x0006, OCCUPANCY, SENSE]);
}

#[test]
fn the_sensing_hands_on_the_lamp_s_commands_basic_and_lamp() {
    let b = bulb(1_000);
    let on_off = b.app().commands(ENDPOINT, 0x0006, false);
    assert!(!on_off.is_empty() && on_off == b.app().app().commands(ENDPOINT, 0x0006, false), "{on_off:?}");
    assert!(b.basic().is_some() && b.basic() == b.app().app().basic(&IDENTITY.node()));
    assert!(core::ptr::eq(b.app().lamp(), b.app().app()));
}

struct TwoEndpoints;

impl Application for TwoEndpoints {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        [ENDPOINT, 2].get(index).map(|&id| Endpoint { id, profile: 0x0104, device_id: 0x0100, device_version: 1, in_clusters: &[0x0006], out_clusters: &[] })
    }
    fn attributes(&self, _ep: u8, _cluster: u16, _mfr: Option<u16>, _each: &mut dyn FnMut(u16, AttrInfo)) {}
    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _out: &mut Long) {}
    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}
    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        None
    }
}

#[test]
fn the_sensing_clusters_go_on_endpoint_1_only() {
    static ONE: [u16; 3] = with_sensing(&[0x0006]);
    let s = Sensing::new(0, TwoEndpoints, 0x1141, &ONE);
    assert_eq!(s.endpoint(0).map(|e| (e.id, e.in_clusters)), Some((ENDPOINT, &ONE[..])));
    assert_eq!(s.endpoint(1).map(|e| (e.id, e.in_clusters)), Some((2, &[0x0006][..])), "another endpoint of the application as it is");
    assert!(s.endpoint(2).is_none());
}

#[derive(Default)]
struct Hooked {
    settled: bool,
    ready: bool,
    spreads: bool,
    raw: bool,
    tables: [u8; 3],
    loaded: Option<[Option<u8>; 3]>,
    commissioned: Vec<CommissioningStatus>,
    identified: Vec<(u8, u16)>,
}

const HOOKED_COMMISSIONING: Commissioning = Commissioning { tclk_attempts_max: 9, rejoin_interval_ms: 1_234, ..Commissioning::AUTO };

impl Application for Hooked {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        TwoEndpoints.endpoint(index)
    }
    fn attributes(&self, _ep: u8, _cluster: u16, _mfr: Option<u16>, _each: &mut dyn FnMut(u16, AttrInfo)) {}
    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _out: &mut Long) {}
    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}
    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        None
    }
    fn settled(&self) -> bool {
        self.settled
    }
    fn ready(&self) -> bool {
        self.ready
    }
    fn tables_bytes(&self) -> [u8; 3] {
        self.tables
    }
    fn tables_bytes_loaded(&mut self, bytes: [Option<u8>; 3]) {
        self.loaded = Some(bytes);
    }
    fn raw_frame<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _mpdu: &[u8], _rssi: i8) -> bool {
        self.raw
    }
    fn wants_poll(&self, joined: bool) -> bool {
        joined
    }
    fn announces(&self, at: Attr) -> bool {
        at.cluster == 0x0006
    }
    fn spreads_reports(&self) -> bool {
        self.spreads
    }
    fn commissioning(&self) -> Commissioning {
        HOOKED_COMMISSIONING
    }
    fn commissioned<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, status: CommissioningStatus) {
        self.commissioned.push(status);
    }
    fn event<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, event: Event<'_>) {
        if let Event::Identify { ep, seconds } = event {
            self.identified.push((ep, seconds));
        }
    }
}

#[test]
fn the_sensing_hands_on_what_an_application_that_overrides_them_answers() {
    static ONE: [u16; 3] = with_sensing(&[0x0006]);
    let mut b = Stack::with(Scripted::default(), IDENTITY.node(), |now| Sensing::new(now, Hooked::default(), IDENTITY.manufacturer_code, &ONE));
    for (settled, ready, spreads, raw) in [(false, true, false, true), (true, false, true, false)] {
        let h = &mut b.app_mut().app;
        (h.settled, h.ready, h.spreads, h.raw) = (settled, ready, spreads, raw);
        let s = b.app();
        assert_eq!((s.settled(), s.ready(), s.spreads_reports()), (settled, ready, spreads));
        assert!(!s.on());
        assert_eq!(b.with_app(|app, cx| app.raw_frame(cx, &[0x00], -40)), raw, "a frame the sensing, off, does not take");
    }
    for tables in [[1, 2, 3], [0, 0, 7]] {
        b.app_mut().app.tables = tables;
        assert_eq!(b.app().tables_bytes(), tables);
    }
    b.app_mut().tables_bytes_loaded([Some(4), None, Some(6)]);
    assert_eq!(b.app().app().loaded, Some([Some(4), None, Some(6)]));
    let s = b.app();
    assert_eq!((s.wants_poll(true), s.wants_poll(false)), (true, false));
    let at = |cluster: u16| Attr { ep: ENDPOINT, cluster, id: 0, mfr: None };
    assert_eq!((s.announces(at(0x0006)), s.announces(at(0x0008))), (true, false));
    assert_eq!(s.commissioning(), HOOKED_COMMISSIONING);
    b.with_app(|app, cx| app.commissioned(cx, CommissioningStatus::NoNetwork));
    assert_eq!(b.app().app().commissioned, [CommissioningStatus::NoNetwork]);
    b.with_app(|app, cx| app.event(cx, Event::Identify { ep: ENDPOINT, seconds: 3 }));
    assert_eq!(b.app().app().identified, [(ENDPOINT, 3)]);
}
