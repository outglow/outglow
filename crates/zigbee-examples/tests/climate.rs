use zigbee::hal::Wake;
use zigbee::stack::poll_control::{self as poll, Intervals, CHECK_IN_WAIT_MS};
use zigbee::stack::power_config as pc;
use zigbee::stack::{OtaPolicy, State, COMMISSIONING_WINDOW_MS, OTA_OUT_CLUSTERS};
use zigbee_examples::thermometer::{ClimateSensor, BATTERY_RECORD, DEFAULT_REPORTS, EP, HUMIDITY, IMAGE_TYPE, IN_CLUSTERS, LOW_100MV, MEASURE_MS, PERCENTAGE_REPORT, POLL, POLL_RECORD, POWER, PROFILE_HA, TEMPERATURE, TEMPERATURE_SENSOR};
use zigbee_sim::leap::{under, Polling};
use zigbee_sim::sleeper::{data_request, Counts};
use zigbee_sim::{make_image, make_ota_file, OtaFile, OtaRate};

use crate::home::*;

const EXT: u64 = 0x00124B00_0000_C11A;
const CALM: (i16, u16, u16) = (2_150, 4_500, 2_900);
const SET: Intervals = Intervals::DEFAULT;
const LONG_MS: u32 = poll::ms(SET.long_qs);
const SHORT_MS: u32 = poll::ms(SET.short_qs as u32);
const CHECK_IN_MS: u32 = poll::ms(SET.check_in_qs);

const COMMISSIONING: Counts = Counts { wakes: 28, rx_ms: 10, frames: 31, data_requests: 18 };
const WAKES_A_DAY: usize = 17_907;
const RX_MS_A_DAY: u32 = 1;
const RELAY_MS: u32 = 3;
const NEW_VERSION: u32 = 0x0002_0000;
const IMAGE_LEN: usize = 1_500;
const FIELD_BLOCK_PERIOD: u8 = 0x02;
const RATE: OtaRate = OtaRate { burst: 8, rest_s: 20, period_ms: 1_000 };
const DOWNLOAD: Counts = Counts { wakes: 177, rx_ms: 41, frames: 100, data_requests: 58 };
const DOWNLOAD_MS: u32 = 123_144;
const REJOIN: Counts = Counts { wakes: 216, rx_ms: 142, frames: 217, data_requests: 211 };

fn sensor(bulbs: usize) -> Home<ClimateSensor> {
    Home::joined(bulbs, EXT, node("outglow-climate", IMAGE_TYPE), ClimateSensor::new)
}

fn commissioned_under(bulbs: usize) -> Home<ClimateSensor> {
    let mut home = sensor(bulbs);
    for cluster in [TEMPERATURE, HUMIDITY, POWER, POLL] {
        assert_eq!(home.bind_to_coordinator(EP, cluster), 0);
    }
    let end = home.dev.now() + COMMISSIONING_WINDOW_MS;
    run_measuring(&mut home, end, |_| CALM);
    home
}

fn commissioned() -> Home<ClimateSensor> {
    commissioned_under(1)
}

fn measure_if_due(home: &mut Home<ClimateSensor>, climate: &mut impl FnMut(u32) -> (i16, u16, u16)) {
    let now = home.dev.now();
    if home.dev.stack.app().measure_due(now) {
        let (t, rh, mv) = climate(now);
        home.dev.stack.with_app(|app, cx| app.measured(cx, t, rh, mv));
    }
}

fn run_measuring(home: &mut Home<ClimateSensor>, until: u32, mut climate: impl FnMut(u32) -> (i16, u16, u16)) {
    while (until.wrapping_sub(home.dev.now()) as i32) > 0 {
        home.dev.turn();
        measure_if_due(home, &mut climate);
    }
}

