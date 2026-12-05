use crate::application::Rig;
use crate::sim::rig::EXT;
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
    hides_lowest: bool,
}

impl Thermometer {
    fn new(defaults: &'static [ReportDefault]) -> Thermometer {
        Thermometer { values: [-1, 0], reads: 0, defaults, spreads: false, hides_lowest: false }
    }
}

impl Application for Thermometer {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if (ep, cluster, mfr) == (EP, TEMPERATURE, None) {
            for id in [MEASURED, LOWEST].into_iter().filter(|&id| !(self.hides_lowest && id == LOWEST)) {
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
fn a_report_whose_value_cannot_be_read_waits_for_its_next_interval() {
    let mut rig = bound(Thermometer::new(&NO_DEFAULTS));
    assert_eq!(configure(&mut rig, LOWEST, 0, 60, 1), [0x00]);
    rig.stack.with_app(|app, _| app.hides_lowest = true);
    let before = reports(&rig).len();
    leap(&mut rig, 61_000);
    let now = rig.net.now();
    assert_eq!(reports(&rig).len(), before, "nothing to report");
    assert!(rig.stack.next_deadline(now).is_none_or(|at| at != now), "the report it could not make is not due again at once, nor at every step after it");
    let mut steps = 0;
    while rig.net.now().wrapping_sub(now) < 10_000 {
        let at = rig.stack.next_deadline(rig.net.now()).unwrap_or(now.wrapping_add(10_000));
        rig.net.run(at.wrapping_sub(rig.net.now()).clamp(1, 10_000));
        rig.stack.step();
        steps += 1;
    }
    assert!(steps < 100, "{steps} steps in ten seconds");
}

#[test]
fn a_configuration_the_nv_refuses_is_stored_once_it_takes_writes_again() {
    let mut rig = bound(Thermometer::new(&NO_DEFAULTS));
    let reports = zigbee::hal::NvItem::Reports as u8;
    let written = |rig: &Meter| rig.net.air.borrow().ports[rig.port].nv_written.iter().filter(|&&i| i == reports).count();
    {
        let mut air = rig.net.air.borrow_mut();
        air.ports[rig.port].nv_log = crate::sim::NvCounters::battery(4096);
        air.ports[rig.port].nv_log.ready = false;
    }
    let before = written(&rig);
    assert_eq!(configure(&mut rig, LOWEST, 0, 600, 1), [0x00]);
    rig.run(1_000);
    assert_eq!(written(&rig), before, "not while the supply is too low");
    rig.net.air.borrow_mut().ports[rig.port].nv_log.supply_back();
    rig.run(10);
    assert_eq!(written(&rig), before + 1, "kept to store, and stored once the NV takes writes");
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
fn a_report_taken_along_that_cannot_be_read_is_left_out_of_the_frame_and_waits_for_its_next_interval() {
    let mut rig = bound(Thermometer::new(&NO_DEFAULTS));
    assert_eq!(configure(&mut rig, MEASURED, 0, 600, 1), [0x00]);
    rig.run(20_000);
    assert_eq!(configure(&mut rig, LOWEST, 0, 600, 1), [0x00]);
    rig.stack.with_app(|app, _| app.hides_lowest = true);
    let before = reports(&rig).len();
    leap(&mut rig, 600_000 - 20_000 + 1_000);
    assert_eq!(reports(&rig)[before..], [vec![(MEASURED, -1)]], "the one due goes alone: the other, due 20 s later, has no value to go along with (ZCL8 2.5.11)");
    rig.stack.with_app(|app, _| app.hides_lowest = false);
    let before = reports(&rig).len();
    leap(&mut rig, 30_000);
    assert_eq!(reports(&rig).len(), before, "nor is it sent at its own time 20 s later: its interval started again when it was taken along");
    leap(&mut rig, 600_000);
    assert_eq!(reports(&rig)[before..], [vec![(MEASURED, -1), (LOWEST, 0)]], "both in the next period");
}

#[test]
fn a_held_report_whose_attribute_is_gone_by_the_time_the_address_is_learnt_is_dropped() {
    const ELSEWHERE: u64 = 0x00124B00_0000_7777;
    let mut rig = Rig::joined(Thermometer::new(&NO_DEFAULTS));
    let mut p = EXT.to_le_bytes().to_vec();
    p.push(EP);
    p.extend_from_slice(&TEMPERATURE.to_le_bytes());
    p.push(3);
    p.extend_from_slice(&ELSEWHERE.to_le_bytes());
    p.push(1);
    assert_eq!(rig.zdo(0x0021, &p)[0], 0x00);
    assert_eq!(configure(&mut rig, LOWEST, 0, 3600, 1), [0x00]);
    rig.run(100);
    set(&mut rig, LOWEST_VALUE, 1_234);
    rig.run(100);
    assert!(reports(&rig).is_empty(), "held for the binding without an address");
    rig.stack.with_app(|app, _| app.hides_lowest = true);
    let mut rsp = vec![0x00];
    rsp.extend_from_slice(&ELSEWHERE.to_le_bytes());
    rsp.extend_from_slice(&0x0000u16.to_le_bytes());
    let short = rig.short();
    rig.net.coord.zdo(short, 0x8000, &rsp);
    rig.run(100);
    assert!(reports(&rig).is_empty(), "no value to send once the address is known: {:?}", reports(&rig));
    rig.stack.with_app(|app, _| app.hides_lowest = false);
    rig.run(10_000);
    assert!(reports(&rig).is_empty(), "and not kept for later: the next report is the attribute's next change or interval");
    set(&mut rig, LOWEST_VALUE, 1_300);
    rig.run(100);
    assert_eq!(reports(&rig), [vec![(LOWEST, 1_300)]]);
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
fn a_report_held_for_a_binding_is_dropped_with_it_and_not_sent_to_the_one_in_its_place() {
    const ELSEWHERE: u64 = 0x00124B00_0000_7777;
    const OTHER: u64 = 0x00124B00_0000_8888;
    let mut rig = Rig::joined(Thermometer::new(&NO_DEFAULTS));
    let binding = |dst: u64| {
        let mut p = EXT.to_le_bytes().to_vec();
        p.push(EP);
        p.extend_from_slice(&TEMPERATURE.to_le_bytes());
        p.push(3);
        p.extend_from_slice(&dst.to_le_bytes());
        p.push(1);
        p
    };
    assert_eq!(rig.zdo(0x0021, &binding(ELSEWHERE))[0], 0x00);
    assert_eq!(configure(&mut rig, MEASURED, 0, 3600, 1), [0x00]);
    rig.run(100);
    set(&mut rig, MEASURED_VALUE, 1_234);
    rig.run(100);
    assert!(reports(&rig).is_empty(), "held for the binding without an address");
    let short = rig.short();
    rig.net.coord.zdo(short, 0x0022, &binding(ELSEWHERE));
    rig.net.coord.zdo(short, 0x0021, &binding(OTHER));
    rig.run(100);
    assert_eq!([0x8022, 0x8021].map(|c| rig.net.coord.last_zdo(short, c).unwrap()[1]), [0x00, 0x00], "unbound, and another binding in the same entry, in one step");
    let mut rsp = vec![0x00];
    rsp.extend_from_slice(&OTHER.to_le_bytes());
    rsp.extend_from_slice(&0x0000u16.to_le_bytes());
    rig.net.coord.zdo(short, 0x8000, &rsp);
    rig.run(10_000);
    assert!(reports(&rig).is_empty(), "the report held for the binding that is gone is not sent to the new one: {:?}", reports(&rig));
    set(&mut rig, MEASURED_VALUE, 1_300);
    rig.run(100);
    assert_eq!(reports(&rig), [vec![(MEASURED, 1_300)]], "the next change is");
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
fn a_default_report_configured_again_reports_a_change_its_new_reportable_change_allows() {
    let mut rig = bound(Thermometer::new(&DEFAULT));
    set(&mut rig, MEASURED_VALUE, 1_000);
    rig.run(20_000);
    let before = reports(&rig).len();
    set(&mut rig, MEASURED_VALUE, 1_020);
    rig.run(20_000);
    assert_eq!(reports(&rig).len(), before, "by 20, less than the default reportable change of 50");
    assert_eq!(configure(&mut rig, MEASURED, 0, 3600, 10), [0x00]);
    rig.run(100);
    assert_eq!(reports(&rig)[before..], [vec![(MEASURED, 1_020)]], "the change of 20 since the last report is enough for the new reportable change of 10, without waiting for another");
}

#[test]
fn a_configuration_from_the_coordinator_outlives_a_battery_change() {
    let mut rig = bound(Thermometer::new(&DEFAULT));
    assert_eq!(configure(&mut rig, MEASURED, 5, 60, 1), [0x00]);
    assert_eq!(configure(&mut rig, LOWEST, 2, 120, 3), [0x00]);
    rig.run(100);
    rig.restart(Thermometer { values: [-1, 1_000], ..Thermometer::new(&DEFAULT) });
    rig.run(100);
    assert_eq!(read_config(&mut rig, MEASURED), config(MEASURED, 5, 60, 1));
    assert_eq!(read_config(&mut rig, LOWEST), config(LOWEST, 2, 120, 3));
    rig.run(10_000);
    let before = reports(&rig).len();
    set(&mut rig, LOWEST_VALUE, 1_002);
    rig.run(100);
    assert_eq!(reports(&rig).len(), before, "1 000 at the start, so a change of 2 is less than the reportable change");
    set(&mut rig, LOWEST_VALUE, 1_003);
    rig.run(100);
    assert_eq!(reports(&rig)[before..], [vec![(LOWEST, 1_003)]], "from the value at the start");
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

const WIDE: u16 = 0x0B04;
const T_U32: u8 = 0x23;
const WIDE_ATTRS: u16 = 10;
const WIDE_LISTED: u16 = 32;
const WIDE_ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: 0x0104, device_id: 0x0302, device_version: 0, in_clusters: &[0x0000, WIDE], out_clusters: &[] }];

struct Wide;

impl Application for Wide {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        WIDE_ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if (ep, cluster, mfr) == (EP, WIDE, None) {
            for id in 0..WIDE_LISTED {
                each(id, AttrInfo { ty: T_U32, writable: false, reportable: true });
            }
        }
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        out.u32(0x0100_0000 + at.id as u32);
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }

    fn announces(&self, at: Attr) -> bool {
        (at.ep, at.cluster, at.mfr) == (EP, WIDE, None)
    }
}

#[test]
fn reports_due_together_that_do_not_fit_one_frame_of_64_octets_go_out_in_two() {
    let mut rig = Rig::joined(Wide);
    assert_eq!(rig.bind_to(EP, WIDE), 0x00);
    rig.run(100);
    for half in [0..WIDE_ATTRS / 2, WIDE_ATTRS / 2..WIDE_ATTRS] {
        let mut p = vec![];
        for id in half {
            p.push(0x00);
            p.extend_from_slice(&id.to_le_bytes());
            p.push(T_U32);
            for v in [0u16, 60] {
                p.extend_from_slice(&v.to_le_bytes());
            }
            p.extend_from_slice(&1u32.to_le_bytes());
        }
        let answer = rig.asked(EP, WIDE, 0x00, CONFIGURE, &p);
        assert_eq!(answer.iter().map(|(_, f)| f[2..].to_vec()).collect::<Vec<_>>(), [vec![0x00]], "every record configured");
    }
    let before = rig.reports_of(WIDE).len();
    let end = rig.net.now().wrapping_add(61_000);
    while (end.wrapping_sub(rig.net.now()) as i32) > 0 {
        rig.run(100);
    }
    let frames: Vec<Vec<u8>> = rig.reports_of(WIDE)[before..].iter().map(|(_, f)| f.clone()).collect();
    let records: Vec<usize> = frames.iter().map(|f| f.len() / 7).collect();
    assert_eq!(records, [8, 2], "eight records of seven octets after the header of three, the two left in a second frame: {frames:?}");
    assert!(frames.iter().all(|f| 3 + f.len() <= 64));
    let mut attrs: Vec<u16> = frames.iter().flat_map(|f| f.chunks(7).map(|r| u16::from_le_bytes([r[0], r[1]]))).collect();
    attrs.sort();
    assert_eq!(attrs, (0..WIDE_ATTRS).collect::<Vec<_>>());
}

const HUMIDITY: u16 = 0x0405;
const SAMPLED_ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: 0x0104, device_id: 0x0302, device_version: 0, in_clusters: &[0x0000, TEMPERATURE, HUMIDITY], out_clusters: &[] }];

#[derive(Default)]
struct Sampler {
    reads: [u32; 2],
}

impl Application for Sampler {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        SAMPLED_ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if ep == EP && mfr.is_none() && [TEMPERATURE, HUMIDITY].contains(&cluster) {
            each(MEASURED, AttrInfo { ty: T_S16, writable: false, reportable: true });
        }
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        self.reads[(at.cluster == HUMIDITY) as usize] += 1;
        out.u16(2_000);
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }
}

#[test]
fn a_sampled_report_without_a_binding_is_not_read_at_the_ticks_of_one_that_has_one() {
    let mut rig = Rig::joined(Sampler::default());
    assert_eq!(rig.bind_to(EP, TEMPERATURE), 0x00);
    let mut p = vec![0x00];
    p.extend_from_slice(&MEASURED.to_le_bytes());
    p.push(T_S16);
    for v in [0u16, 60, 1] {
        p.extend_from_slice(&v.to_le_bytes());
    }
    for cluster in [TEMPERATURE, HUMIDITY] {
        let answer = rig.asked(EP, cluster, 0x00, CONFIGURE, &p);
        assert_eq!(answer.iter().map(|(_, f)| f[2..].to_vec()).collect::<Vec<_>>(), [vec![0x00]], "{cluster:04X} configured");
    }
    let reads = rig.stack.app().reads;
    rig.run(10_000);
    assert!(rig.stack.app().reads[0] >= reads[0] + 9, "the bound report sampled every second: {:?}", rig.stack.app().reads);
    assert_eq!(rig.stack.app().reads[1], reads[1], "the one without a binding is not");
}

#[cfg(feature = "extra-default-reports")]
const UNLISTED: [Attr; 3] = [Attr { id: 0x0010, ..MEASURED_VALUE }, Attr { id: 0x0011, ..MEASURED_VALUE }, Attr { id: 0x0012, ..MEASURED_VALUE }];
#[cfg(feature = "extra-default-reports")]
static FOUR: [ReportDefault; 4] = [
    ReportDefault::new(UNLISTED[0], 0, 0, 0),
    ReportDefault::new(UNLISTED[1], 0, 0, 0),
    ReportDefault::new(UNLISTED[2], 0, 0, 0),
    ReportDefault::new(LOWEST_VALUE, 10, 3600, 50),
];
static AS_MANY_AS_FIT: [ReportDefault; zigbee::stack::DEFAULT_REPORTS_MAX] = [ReportDefault::new(MEASURED_VALUE, 10, 3600, 50); zigbee::stack::DEFAULT_REPORTS_MAX];
static ONE_TOO_MANY: [ReportDefault; zigbee::stack::DEFAULT_REPORTS_MAX + 1] = [ReportDefault::new(MEASURED_VALUE, 10, 3600, 50); zigbee::stack::DEFAULT_REPORTS_MAX + 1];

#[test]
#[cfg(feature = "extra-default-reports")]
fn a_fourth_default_report_is_configured_from_the_start_stored_with_the_configured_ones_and_put_back_with_the_defaults() {
    let mut rig = bound(Thermometer::new(&FOUR));
    assert_eq!(read_config(&mut rig, LOWEST), config(LOWEST, 10, 3600, 50), "made at the start, not dropped");
    rig.run(2_000);
    let stored = rig.net.air.borrow().ports[rig.port].nv.get(&(zigbee::hal::NvItem::Reports as u8)).cloned();
    assert_eq!(stored.map(|r| r.len()), Some(1 + 14), "in the record of the configured reports, one entry");
    assert_eq!(configure(&mut rig, LOWEST, 0, 0xFFFF, 0), [0x00]);
    rig.run(2_000);
    let written = rig.net.air.borrow().ports[rig.port].nv_written.len();
    rig.restart(Thermometer::new(&FOUR));
    rig.run(100);
    assert_eq!(read_config(&mut rig, LOWEST), config(LOWEST, 0xFFFF, 0xFFFF, 0), "switched off by the coordinator, still off after a restart");
    let writes = rig.net.air.borrow().ports[rig.port].nv_writes;
    rig.run(2_000);
    assert_eq!(rig.net.air.borrow().ports[rig.port].nv_writes, writes, "nothing written once the start is over");
    let since: Vec<u8> = rig.net.air.borrow().ports[rig.port].nv_written[written..].to_vec();
    assert!(!since.contains(&(zigbee::hal::NvItem::Reports as u8)), "the stored record is not written again at the start, the one it was read from: {since:?}");
    rig.stack.with_app(|_, cx| cx.reset_reporting());
    assert_eq!(read_config(&mut rig, LOWEST), config(LOWEST, 10, 3600, 50), "back with the defaults");
}

#[test]
#[cfg(feature = "extra-default-reports")]
fn a_fourth_default_report_put_back_after_its_attribute_was_configured_takes_the_same_entry() {
    let mut rig = bound(Thermometer::new(&FOUR));
    assert_eq!(configure(&mut rig, LOWEST, 5, 60, 1), [0x00]);
    assert_eq!(read_config(&mut rig, LOWEST), config(LOWEST, 5, 60, 1));
    rig.stack.with_app(|_, cx| cx.reset_reporting());
    assert_eq!(read_config(&mut rig, LOWEST), config(LOWEST, 10, 3600, 50), "the configured entry of the attribute is the one put back, no second entry beside it");
    rig.run(2_000);
    let stored = rig.net.air.borrow().ports[rig.port].nv.get(&(zigbee::hal::NvItem::Reports as u8)).cloned();
    assert_eq!(stored.map(|r| r.len()), Some(1 + 14), "one entry in the record of the configured reports");
}

#[test]
fn as_many_default_reports_as_the_table_has_entries_and_one_more_stops_the_stack() {
    assert_eq!(zigbee::stack::DEFAULT_REPORTS_MAX, if cfg!(feature = "extra-default-reports") { 25 } else { 3 });
    let _fits = Rig::new(Thermometer::new(&AS_MANY_AS_FIT));
    let refused = std::panic::catch_unwind(|| Rig::new(Thermometer::new(&ONE_TOO_MANY)));
    let message = refused.err().and_then(|e| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
    assert_eq!(message, "the application has more default reports than the reporting table takes", "not one dropped in silence");
}

const CONFIGURED: u16 = 22;
const PER_RECORD: u16 = 11;

fn configure_wide(rig: &mut Rig<Wide>, ids: std::ops::Range<u16>, max_s: u16) -> Vec<Vec<u8>> {
    let mut statuses = vec![];
    for chunk in ids.collect::<Vec<_>>().chunks(4) {
        let mut p = vec![];
        for id in chunk {
            p.push(0x00);
            p.extend_from_slice(&id.to_le_bytes());
            p.push(T_U32);
            for v in [0u16, max_s] {
                p.extend_from_slice(&v.to_le_bytes());
            }
            p.extend_from_slice(&1u32.to_le_bytes());
        }
        statuses.extend(rig.asked(EP, WIDE, 0x00, CONFIGURE, &p).into_iter().map(|(_, f)| f[2..].to_vec()));
    }
    statuses
}

fn wide_configured(rig: &mut Rig<Wide>, id: u16) -> bool {
    let a = id.to_le_bytes();
    let answer = rig.asked(EP, WIDE, 0x00, READ_CONFIG, &[0x00, a[0], a[1]]);
    let f = &answer.last().expect("an answer").1;
    f[2] == 0x00 && u16::from_le_bytes([f[9], f[10]]) == 600
}

fn stored(rig: &Rig<Wide>, item: zigbee::hal::NvItem) -> Option<usize> {
    rig.net.air.borrow().ports[rig.port].nv.get(&(item as u8)).map(|r| r.len())
}

#[test]
fn twenty_two_configured_reports_fill_two_records_and_all_outlive_a_restart() {
    use zigbee::hal::NvItem::{Reports, Reports1};
    let mut rig = Rig::joined(Wide);
    assert_eq!(rig.bind_to(EP, WIDE), 0x00);
    assert!(configure_wide(&mut rig, 0..CONFIGURED, 600).iter().all(|s| s == &[0x00]), "twenty-two fit");
    assert_eq!(configure_wide(&mut rig, CONFIGURED..CONFIGURED + 1, 600), [vec![0x89, 0x00, CONFIGURED as u8, 0x00]], "no room for a twenty-third");
    rig.run(2_000);
    assert_eq!((stored(&rig, Reports), stored(&rig, Reports1)), (Some(155), Some(155)), "eleven in each record");
    rig.restart(Wide);
    rig.run(100);
    assert!((0..CONFIGURED).all(|id| wide_configured(&mut rig, id)), "every one read back after the restart");
    assert!(!wide_configured(&mut rig, CONFIGURED));
}

#[test]
fn eleven_configured_reports_write_the_first_record_alone() {
    use zigbee::hal::NvItem::{Reports, Reports1};
    let mut rig = Rig::joined(Wide);
    assert_eq!(rig.bind_to(EP, WIDE), 0x00);
    assert!(configure_wide(&mut rig, 0..PER_RECORD, 600).iter().all(|s| s == &[0x00]));
    rig.run(2_000);
    assert_eq!((stored(&rig, Reports), stored(&rig, Reports1)), (Some(155), None), "the record an older firmware reads, and nothing beside it");
}

#[test]
fn reports_removed_down_to_eleven_empty_the_second_record() {
    use zigbee::hal::NvItem::{Reports, Reports1};
    let mut rig = Rig::joined(Wide);
    assert_eq!(rig.bind_to(EP, WIDE), 0x00);
    assert!(configure_wide(&mut rig, 0..CONFIGURED, 600).iter().all(|s| s == &[0x00]));
    rig.run(2_000);
    rig.restart(Wide);
    rig.run(100);
    assert!(configure_wide(&mut rig, PER_RECORD..CONFIGURED, 0xFFFF).iter().all(|s| s == &[0x00]), "eleven removed");
    rig.run(2_000);
    assert_eq!((stored(&rig, Reports), stored(&rig, Reports1)), (Some(155), Some(1)), "the second record emptied, so none comes back");
    rig.restart(Wide);
    rig.run(100);
    assert!((0..PER_RECORD).all(|id| wide_configured(&mut rig, id)));
    assert!((PER_RECORD..CONFIGURED).all(|id| !wide_configured(&mut rig, id)), "the removed ones stay removed");
}

fn nv_held(rig: &Rig<Wide>) {
    let mut air = rig.net.air.borrow_mut();
    air.ports[rig.port].nv_log = crate::sim::NvCounters::battery(4096);
    air.ports[rig.port].nv_log.ready = false;
}

fn nv_back(rig: &Rig<Wide>) {
    rig.net.air.borrow_mut().ports[rig.port].nv_log.supply_back();
}

#[test]
fn two_records_of_reports_the_nv_refuses_are_stored_once_it_takes_writes_again() {
    use zigbee::hal::NvItem::{Reports, Reports1};
    let mut rig = Rig::joined(Wide);
    assert_eq!(rig.bind_to(EP, WIDE), 0x00);
    rig.run(2_000);
    nv_held(&rig);
    let before = (stored(&rig, Reports), stored(&rig, Reports1));
    assert!(configure_wide(&mut rig, 0..CONFIGURED, 600).iter().all(|s| s == &[0x00]));
    rig.run(1_000);
    assert_eq!((stored(&rig, Reports), stored(&rig, Reports1)), before, "not while the supply is too low");
    nv_back(&rig);
    rig.run(10);
    assert_eq!((stored(&rig, Reports), stored(&rig, Reports1)), (Some(155), Some(155)), "kept to store, and stored once the NV takes writes");
}

fn bind_many(rig: &mut Rig<Wide>, clusters: std::ops::Range<u16>, req: u16) -> Vec<u8> {
    let mut statuses = vec![];
    for cluster in clusters {
        let mut p = EXT.to_le_bytes().to_vec();
        p.push(EP);
        p.extend_from_slice(&cluster.to_le_bytes());
        p.push(3);
        p.extend_from_slice(&crate::sim::COORD_EXT.to_le_bytes());
        p.push(1);
        statuses.push(rig.zdo(req, &p)[0]);
    }
    statuses
}

#[cfg(feature = "router")]
fn bindings_listed(rig: &mut Rig<Wide>) -> u8 {
    rig.zdo(0x0033, &[0])[1]
}

#[cfg(feature = "router")]
#[test]
fn sixteen_bindings_fill_two_records_and_all_outlive_a_restart() {
    use zigbee::hal::NvItem::{Bindings1, Tables};
    let mut rig = Rig::joined(Wide);
    assert!(bind_many(&mut rig, 0xFC00..0xFC10, 0x0021).iter().all(|s| *s == 0x00), "sixteen fit");
    assert_eq!(bind_many(&mut rig, 0xFC10..0xFC11, 0x0021), [0x8C], "no room for a seventeenth");
    rig.run(2_000);
    assert_eq!((stored(&rig, Tables), stored(&rig, Bindings1)), (Some(135), Some(1 + 8 * 12)), "eight in each record");
    rig.restart(Wide);
    rig.run(100);
    assert_eq!(bindings_listed(&mut rig), 16, "every one read back after the restart");
}

#[cfg(feature = "router")]
#[test]
fn two_records_of_bindings_the_nv_refuses_are_stored_once_it_takes_writes_again() {
    use zigbee::hal::NvItem::{Bindings1, Tables};
    let mut rig = Rig::joined(Wide);
    rig.run(2_000);
    nv_held(&rig);
    let before = (stored(&rig, Tables), stored(&rig, Bindings1));
    assert!(bind_many(&mut rig, 0xFC00..0xFC10, 0x0021).iter().all(|s| *s == 0x00));
    rig.run(1_000);
    assert_eq!((stored(&rig, Tables), stored(&rig, Bindings1)), before, "not while the supply is too low");
    nv_back(&rig);
    rig.run(10);
    assert_eq!((stored(&rig, Tables), stored(&rig, Bindings1)), (Some(135), Some(1 + 8 * 12)), "kept to store, and stored once the NV takes writes");
}

#[test]
fn eight_bindings_write_the_tables_alone() {
    use zigbee::hal::NvItem::{Bindings1, Tables};
    let mut rig = Rig::joined(Wide);
    assert!(bind_many(&mut rig, 0xFC00..0xFC08, 0x0021).iter().all(|s| *s == 0x00));
    rig.run(2_000);
    assert_eq!((stored(&rig, Tables), stored(&rig, Bindings1)), (Some(135), None), "the record an older firmware reads, and nothing beside it");
}

#[cfg(feature = "router")]
#[test]
fn bindings_removed_down_to_eight_empty_the_second_record() {
    use zigbee::hal::NvItem::{Bindings1, Tables};
    let mut rig = Rig::joined(Wide);
    assert!(bind_many(&mut rig, 0xFC00..0xFC10, 0x0021).iter().all(|s| *s == 0x00));
    assert!(bind_many(&mut rig, 0xFC09..0xFC10, 0x0022).iter().all(|s| *s == 0x00), "seven removed, one left past the eighth");
    rig.run(2_000);
    rig.restart(Wide);
    rig.run(100);
    assert_eq!(bind_many(&mut rig, 0xFC08..0xFC09, 0x0022), [0x00], "the last one past the eighth removed after a restart");
    rig.run(2_000);
    assert_eq!((stored(&rig, Tables), stored(&rig, Bindings1)), (Some(135), Some(1)), "the second record emptied, so none comes back");
    rig.restart(Wide);
    rig.run(100);
    assert_eq!(bindings_listed(&mut rig), 8, "the removed ones stay removed");
}

#[cfg(feature = "router")]
#[test]
fn a_report_reaches_a_binding_past_the_first_eight() {
    let mut rig = Rig::joined(Wide);
    assert!(bind_many(&mut rig, 0xFC00..0xFC0F, 0x0021).iter().all(|s| *s == 0x00), "fifteen entries taken");
    assert_eq!(rig.bind_to(EP, WIDE), 0x00, "the sixteenth");
    assert!(configure_wide(&mut rig, 0..1, 60).iter().all(|s| s == &[0x00]));
    rig.run(70_000);
    assert!(!rig.reports_of(WIDE).is_empty(), "reported through the last entry");
}

#[test]
fn a_stored_report_of_a_cluster_no_longer_served_is_dropped_at_the_restart() {
    use zigbee::hal::NvItem::Reports;
    let mut rig = Rig::joined(Wide);
    assert_eq!(rig.bind_to(EP, WIDE), 0x00);
    assert!(configure_wide(&mut rig, 0..1, 600).iter().all(|s| s == &[0x00]));
    rig.run(2_000);
    assert_eq!(stored(&rig, Reports), Some(15));
    {
        let mut air = rig.net.air.borrow_mut();
        let record = air.ports[rig.port].nv.get_mut(&(Reports as u8)).expect("the record");
        record.extend_from_slice(&[EP, 0, 0x10, 0x00, 0x55, 0x00, 0, 0, 0x58, 0x02, 0, 0, 0, 0]);
    }
    assert_eq!(stored(&rig, Reports), Some(29), "an entry an older firmware left, for Binary Output, which this one does not serve");
    rig.restart(Wide);
    rig.run(2_000);
    assert!(wide_configured(&mut rig, 0), "the served one is kept");
    assert_eq!(stored(&rig, Reports), Some(15), "the other is gone from the record, so its slot is free again");
}
