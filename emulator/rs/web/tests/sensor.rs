use std::path::PathBuf;

use tc32emu::Sleep;
use webemu::*;

const PD7: usize = 3 * 8 + 7;
const BASIC: u16 = 0x0000;
const POWER: u16 = 0x0001;
const TEMPERATURE: u16 = 0x0402;
const SAMPLE_MS: f64 = 30_000.0;
const POLL_MS: f64 = 5_000.0;
const FAST_POLLS_MS: f64 = 180_000.0;

fn sensor() -> Option<Sim> {
    sensor_with(true)
}

fn sensor_with(idle_skip: bool) -> Option<Sim> {
    let dir = std::env::var_os("WEBEMU_SENSOR_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/tc32-lilygo_t_zigbee-1.00-sensor"));
    let (Ok(bin), Ok(elf)) = (std::fs::read(dir.join("bulb-tc32.bin")), std::fs::read(dir.join("bulb-tc32.elf"))) else {
        eprintln!("skipped: no sensor image, cargo xtask build --profile sensor");
        return None;
    };
    let o = Options { shift: elf_shift(&elf), idle: if idle_skip { elf_idle(&elf) } else { None }, ..Options::default() };
    Some(Sim::new(&bin, o).unwrap())
}

struct Rec {
    kind: u8,
    t: f64,
    body: Vec<u8>,
}

fn records(s: &mut Sim) -> Vec<Rec> {
    let mut buf = Vec::new();
    s.take_records(&mut buf);
    let mut out = Vec::new();
    let mut at = BUF_HEAD_LEN;
    while at < buf.len() {
        let len = u16::from_le_bytes([buf[at + 2], buf[at + 3]]) as usize;
        let t = f64::from_le_bytes(buf[at + 8..at + 16].try_into().unwrap());
        out.push(Rec { kind: buf[at], t, body: buf[at + REC_HEAD_LEN..at + REC_HEAD_LEN + len].to_vec() });
        at += REC_HEAD_LEN + len;
    }
    out
}

fn reports(recs: &[Rec]) -> Vec<(f64, i16)> {
    recs.iter()
        .filter(|r| r.kind == K_ZCL && u16::from_le_bytes([r.body[4], r.body[5]]) == TEMPERATURE && r.body[10] == 0x0A)
        .map(|r| (r.t, i16::from_le_bytes([r.body[ZCL_LEN + 3], r.body[ZCL_LEN + 4]])))
        .collect()
}

fn joined(s: &mut Sim) {
    while s.joined().is_none() && s.now() < 20_000.0 {
        s.run(50.0).unwrap();
    }
    assert!(s.joined().is_some(), "the sensor joins the coordinator: {}", s.summary());
}

fn act(s: &mut Sim) -> [f64; ACT_LEN] {
    let mut a = [0.0; ACT_LEN];
    s.activity(&mut a);
    a
}