fn run_measuring_until(home: &mut Home<ClimateSensor>, mut done: impl FnMut(&Home<ClimateSensor>) -> bool, mut climate: impl FnMut(u32) -> (i16, u16, u16)) {
    for _ in 0..100_000 {
        if done(home) {
            return;
        }
        home.dev.turn();
        measure_if_due(home, &mut climate);
    }
    panic!("not done in 100000 wakes");
}

fn check_ins(home: &Home<ClimateSensor>) -> Vec<u32> {
    let short = home.short();
    let rx = &home.net().coord;
    rx.zcl_rx.iter().zip(rx.zcl_rx_at.iter()).filter(|((s, c, f), _)| *s == short && *c == POLL && f.get(2) == Some(&poll::CHECK_IN) && f[0] & 0x08 != 0).map(|(_, at)| *at).collect()
}

fn next_check_in(home: &mut Home<ClimateSensor>) -> u32 {
    let seen = check_ins(home).len();
    run_measuring_until(home, |home| check_ins(home).len() > seen, |_| CALM);
    check_ins(home)[seen]
}

fn polls_between(home: &Home<ClimateSensor>, from: u32, to: u32) -> Vec<u32> {
    home.dev.sent_between(from, to).into_iter().filter(|(_, m)| data_request(m)).map(|(at, _)| at).collect()
}

fn attribute_reports(home: &Home<ClimateSensor>, cluster: u16, id: u16, from: u32) -> Vec<(u32, Vec<u8>)> {
    home.reports(cluster).into_iter().filter(|(at, r)| *at >= from && r.get(..2) == Some(&id.to_le_bytes()[..])).collect()
}

#[test]
fn it_joins_is_interviewed_bound_and_configured_within_the_commissioning_window() {
    let mut home = sensor(1);
    let joined_at = home.dev.now();
    assert_eq!(home.dev.stack.parent_address(), home.bulb_short(0), "joined through the lamp, the coordinator out of its reach");
    let before = home.counts();
    let s = home.short().to_le_bytes();
    let active = home.zdo(0x0005, &s);
    assert_eq!(active[1..4], [0x00, s[0], s[1]]);
    let endpoints = &active[5..5 + active[4] as usize];
    assert_eq!(endpoints, [EP], "its endpoint only: an end device is no Green Power proxy (BDB 3.0.1 6.10), even when the stack has one");
    let simple = home.zdo(0x0004, &[s[0], s[1], EP]);
    let (head, clusters) = simple[5..].split_at(6);
    assert_eq!(head, [EP, 0x04, 0x01, TEMPERATURE_SENSOR as u8, (TEMPERATURE_SENSOR >> 8) as u8, 0], "HA profile {PROFILE_HA:#06x}, Temperature Sensor");
    let list = |b: &[u8]| b[1..1 + 2 * b[0] as usize].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>();
    assert_eq!(list(clusters), IN_CLUSTERS);
    assert_eq!(list(&clusters[1 + 2 * clusters[0] as usize..]), OTA_OUT_CLUSTERS);
    assert_eq!(home.zcl(EP, 0x0000, 0x00, 0x00, &[0x07, 0x00])[2..], [0x01, 0x07, 0x00, 0x00, 0x30, 0x03], "PowerSource battery (ZCL8 3.2.2.2.8)");
    for cluster in [TEMPERATURE, HUMIDITY, POWER, POLL] {
        assert_eq!(home.bind_to_coordinator(EP, cluster), 0x00, "Bind_rsp SUCCESS for {cluster:#06x}");
    }
    assert_eq!(home.zcl(EP, TEMPERATURE, 0x00, 0x06, &[0x00, 0x00, 0x00, 0x29, 10, 0, 0x10, 0x0E, 10, 0])[2..], [0x07, 0x00]);
    let (id, min, max) = (pc::BATTERY_PERCENTAGE_REMAINING.to_le_bytes(), PERCENTAGE_REPORT.min_s.to_le_bytes(), PERCENTAGE_REPORT.max_s.to_le_bytes());
    let percentage = [0x09, 0x00, 0x00, id[0], id[1], 0x20, min[0], min[1], max[0], max[1], PERCENTAGE_REPORT.change as u8];
    assert_eq!(home.zcl(EP, POWER, 0x00, 0x08, &[0x00, id[0], id[1]])[2..], percentage, "BatteryPercentageRemaining reported by default, the fourth default report");
    let done = home.dev.now();
    assert!(done - joined_at < COMMISSIONING_WINDOW_MS / 10, "all answered while it polls fast after joining: {} ms", done - joined_at);
    assert_eq!(home.counts() - before, COMMISSIONING, "the interview, the bindings and the configuration");
    home.dev.run_to(joined_at + COMMISSIONING_WINDOW_MS + 2 * LONG_MS);
    let after = polls_between(&home, joined_at + COMMISSIONING_WINDOW_MS + LONG_MS, home.dev.now());
    assert!(!after.is_empty() && after.windows(2).all(|w| w[1] - w[0] == LONG_MS), "the long poll once the window is over: {after:?}");
}

