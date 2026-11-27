use crate::application::{Rig, EXT};
use zigbee::hal::Hal;
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, ReportDefault, Status, ZclCommand};
use zigbee::util::Long;

const EP: u8 = 1;
const TEMPERATURE: u16 = 0x0402;
const MEASURED: u16 = 0x0000;
const LOWEST: u16 = 0x0001;
const T_S16: u8 = 0x29;
const CONFIGURE: u8 = 0x06;
const READ_CONFIG: u8 = 0x08;
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: 0x0104, device_id: 0x0302, device_version: 0, in_clusters: &[0x0000, TEMPERATURE], out_clusters: &[] }];
const MEASURED_VALUE: Attr = Attr { ep: EP, cluster: TEMPERATURE, id: MEASURED, mfr: None };
const LOWEST_VALUE: Attr = Attr { ep: EP, cluster: TEMPERATURE, id: LOWEST, mfr: None };
const HOUR_MS: u32 = 3_600_000;

static NO_DEFAULTS: [ReportDefault; 0] = [];
static DEFAULT: [ReportDefault; 1] = [ReportDefault::new(MEASURED_VALUE, 10, 3600, 50)];

struct Thermometer {
    values: [i16; 2],
    reads: u32,
    defaults: &'static [ReportDefault],
    spreads: bool,
}

impl Thermometer {
    fn new(defaults: &'static [ReportDefault]) -> Thermometer {
        Thermometer { values: [-1, 0], reads: 0, defaults, spreads: false }
    }
}

impl Application for Thermometer {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if (ep, cluster, mfr) == (EP, TEMPERATURE, None) {
            for id in [MEASURED, LOWEST] {
                each(id, AttrInfo { ty: T_S16, writable: false, reportable: true });
            }
        }
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        self.reads += 1;
        out.u16(self.values[at.id as usize] as u16);
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }

    fn announces(&self, at: Attr) -> bool {
        at == MEASURED_VALUE || at == LOWEST_VALUE
    }

    fn default_reports(&self) -> &'static [ReportDefault] {
        self.defaults
    }

    fn spreads_reports(&self) -> bool {
        self.spreads
    }
}

type Meter = Rig<Thermometer>;

fn set(rig: &mut Meter, at: Attr, value: i16) {
    rig.stack.with_app(|app, cx| {
        app.values[at.id as usize] = value;
        cx.changed(at);
    });
}

fn configure(rig: &mut Meter, id: u16, min_s: u16, max_s: u16, change: i16) -> Vec<u8> {
    let mut p = vec![0x00];
    p.extend_from_slice(&id.to_le_bytes());
    p.push(T_S16);
    for v in [min_s, max_s, change as u16] {
        p.extend_from_slice(&v.to_le_bytes());
    }
    rig.asked(EP, TEMPERATURE, 0x00, CONFIGURE, &p).into_iter().map(|(_, f)| f[2..].to_vec()).collect::<Vec<_>>().concat()
}

fn read_config(rig: &mut Meter, id: u16) -> Vec<u8> {
    let p = [0x00, id as u8, (id >> 8) as u8];
    rig.asked(EP, TEMPERATURE, 0x00, READ_CONFIG, &p).into_iter().map(|(_, f)| f[2..].to_vec()).collect::<Vec<_>>().concat()
}

fn config(id: u16, min_s: u16, max_s: u16, change: u16) -> Vec<u8> {
    let mut v = vec![0x00, 0x00, id as u8, (id >> 8) as u8, T_S16];
    for x in [min_s, max_s, change] {
        v.extend_from_slice(&x.to_le_bytes());
    }
    v
}

fn reports(rig: &Meter) -> Vec<Vec<(u16, i16)>> {
    let records = |f: &[u8]| f.chunks(5).map(|r| (u16::from_le_bytes([r[0], r[1]]), i16::from_le_bytes([r[3], r[4]]))).collect();
    rig.reports_of(TEMPERATURE).iter().map(|(_, f)| records(f)).collect()
}

fn bound(app: Thermometer) -> Meter {
    let mut rig = Rig::joined(app);
    assert_eq!(rig.bind_to(EP, TEMPERATURE), 0x00);
    rig.run(100);
    rig
}

fn frames_at(rig: &Meter, at: u32) -> usize {
    rig.net.air.borrow().log.iter().filter(|(t, from, _)| *t == at && *from == rig.port).count()
}