#[test]
fn the_sensor_joins_sleeps_deep_with_its_32k_timer_between_polls_every_5_s_and_reports_every_30_s_and_its_wakes_come_as_records() {
    let Some(mut s) = sensor() else { return };
    joined(&mut s);
    s.run(FAST_POLLS_MS + 10_000.0).unwrap();
    records(&mut s);
    let a0 = act(&mut s);
    let wall = std::time::Instant::now();
    s.run(3.0 * SAMPLE_MS).unwrap();
    let took = wall.elapsed();
    let a = act(&mut s);
    let d = |i: usize| a[i] - a0[i];
    let span = d(A_T);
    let asleep: f64 = (0..2 * SLEEP_KINDS).map(|i| d(A_SLEPT + i)).sum();
    assert!(asleep / span > 0.998, "asleep {asleep:.1} ms of {span:.1}");
    let deep32k_timer = d(A_SLEPT + 2 * Sleep::Deep32k as usize + 1);
    assert!(deep32k_timer / span > 0.99, "deep sleep keeping 32 kB with the 32 k timer {deep32k_timer:.1} ms of {span:.1}");
    assert!(took.as_secs_f64() < 5.0, "90 s of a sleeping sensor took {took:?}");

    let recs = records(&mut s);
    let reps = reports(&recs);
    let gaps: Vec<f64> = reps.windows(2).map(|w| w[1].0 - w[0].0).collect();
    assert!(reps.len() == 3 && gaps.iter().all(|g| (g - SAMPLE_MS).abs() < 5.0), "reports {reps:?}");
    let wakes: Vec<&Rec> = recs.iter().filter(|r| r.kind == K_WAKE).collect();
    assert!(wakes.iter().all(|w| w.body[0] == W_TIMER), "only the 32 k timer wakes it: {:?}", wakes.iter().map(|w| w.body[0]).collect::<Vec<_>>());
    let polls = wakes.iter().filter(|w| w.body[1] == Sleep::Deep32k as u8).count() as f64 - reps.len() as f64;
    assert!((polls - span / POLL_MS).abs() <= 2.0, "{polls} deep wakes beside the samples in {span:.0} ms: a poll of the parent every 5 s");
    for (t, _) in &reps {
        let conv = wakes.iter().find(|w| w.t < *t && t - w.t < 10.0).expect("the wake that ends the conversion");
        let from = f64::from_le_bytes(conv.body[8..16].try_into().unwrap());
        assert!(conv.body[1] == Sleep::Suspend as u8 && (15.0..20.0).contains(&(conv.t - from)), "suspend through the 20 ms conversion, less its early wake: {} ms", conv.t - from);
        let sample = wakes.iter().find(|w| (from - w.t) >= 0.0 && from - w.t < 10.0).expect("the wake that starts the sample");
        assert_eq!(sample.body[1], Sleep::Deep32k as u8, "deep sleep keeping 32 kB up to the sample");
    }
    let o = *s.observe();
    assert!(o[O_WAKES] >= wakes.len() as f64, "{} wakes counted", o[O_WAKES]);
    assert!(o[O_WAKE_AT] > 0.0 && o[O_WAKE_AT] <= o[O_NOW] && o[O_WAKE_SOURCE] == W_TIMER as f64);
    assert_eq!(o[O_SLEEP], 4.0, "between reports the sensor is in deep sleep keeping 32 kB");
    assert!(o[O_SLEEP_SINCE] > o[O_WAKE_AT] - 1.0 && o[O_SLEEP_SINCE] <= o[O_NOW]);
    assert_eq!(o[O_JOINED], 1.0);
}

#[test]
fn holding_pd7_low_wakes_the_sensor_by_its_pin_and_sends_the_raised_value_at_once() {
    let Some(mut s) = sensor() else { return };
    joined(&mut s);
    s.run(SAMPLE_MS + 2000.0).unwrap();
    let before = reports(&records(&mut s));
    let &(_, value) = before.last().expect("a report of the first sample");
    s.hold_pin(PD7, Some(false)).unwrap();
    let pressed = s.now();
    s.run(50.0).unwrap();
    s.hold_pin(PD7, None).unwrap();
    s.run(100.0).unwrap();
    let recs = records(&mut s);
    let pin = recs.iter().find(|r| r.kind == K_WAKE && r.body[0] & W_PIN != 0).expect("a wake by the pin");
    assert!(pin.t - pressed > -0.01 && pin.t - pressed < 1.0, "woke {:.3} ms after the press", pin.t - pressed);
    let reps = reports(&recs);
    assert_eq!(reps.len(), 1, "{reps:?}");
    assert!(reps[0].0 - pressed < 20.0 && reps[0].1 == value + 100, "report {reps:?}, value before {value}");
    let o = *s.observe();
    assert!(o[O_WAKES] >= 1.0 && o[O_WAKE_AT] >= pin.t);
}