#[test]
fn a_day_without_changes_costs_only_polls_periodic_reports_and_check_ins() {
    let mut home = commissioned();
    let start = long(|| next_check_in(&mut home));
    let end = start + DAY_MS;
    let before = home.counts();
    long(|| run_measuring(&mut home, end + 1, |_| CALM));
    let sent = home.dev.sent_between(start, end);
    let polls = sent.iter().filter(|(_, m)| data_request(m)).count() as u32;
    let fast = CHECK_IN_WAIT_MS / SHORT_MS + 1;
    let slow = (CHECK_IN_MS - (fast - 1) * SHORT_MS - 1) / LONG_MS;
    let check_ins = DAY_MS / CHECK_IN_MS;
    assert_eq!(polls, check_ins * (fast + slow), "each check-in: a poll every short interval while it waits for an answer (ZCL8 3.16.5.1), then the long polls to the next");
    let reports = |cluster: u16| home.reports(cluster).iter().filter(|r| r.0 >= start && r.0 < end).count() as u32;
    let periodic = |max_s: u16| DAY_MS / (max_s as u32 * SECOND_MS);
    let reported = [reports(TEMPERATURE), reports(HUMIDITY), reports(POWER)];
    assert_eq!(reported, [periodic(DEFAULT_REPORTS[0].max_s), periodic(DEFAULT_REPORTS[1].max_s), periodic(PERCENTAGE_REPORT.max_s)], "the periodic reports and nothing on a change");
    let queries = if OTA_OUT_CLUSTERS.is_empty() { 0 } else { DAY_MS / OtaPolicy::of(SLEEPY).query_period_ms };
    assert_eq!(sent.len() as u32 - polls, check_ins + reported.iter().sum::<u32>() + queries, "beside the polls only the check-ins, the reports and the daily OTA query");
    let wakes = home.dev.wakes_between(start, end);
    assert_eq!(wakes.len(), WAKES_A_DAY, "the polls, the measurements every {MEASURE_MS} ms and the answer to the OTA query");
    assert_eq!(wakes.iter().filter(|w| w.1 != Wake::Timer).count() as u32, queries, "woken by a frame only for the answer to the query");
    let cost = home.counts() - before;
    assert!(cost.rx_ms <= RX_MS_A_DAY, "the receiver {} ms a day", cost.rx_ms);
}