fn leap(rig: &mut Meter, ms: u32) {
    let end = rig.net.now().wrapping_add(ms);
    while (end.wrapping_sub(rig.net.now()) as i32) > 0 {
        let now = rig.net.now();
        let next = rig.stack.next_deadline(now).unwrap_or(end);
        let wait = if rig.stack.wants_poll() { 1 } else { next.wrapping_sub(now).clamp(1, end.wrapping_sub(now)) };
        rig.net.run(wait);
        rig.stack.step();
    }
}

#[test]
fn a_change_reported_by_the_application_goes_out_at_once() {
    let mut rig = bound(Thermometer::new(&NO_DEFAULTS));
    assert_eq!(configure(&mut rig, MEASURED, 0, 3600, 1), [0x00]);
    rig.run(1_000);
    let before = reports(&rig).len();
    let now = rig.net.now();
    set(&mut rig, MEASURED_VALUE, 2_150);
    assert_eq!(rig.stack.next_deadline(now), Some(now), "the report is due now");
    rig.stack.step();
    assert_eq!(rig.net.now(), now);
    assert_eq!(frames_at(&rig, now), 1, "sent in the step of the same millisecond");
    rig.run(10);
    assert_eq!(reports(&rig)[before..], [vec![(MEASURED, 2_150)]]);
}

#[test]
fn a_change_within_the_minimum_interval_waits_for_its_end_and_no_longer() {
    let mut rig = bound(Thermometer::new(&NO_DEFAULTS));
    assert_eq!(configure(&mut rig, MEASURED, 5, 3600, 1), [0x00]);
    rig.run(6_000);
    set(&mut rig, MEASURED_VALUE, 100);
    let first = rig.net.now();
    rig.stack.step();
    rig.run(1_000);
    let before = reports(&rig).len();
    set(&mut rig, MEASURED_VALUE, 200);
    while rig.net.now() != first + 4_999 {
        rig.run(1);
    }
    rig.run(1);
    assert_eq!(reports(&rig).len(), before, "nothing in the minimum interval, 1 ms before its end included");
    assert_eq!(rig.net.now(), first + 5_000);
    assert_eq!(frames_at(&rig, first + 5_000), 1, "at its end");
    rig.run(10);
    assert_eq!(reports(&rig)[before..], [vec![(MEASURED, 200)]]);
}

#[test]
fn a_value_back_where_it_was_by_the_end_of_the_minimum_interval_is_not_reported() {
    let mut rig = bound(Thermometer::new(&NO_DEFAULTS));
    assert_eq!(configure(&mut rig, MEASURED, 5, 3600, 1), [0x00]);
    rig.run(6_000);
    set(&mut rig, MEASURED_VALUE, 100);
    rig.run(1_000);
    let before = reports(&rig).len();
    set(&mut rig, MEASURED_VALUE, 150);
    set(&mut rig, MEASURED_VALUE, 100);
    rig.run(10_000);
    assert_eq!(reports(&rig).len(), before);
}

#[test]
fn nothing_is_read_from_the_application_between_deadlines() {
    let mut rig = bound(Thermometer::new(&NO_DEFAULTS));
    assert_eq!(configure(&mut rig, MEASURED, 1, 600, 1), [0x00]);
    let (reads, before) = (rig.stack.app().reads, reports(&rig).len());
    leap(&mut rig, HOUR_MS);
    let periodic = reports(&rig).len() - before;
    assert_eq!(periodic, 6, "one every ten minutes");
    assert_eq!(rig.stack.app().reads - reads, periodic as u32, "and one read for each");
}

#[test]
fn a_signed_value_crossing_zero_is_measured_by_its_real_distance() {
    let mut rig = bound(Thermometer::new(&NO_DEFAULTS));
    set(&mut rig, MEASURED_VALUE, -1);
    assert_eq!(configure(&mut rig, MEASURED, 0, 3600, 5), [0x00]);
    let before = reports(&rig).len();
    set(&mut rig, MEASURED_VALUE, 1);
    rig.run(100);
    assert_eq!(reports(&rig).len(), before, "-0.01 to +0.01 °C is 2, not 0xFFFE");
    set(&mut rig, MEASURED_VALUE, -3);
    assert_eq!(configure(&mut rig, MEASURED, 0, 3600, 5), [0x00]);
    set(&mut rig, MEASURED_VALUE, 1);
    rig.run(100);
    assert_eq!(reports(&rig).len(), before, "-0.03 to +0.01 °C is 4");
    set(&mut rig, MEASURED_VALUE, 3);
    rig.run(100);
    assert_eq!(reports(&rig)[before..], [vec![(MEASURED, 3)]], "-0.03 to +0.03 °C is 6");
}

