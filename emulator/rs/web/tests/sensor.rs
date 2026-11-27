use std::path::PathBuf;

use tc32emu::Sleep;
use webemu::*;

const PD7: usize = 3 * 8 + 7;
const TEMPERATURE: u16 = 0x0402;
const SAMPLE_MS: f64 = 30_000.0;

fn sensor() -> Option<Sim> {
    let dir = std::env::var_os("WEBEMU_SENSOR_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/tc32-lilygo_t_zigbee-1.00-sensor"));
    let (Ok(bin), Ok(elf)) = (std::fs::read(dir.join("bulb-tc32.bin")), std::fs::read(dir.join("bulb-tc32.elf"))) else {
        eprintln!("skipped: no sensor image, cargo xtask build --profile sensor");
        return None;
    };
    let o = Options { shift: elf_shift(&elf), idle: elf_idle(&elf), ..Options::default() };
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
    while s.joined.is_none() && s.now() < 20_000.0 {
        s.run(50.0).unwrap();
    }
    assert!(s.joined.is_some(), "the sensor joins the coordinator: {}", s.summary());
}

fn act(s: &mut Sim) -> [f64; ACT_LEN] {
    let mut a = [0.0; ACT_LEN];
    s.activity(&mut a);
    a
}

#[test]
fn the_sensor_joins_sleeps_deep_with_its_32k_timer_between_reports_every_30_s_and_its_wakes_come_as_records() {
    let Some(mut s) = sensor() else { return };
    joined(&mut s);
    s.run(5000.0).unwrap();
    records(&mut s);
    let a0 = act(&mut s);
    let wall = std::time::Instant::now();
    s.run(3.0 * SAMPLE_MS).unwrap();
    let took = wall.elapsed();
    let a = act(&mut s);
    let d = |i: usize| a[i] - a0[i];
    let span = d(A_T);
    let asleep: f64 = (0..2 * SLEEP_KINDS).map(|i| d(A_SLEPT + i)).sum();
    assert!(asleep / span > 0.999, "asleep {asleep:.1} ms of {span:.1}");
    let deep32k_timer = d(A_SLEPT + 2 * Sleep::Deep32k as usize + 1);
    assert!(deep32k_timer / span > 0.99, "deep sleep keeping 32 kB with the 32 k timer {deep32k_timer:.1} ms of {span:.1}");
    assert!(took.as_secs_f64() < 5.0, "90 s of a sleeping sensor took {took:?}");

    let recs = records(&mut s);
    let reps = reports(&recs);
    let gaps: Vec<f64> = reps.windows(2).map(|w| w[1].0 - w[0].0).collect();
    assert!(reps.len() == 3 && gaps.iter().all(|g| (g - SAMPLE_MS).abs() < 5.0), "reports {reps:?}");
    let wakes: Vec<&Rec> = recs.iter().filter(|r| r.kind == K_WAKE).collect();
    assert!(wakes.iter().all(|w| w.body[0] == W_TIMER), "only the 32 k timer wakes it: {:?}", wakes.iter().map(|w| w.body[0]).collect::<Vec<_>>());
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
    assert!(pin.t >= pressed && pin.t - pressed < 1.0, "woke {:.3} ms after the press", pin.t - pressed);
    let reps = reports(&recs);
    assert_eq!(reps.len(), 1, "{reps:?}");
    assert!(reps[0].0 - pressed < 20.0 && reps[0].1 == value + 100, "report {reps:?}, value before {value}");
    let o = *s.observe();
    assert!(o[O_WAKES] >= 1.0 && o[O_WAKE_AT] >= pin.t);
}

#[test]
fn a_sleeping_sensor_costs_little_to_emulate_an_hour_of_it_takes_under_two_seconds_and_keeps_no_wakes() {
    let Some(mut s) = sensor() else { return };
    joined(&mut s);
    let wall = std::time::Instant::now();
    s.run(3_600_000.0).unwrap();
    let took = wall.elapsed();
    let n = reports(&records(&mut s)).len();
    assert!((119..=121).contains(&n), "{n} reports in an hour");
    assert!(took.as_secs_f64() < 2.0, "an hour took {took:?}");
    assert!(s.w.air.dut.m.wakes.is_empty(), "the wakes are taken into records, not kept");
}