#[test]
fn a_temperature_step_is_reported_at_the_next_measurement_and_not_before() {
    let mut home = commissioned();
    let step_at = home.dev.now() + 2 * MINUTE_MS + 17 * SECOND_MS;
    let mut measured_at = home.dev.stack.app().measure_at;
    while measured_at < step_at {
        measured_at += MEASURE_MS;
    }
    let warmer = 2_250i16;
    let climate = move |now: u32| (if now >= step_at { warmer } else { CALM.0 }, CALM.1, CALM.2);
    let reported = |home: &Home<ClimateSensor>| attribute_reports(home, TEMPERATURE, 0x0000, step_at);
    run_measuring_until(&mut home, |home| !reported(home).is_empty(), climate);
    let r = reported(&home);
    assert_eq!(r.len(), 1);
    assert!(r[0].0 >= measured_at && r[0].0 - measured_at <= RELAY_MS, "reported in the wake of the first measurement after the step, at {measured_at}: {r:?}");
    assert_eq!(r[0].1, [0x00, 0x00, 0x29, warmer.to_le_bytes()[0], warmer.to_le_bytes()[1]]);
    assert_eq!(home.dev.stack.app().temperature.value(), Some(warmer));
}

#[test]
fn the_battery_falling_below_the_threshold_is_reported_once() {
    let mut home = commissioned();
    let from = home.dev.now();
    let mut low_at = None;
    let mut mv = 2_400u16;
    let threshold_mv = LOW_100MV as u16 * 100;
    let mut fell = |now: u32| {
        mv = mv.saturating_sub(25).max(2_050);
        if mv < threshold_mv && low_at.is_none() {
            low_at = Some(now);
        }
        (CALM.0, CALM.1, mv)
    };
    long(|| run_measuring(&mut home, from + 6 * HOUR_MS, &mut fell));
    let low_at = low_at.expect("below the threshold within the six hours");
    let alarms = attribute_reports(&home, POWER, pc::BATTERY_ALARM_STATE, from);
    assert_eq!(alarms.len(), 1, "{alarms:x?}");
    assert!(alarms[0].0 >= low_at && alarms[0].0 - low_at <= RELAY_MS, "in the wake of the measurement below {threshold_mv} mV at {low_at}: {alarms:x?}");
    assert_eq!(alarms[0].1, [0x3E, 0x00, 0x1B, 0x01, 0x00, 0x00, 0x00], "BatteryVoltageMinThreshold (ZCL8 3.3.2.2.4.10, bit 0)");
}

#[test]
fn a_check_in_response_lets_the_coordinator_read_attributes_quickly_and_a_stop_ends_it() {
    let mut home = commissioned();
    let check_in = long(|| next_check_in(&mut home));
    let asked = home.dev.now();
    assert!(asked - check_in <= SHORT_MS + RELAY_MS, "the harness answers at the first wake after the Check-in");
    let (answered, rsp) = home.zcl_at(EP, POLL, 0x01, poll::CHECK_IN_RESPONSE, &[0x01, 0x78, 0x00]);
    assert_eq!(rsp[2..], [0x0B, poll::CHECK_IN_RESPONSE, 0x00], "Default Response SUCCESS to the Check-in Response");
    assert!(answered - asked <= SHORT_MS + RELAY_MS, "picked up at the next poll of the wait: {} ms", answered - asked);
    let asked = home.dev.now();
    let (read_at, read) = home.zcl_at(EP, TEMPERATURE, 0x00, 0x00, &[0x00, 0x00]);
    assert_eq!(read[2..], [0x01, 0x00, 0x00, 0x00, 0x29, CALM.0.to_le_bytes()[0], CALM.0.to_le_bytes()[1]]);
    assert!(read_at - asked <= SHORT_MS + RELAY_MS, "fast polling: read within {} ms", read_at - asked);
    let asked = home.dev.now();
    let (stopped_at, stop) = home.zcl_at(EP, POLL, 0x01, poll::FAST_POLL_STOP, &[]);
    assert_eq!(stop[2..], [0x0B, poll::FAST_POLL_STOP, 0x00]);
    assert!(stopped_at - asked <= SHORT_MS + RELAY_MS);
    home.dev.run_to(stopped_at + 4 * LONG_MS);
    let after = polls_between(&home, stopped_at, home.dev.now());
    assert!(after.len() >= 3 && after.windows(2).all(|w| w[1] - w[0] == LONG_MS), "back to the long poll at once, not at the end of the 30 s asked for: {after:?}");
}