#[test]
fn two_attributes_of_one_cluster_due_together_share_a_frame() {
    let mut rig = bound(Thermometer::new(&NO_DEFAULTS));
    assert_eq!(configure(&mut rig, MEASURED, 0, 600, 1), [0x00]);
    rig.run(10_000);
    assert_eq!(configure(&mut rig, LOWEST, 0, 600, 1), [0x00]);
    rig.run(10);
    let before = reports(&rig).len();
    rig.stack.with_app(|app, cx| {
        app.values = [500, 400];
        cx.changed(MEASURED_VALUE);
        cx.changed(LOWEST_VALUE);
    });
    rig.run(100);
    assert_eq!(reports(&rig)[before..], [vec![(MEASURED, 500), (LOWEST, 400)]], "two changes in one step, one frame");
    let before = reports(&rig).len();
    leap(&mut rig, 600_000 + 1_000);
    assert_eq!(reports(&rig)[before..], [vec![(MEASURED, 500), (LOWEST, 400)]], "and their periodic reports from then on");
}

#[test]
fn a_report_due_takes_along_one_of_its_cluster_due_within_half_a_minute() {
    let mut rig = bound(Thermometer::new(&NO_DEFAULTS));
    assert_eq!(configure(&mut rig, MEASURED, 0, 600, 1), [0x00]);
    rig.run(20_000);
    assert_eq!(configure(&mut rig, LOWEST, 0, 600, 1), [0x00]);
    let before = reports(&rig).len();
    leap(&mut rig, 600_000 - 20_000 + 1_000);
    assert_eq!(reports(&rig)[before..], [vec![(MEASURED, -1), (LOWEST, 0)]], "the second, 20 s from its own, goes along");
    let before = reports(&rig).len();
    leap(&mut rig, 30_000);
    assert_eq!(reports(&rig).len(), before, "and not again 20 s later");
}

#[test]
fn a_report_to_an_unknown_address_is_sent_once_the_address_is_learnt() {
    const ELSEWHERE: u64 = 0x00124B00_0000_7777;
    let mut rig = Rig::joined(Thermometer::new(&NO_DEFAULTS));
    let mut p = EXT.to_le_bytes().to_vec();
    p.push(EP);
    p.extend_from_slice(&TEMPERATURE.to_le_bytes());
    p.push(3);
    p.extend_from_slice(&ELSEWHERE.to_le_bytes());
    p.push(1);
    assert_eq!(rig.zdo(0x0021, &p)[0], 0x00);
    assert_eq!(configure(&mut rig, MEASURED, 0, 3600, 1), [0x00]);
    rig.run(100);
    let asked = rig.net.coord.zdo_rx.iter().filter(|z| z.1 == 0x0000).count();
    set(&mut rig, MEASURED_VALUE, 1_234);
    rig.run(100);
    assert!(reports(&rig).is_empty(), "nowhere to send it yet");
    assert_eq!(rig.net.coord.zdo_rx.iter().filter(|z| z.1 == 0x0000).count(), asked + 1, "NWK_addr_req");
    set(&mut rig, MEASURED_VALUE, 1_300);
    rig.run(20_000);
    assert!(reports(&rig).is_empty());
    let mut rsp = vec![0x00];
    rsp.extend_from_slice(&ELSEWHERE.to_le_bytes());
    rsp.extend_from_slice(&0x0000u16.to_le_bytes());
    let short = rig.short();
    rig.net.coord.zdo(short, 0x8000, &rsp);
    rig.run(100);
    assert_eq!(reports(&rig), [vec![(MEASURED, 1_300)]], "the report held, sent once the address is known");
    rig.run(10_000);
    assert_eq!(reports(&rig).len(), 1, "once");
}

#[test]
fn a_binding_alone_starts_the_default_reports() {
    let mut rig = Rig::joined(Thermometer::new(&DEFAULT));
    set(&mut rig, MEASURED_VALUE, 1_000);
    rig.run(20_000);
    assert!(reports(&rig).is_empty(), "no binding, no report");
    assert_eq!(rig.bind_to(EP, TEMPERATURE), 0x00);
    rig.run(20_000);
    set(&mut rig, MEASURED_VALUE, 1_049);
    rig.run(20_000);
    assert!(reports(&rig).is_empty(), "by 49, less than the reportable change");
    set(&mut rig, MEASURED_VALUE, 1_050);
    rig.run(100);
    assert_eq!(reports(&rig), [vec![(MEASURED, 1_050)]], "by 50, without Configure Reporting");
}