#[test]
fn read_attributes_reaches_the_sleeping_sensor_through_the_coordinator_which_holds_it_until_the_next_poll() {
    let Some(mut s) = sensor() else { return };
    joined(&mut s);
    s.run(FAST_POLLS_MS + 10_000.0).unwrap();
    records(&mut s);
    let asked = s.now();
    assert!(s.zcl_to(To::Endpoint(1), TEMPERATURE, 0x00, &[0x00, 0x00], None, true).is_some());
    s.run(POLL_MS + 1000.0).unwrap();
    let recs = records(&mut s);
    let rsp: Vec<&Rec> = recs.iter().filter(|r| r.kind == K_ZCL && u16::from_le_bytes([r.body[4], r.body[5]]) == TEMPERATURE && r.body[10] == 0x01).collect();
    assert_eq!(rsp.len(), 1, "one Read Attributes Response");
    let p = &rsp[0].body[ZCL_LEN..];
    assert_eq!(&p[..4], &[0x00, 0x00, 0x00, 0x29], "MeasuredValue, SUCCESS, int16");
    let v = i16::from_le_bytes([p[4], p[5]]);
    assert!((1500..3000).contains(&v) && rsp[0].t - asked <= POLL_MS + 100.0, "{v} after {} ms", rsp[0].t - asked);
}

#[test]
fn the_battery_reads_through_power_configuration_held_until_the_next_poll_and_basic_says_battery() {
    let Some(mut s) = sensor() else { return };
    joined(&mut s);
    s.run(SAMPLE_MS).unwrap();
    assert_eq!(reports(&records(&mut s)).len(), 1, "the first sample goes to the binding the coordinator made on the sensor's Device_annce");
    let asked = s.now();
    assert!(s.zcl_to(To::Endpoint(1), POWER, 0x00, &[0x20, 0x00, 0x21, 0x00], None, true).is_some());
    assert!(s.zcl_to(To::Endpoint(1), BASIC, 0x00, &[0x07, 0x00], None, true).is_some());
    s.run(2.0 * POLL_MS).unwrap();
    let recs = records(&mut s);
    let rsp = |cluster: u16| -> Vec<Vec<u8>> {
        recs.iter().filter(|r| r.kind == K_ZCL && u16::from_le_bytes([r.body[4], r.body[5]]) == cluster && r.body[10] == 0x01).map(|r| r.body[ZCL_LEN..].to_vec()).collect()
    };
    assert_eq!(rsp(POWER), [vec![0x20, 0x00, 0x00, 0x20, 33, 0x21, 0x00, 0x00, 0x20, 200]], "BatteryVoltage 3.3 V and BatteryPercentageRemaining 100 %: the supply the ADC reads, the T-Zigbee's regulated 3.3 V");
    assert_eq!(rsp(BASIC), [vec![0x07, 0x00, 0x00, 0x30, 0x03]], "PowerSource battery");
    assert!(recs.iter().filter(|r| r.kind == K_ZCL).all(|r| r.t - asked <= 2.0 * POLL_MS));
}

#[test]
fn a_sleeping_sensor_costs_little_to_emulate_an_hour_of_it_under_a_hundredth_of_an_hour_awake_and_keeps_no_wakes() {
    let Some(mut s) = sensor() else { return };
    let awake_ms = || {
        let mut b = sensor_with(false).unwrap();
        let a0 = act(&mut b);
        let wall = std::time::Instant::now();
        b.run(300.0).unwrap();
        let took = wall.elapsed().as_secs_f64();
        let a = act(&mut b);
        took / (a[A_AWAKE_MS] - a0[A_AWAKE_MS])
    };
    let before = awake_ms();
    joined(&mut s);
    let wall = std::time::Instant::now();
    let mut n = 0;
    for _ in 0..60 {
        s.run(60_000.0).unwrap();
        n += reports(&records(&mut s)).len();
    }
    let took = wall.elapsed().as_secs_f64();
    let awake_hour = 3_600_000.0 * before.max(awake_ms());
    assert!((119..=121).contains(&n), "{n} reports in an hour");
    assert!(took < awake_hour / 100.0, "an hour asleep took {took:.2} s, an hour awake would take {awake_hour:.0} s");
    assert!(s.w.air.dut.m.wakes.is_empty(), "the wakes are taken into records, not kept");
}