#[test]
fn the_parent_disappearing_is_survived_and_reports_resume_after_the_rejoin() {
    let mut home = commissioned_under(2);
    let parent = home.dev.stack.parent_address();
    let gone = (0..2).find(|n| home.bulb_short(*n) == parent).expect("a lamp is the parent");
    home.net_mut().set_power(gone, false);
    let off = home.dev.now();
    let before = home.counts();
    let warming = move |now: u32| (CALM.0 + (now.wrapping_sub(off) / MEASURE_MS) as i16 * 30, CALM.1, CALM.2);
    let reported = |home: &Home<ClimateSensor>| attribute_reports(home, TEMPERATURE, 0x0000, off);
    long(|| run_measuring_until(&mut home, |home| !reported(home).is_empty(), warming));
    assert_eq!(home.dev.stack.state(), State::Up);
    assert_eq!(home.dev.stack.parent_address(), home.bulb_short(1 - gone), "rejoined under the other lamp");
    let first = reported(&home)[0].0;
    assert!(first - off <= 2 * MEASURE_MS, "the first change after the loss reported at {} ms", first - off);
    assert_eq!(home.counts() - before, REJOIN, "from the loss to the first report");
}

#[test]
fn a_battery_change_keeps_the_network_the_bindings_and_the_reporting_configuration() {
    let mut home = commissioned();
    let max_s = 600u16.to_le_bytes();
    assert_eq!(home.zcl(EP, TEMPERATURE, 0x00, 0x06, &[0x00, 0x00, 0x00, 0x29, 10, 0, max_s[0], max_s[1], 10, 0])[2..], [0x07, 0x00]);
    let (short, parent, devices) = (home.short(), home.dev.stack.parent_address(), home.net().coord.devices.len());
    let check_in = long(|| next_check_in(&mut home));
    home.dev.restart(ClimateSensor::new);
    let t = home.dev.now();
    long(|| run_measuring(&mut home, t + 2 * HOUR_MS, |_| CALM));
    assert_eq!((home.short(), home.dev.stack.parent_address(), home.net().coord.devices.len()), (short, parent, devices), "the same address under the same parent, no new join");
    let reports: Vec<u32> = attribute_reports(&home, TEMPERATURE, 0x0000, t).iter().map(|r| r.0).collect();
    assert!(reports.windows(2).skip(1).all(|w| w[1] - w[0] == 600 * SECOND_MS), "every 600 s as configured, not the default 3600 s: {reports:?}");
    let after = check_ins(&home).into_iter().filter(|at| *at > check_in).collect::<Vec<_>>();
    assert!(!after.is_empty(), "the check-ins go on to their binding");
}

#[derive(Debug, PartialEq, Eq)]
struct Download {
    cost: Counts,
    took_ms: u32,
    requests: Vec<(u32, u8, u32, Option<u16>)>,
    polls: Vec<u32>,
    waits: u32,
    too_soon: u32,
}