#[test]
fn without_a_binding_a_default_report_asks_for_no_wakeup() {
    let mut rig = Rig::joined(Thermometer::new(&DEFAULT));
    rig.run(20_000);
    set(&mut rig, MEASURED_VALUE, 2_000);
    let now = rig.net.now();
    assert_ne!(rig.stack.next_deadline(now), Some(now), "unbound");
    rig.run(1);
    assert_eq!(rig.bind_to(EP, TEMPERATURE), 0x00);
    rig.run(20_000);
    set(&mut rig, MEASURED_VALUE, 2_100);
    let now = rig.net.now();
    assert_eq!(rig.stack.next_deadline(now), Some(now), "bound, the change is due at once");
}

#[test]
fn the_default_configuration_can_be_read_back_and_restored() {
    let mut rig = bound(Thermometer::new(&DEFAULT));
    assert_eq!(read_config(&mut rig, MEASURED), config(MEASURED, 10, 3600, 50), "the default, nobody having configured it");
    assert_eq!(configure(&mut rig, MEASURED, 5, 60, 1), [0x00]);
    assert_eq!(read_config(&mut rig, MEASURED), config(MEASURED, 5, 60, 1), "overwritten");
    assert_eq!(configure(&mut rig, MEASURED, 0xFFFF, 0, 0), [0x00]);
    assert_eq!(read_config(&mut rig, MEASURED), config(MEASURED, 10, 3600, 50), "and back with 0xFFFF and 0");
}

#[test]
fn a_configuration_from_the_coordinator_outlives_a_battery_change() {
    let mut rig = bound(Thermometer::new(&DEFAULT));
    assert_eq!(configure(&mut rig, MEASURED, 5, 60, 1), [0x00]);
    assert_eq!(configure(&mut rig, LOWEST, 2, 120, 3), [0x00]);
    rig.run(100);
    rig.restart(Thermometer::new(&DEFAULT));
    rig.run(100);
    assert_eq!(read_config(&mut rig, MEASURED), config(MEASURED, 5, 60, 1));
    assert_eq!(read_config(&mut rig, LOWEST), config(LOWEST, 2, 120, 3));
    rig.run(10_000);
    let before = reports(&rig).len();
    set(&mut rig, LOWEST_VALUE, 3);
    rig.run(100);
    assert_eq!(reports(&rig)[before..], [vec![(LOWEST, 3)]], "from the value at the start");
}

#[test]
fn after_a_restart_the_first_periodic_report_comes_within_its_interval() {
    let spreading = || Thermometer { spreads: true, ..Thermometer::new(&NO_DEFAULTS) };
    let mut rig = bound(spreading());
    assert_eq!(configure(&mut rig, MEASURED, 0, 600, 1), [0x00]);
    rig.restart(spreading());
    let before = reports(&rig).len();
    leap(&mut rig, 600_000 - 1);
    assert_eq!(reports(&rig).len() - before, 1, "one periodic report before a whole interval is up");
    let mut rig = bound(Thermometer::new(&NO_DEFAULTS));
    assert_eq!(configure(&mut rig, MEASURED, 0, 600, 1), [0x00]);
    rig.restart(Thermometer::new(&NO_DEFAULTS));
    let before = reports(&rig).len();
    leap(&mut rig, 600_000 - 1);
    assert_eq!(reports(&rig).len(), before, "without spreading, a whole interval after the start");
    rig.run(10);
    assert_eq!(reports(&rig).len(), before + 1, "and then");
}

#[test]
#[should_panic(expected = "BDB 6.7")]
fn a_default_maximum_interval_below_a_minute_is_refused() {
    let _ = ReportDefault::new(MEASURED_VALUE, 0, 0x003C, 0);
}

#[test]
#[should_panic(expected = "not past its maximum")]
fn a_default_minimum_interval_past_the_maximum_is_refused() {
    let _ = ReportDefault::new(MEASURED_VALUE, 0x0100, 0x00FF, 0);
}

#[test]
fn the_default_intervals_bdb_allows_are_taken() {
    for (min_s, max_s) in [(0, 0), (0xFFFF, 0), (0, 0x003D), (0x003D, 0x003D), (0, 0xFFFE)] {
        assert_eq!(ReportDefault::new(MEASURED_VALUE, min_s, max_s, 0).max_s, max_s);
    }
}