fn download_under(polling: Polling) -> Download {
    under(polling, || {
        let mut home = commissioned();
        assert_eq!(home.dev.stack.ota_policy(), OtaPolicy::SLEEPY, "a sleeping end device takes the policy with MinimumBlockPeriod");
        let node = home.dev.node;
        let image = make_image(IMAGE_LEN, 13);
        let data = make_ota_file(&image, node.manufacturer_code, node.image_type, NEW_VERSION, 0, false);
        let short = home.short();
        let coord = &mut home.net_mut().coord;
        coord.ota_file = Some(OtaFile { manufacturer: node.manufacturer_code, image_type: node.image_type, version: NEW_VERSION, data });
        coord.ota_rate = Some(RATE);
        coord.ota_notify(short);
        let (from, before) = (home.dev.now(), home.counts());
        let port = home.dev.port;
        run_measuring_until(&mut home, |home| home.net().air.borrow().ports[port].activated, |_| CALM);
        let air = home.net().air.borrow();
        assert_eq!(air.ports[port].staging[..image.len()], image[..], "the image is whole");
        drop(air);
        let coord = &home.net().coord;
        assert_eq!(coord.ota_end, Some(0x00));
        let requests = coord.ota_requests.iter().map(|(at, _, b)| (*at, b[0], u32::from_le_bytes([b[9], b[10], b[11], b[12]]), (b[0] & FIELD_BLOCK_PERIOD != 0).then(|| u16::from_le_bytes([b[14], b[15]])))).collect();
        let polls = polls_between(&home, from, home.dev.now());
        Download { cost: home.counts() - before, took_ms: home.dev.now() - from, requests, polls, waits: coord.ota_waits, too_soon: coord.ota_too_soon }
    })
    .0
}

#[test]
fn an_update_is_downloaded_in_bursts_and_activated() {
    let d = download_under(Polling::Every);
    for polling in [Polling::Watched, Polling::Leaping, Polling::Jumping] {
        assert_eq!(download_under(polling), d, "the same download {polling:?} as polled every millisecond");
    }
    let file_len = make_ota_file(&make_image(IMAGE_LEN, 13), 0, 0, NEW_VERSION, 0, false).len() as u32;
    let blocks = file_len.div_ceil(OtaPolicy::SLEEPY.block as u32);
    assert_eq!(d.requests.len() as u32, blocks + d.waits, "each block once and the requests answered WAIT_FOR_DATA asked again");
    assert_eq!(d.too_soon, 1, "only the second request, before the first WAIT_FOR_DATA told the period");
    assert_eq!(d.waits, 1 + (blocks - 1) / RATE.burst, "a rest after every {} blocks", RATE.burst);
    assert_eq!((d.requests[0].1, d.requests[0].3), (FIELD_BLOCK_PERIOD, Some(0)), "MinimumBlockPeriod in each request (ZCL8 11.13.6.2.8), 0 until the server sets it");
    assert!(d.requests[2..].iter().all(|r| r.3 == Some(RATE.period_ms)), "the server's period taken from its WAIT_FOR_DATA (11.13.8.2.9)");
    let gaps: Vec<u32> = d.requests.windows(2).map(|w| w[1].0 - w[0].0).collect();
    assert!(gaps[1..].iter().all(|g| *g + zigbee_sim::OTA_RELAY_SLACK_MS >= RATE.period_ms as u32), "never faster than the period: {gaps:?}");
    let rests = gaps.iter().filter(|g| **g >= RATE.rest_s * SECOND_MS).count() as u32;
    assert_eq!(rests, d.waits - 1, "the rests asked for after each burst: {gaps:?}");
    for w in d.requests.windows(2).filter(|w| w[1].0 - w[0].0 < LONG_MS) {
        assert_eq!(d.polls.iter().filter(|p| **p > w[0].0 && **p < w[1].0).count(), 1, "within a burst one poll for each answer and none in the period: {:?}", d.polls);
    }
    assert_eq!(d.polls.len(), d.cost.data_requests);
    assert_eq!(d.cost, DOWNLOAD, "from the Image Notify to the activation");
    assert_eq!(d.took_ms, DOWNLOAD_MS, "{} rests of {} s and {} blocks a period apart", d.waits - 1, RATE.rest_s, blocks);
}

fn write_u32(home: &mut Home<ClimateSensor>, cluster: u16, id: u16, ty: u8, value: &[u8]) -> Vec<u8> {
    let i = id.to_le_bytes();
    home.zcl(EP, cluster, 0x00, 0x02, &[&[i[0], i[1], ty][..], value].concat())[2..].to_vec()
}

fn nv_ready(home: &mut Home<ClimateSensor>, ready: bool) {
    let port = home.dev.port;
    home.net_mut().air.borrow_mut().ports[port].nv_log.ready = ready;
}

fn threshold(home: &mut Home<ClimateSensor>) -> Vec<u8> {
    home.zcl(EP, POWER, 0x00, 0x00, &pc::BATTERY_VOLTAGE_MIN_THRESHOLD.to_le_bytes())[2..].to_vec()
}

fn settings(home: &Home<ClimateSensor>) -> (Intervals, [u8; pc::RECORD_LEN]) {
    let app = home.dev.stack.app();
    (app.poll.intervals(), app.battery.record())
}

fn restarted(home: &mut Home<ClimateSensor>) {
    home.dev.restart(ClimateSensor::new);
    home.dev.turn();
}

const CHECK_IN_QS: u32 = 2_400;
const LONG_QS: u32 = 40;
const THRESHOLD_100MV: u8 = 23;

fn configured() -> Home<ClimateSensor> {
    let mut home = sensor(1);
    assert_eq!(write_u32(&mut home, POWER, pc::BATTERY_VOLTAGE_MIN_THRESHOLD, 0x20, &[THRESHOLD_100MV]), [0x04, 0x00], "BatteryVoltageMinThreshold is writable (ZCL8 3.3.2.2.4.3)");
    assert_eq!(home.zcl(EP, POLL, 0x01, poll::SET_LONG_POLL_INTERVAL, &LONG_QS.to_le_bytes())[2..], [0x0B, poll::SET_LONG_POLL_INTERVAL, 0x00]);
    let (short, i) = (home.short(), poll::CHECK_IN_INTERVAL.to_le_bytes());
    home.net_mut().coord.zcl_ep(short, EP, POLL, 0x00, 0x02, &[&[i[0], i[1], 0x23][..], &CHECK_IN_QS.to_le_bytes()].concat());
    nv_ready(&mut home, false);
    home.dev.turn_until(2_000, "CheckInInterval written (ZCL8 3.16.4.1), the flash busy", |dev| dev.stack.app().poll.intervals().check_in_qs == CHECK_IN_QS);
    nv_ready(&mut home, true);
    let t = home.dev.now();
    home.dev.run_to(t + 2 * LONG_MS);
    home
}

#[test]
fn what_the_coordinator_set_is_stored_once_the_flash_takes_it_and_comes_back_after_a_battery_change() {
    let mut home = configured();
    assert_eq!(home.dev.stack.app().poll.intervals(), Intervals { check_in_qs: CHECK_IN_QS, long_qs: LONG_QS, ..SET });
    assert_eq!(threshold(&mut home), [0x01, 0x36, 0x00, 0x00, 0x20, THRESHOLD_100MV]);
    let set = settings(&home);
    restarted(&mut home);
    assert_eq!(settings(&home), set, "both records read back at the start, the Poll Control one written at a tick after the flash was busy");
}

#[test]
fn a_reset_to_factory_defaults_stores_the_defaults_and_a_factory_reset_forgets_them() {
    let fresh = settings(&sensor(1));
    let mut home = configured();
    assert_eq!(home.zcl(EP, 0x0000, 0x01, 0x00, &[])[2..], [0x0B, 0x00, 0x00], "Reset to Factory Defaults (ZCL8 3.2.2.3.1)");
    assert_eq!(threshold(&mut home), [0x01, 0x36, 0x00, 0x00, 0x20, LOW_100MV]);
    assert_eq!(settings(&home), fresh);
    restarted(&mut home);
    assert_eq!(settings(&home), fresh, "and stored");
    let mut home = configured();
    home.dev.stack.factory_reset();
    home.dev.turn_until(1_000, "a factory reset of the node, which starts from the defaults as well", |dev| (dev.stack.app().poll.intervals(), dev.stack.app().battery.record()) == fresh);
}

fn records_written(home: &mut Home<ClimateSensor>) -> Vec<u8> {
    let port = home.dev.port;
    let ids = [BATTERY_RECORD.get(), POLL_RECORD.get()];
    let written = core::mem::take(&mut home.net_mut().air.borrow_mut().ports[port].nv_written);
    written.into_iter().filter(|id| ids.contains(id)).collect()
}

#[test]
fn a_battery_setting_stores_the_battery_record_alone_and_a_poll_setting_the_poll_record_alone_once() {
    let mut home = sensor(1);
    records_written(&mut home);
    assert_eq!(write_u32(&mut home, POWER, pc::BATTERY_VOLTAGE_MIN_THRESHOLD, 0x20, &[THRESHOLD_100MV]), [0x04, 0x00]);
    let t = home.dev.now();
    home.dev.run_to(t + 4 * LONG_MS);
    assert_eq!(records_written(&mut home), [BATTERY_RECORD.get()], "the battery's record, once");
    assert_eq!(home.zcl(EP, POLL, 0x01, poll::SET_LONG_POLL_INTERVAL, &LONG_QS.to_le_bytes())[2..], [0x0B, poll::SET_LONG_POLL_INTERVAL, 0x00]);
    let t = home.dev.now();
    home.dev.run_to(t + 4 * LONG_MS);
    assert_eq!(records_written(&mut home), [POLL_RECORD.get()], "the Poll Control record, once: nothing is left unsaved for the ticks after");
    let set = settings(&home);
    restarted(&mut home);
    assert_eq!(settings(&home), set);
}

#[test]
fn binding_poll_control_sets_the_deadline_of_the_next_check_in_at_once() {
    let mut home = sensor(1);
    assert_eq!(home.dev.stack.app().poll.next_deadline(true), None, "no client bound: no check-in to wake for");
    assert_eq!(home.bind_to_coordinator(EP, POLL), 0);
    assert!(home.dev.stack.app().poll.next_deadline(true).is_some(), "the Bind_req told to the sensor's Poll Control, not learnt at the next check-in");
}

#[test]
fn poll_control_is_discovered_and_the_measurements_are_read_only() {
    let mut home = sensor(1);
    let rsp = home.zcl(EP, POLL, 0x00, 0x0C, &[0x00, 0x00, 20]);
    let ids: Vec<u16> = rsp[4..].chunks(3).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    assert_eq!((rsp[3], ids), (1, vec![0x0000, 0x0001, 0x0002, 0x0003, 0x0004, 0x0005, 0x0006, 0xFFFD]), "the attributes of ZCL8 3.16.4");
    assert_eq!(home.zcl(EP, POLL, 0x00, 0x00, &[0x04, 0x00])[2..], [0x01, 0x04, 0x00, 0x00, 0x23, 240, 0, 0, 0], "CheckInIntervalMin, a minute");
    assert_eq!(write_u32(&mut home, TEMPERATURE, 0x0000, 0x29, &[0, 0]), [0x04, 0x88, 0x00, 0x00], "READ_ONLY");
    assert_eq!(home.zcl(EP, TEMPERATURE, 0x01, 0x00, &[])[2..], [0x0B, 0x00, 0x81], "UNSUP_COMMAND: the measurement takes no command");
}

#[test]
fn the_node_tells_a_disposable_battery_and_its_level() {
    let mut home = sensor(1);
    home.dev.stack.with_app(|app, cx| app.measured(cx, CALM.0, CALM.1, 2_200));
    let s = home.short().to_le_bytes();
    assert_eq!(home.zdo(0x0003, &s)[1..], [0x00, s[0], s[1], 0x40, 0x44], "Power_Desc_rsp: a disposable battery, a third left of 2000..3000 mV at 2200 mV (R22 2.3.2.4)");
    assert_eq!(home.dev.stack.basic().map(|b| b.power_source), Some(zigbee::stack::basic::PowerSource::Battery));
}
