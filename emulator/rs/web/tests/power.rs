use std::path::PathBuf;

use webemu::*;

mod common;

const COUNTER_AT: usize = 0x7_f000;

fn sim() -> Option<Sim> {
    let dir = std::env::var_os("WEBEMU_IMAGE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/tc32-lilygo_t_zigbee-1.00"));
    let (Ok(bin), Ok(elf)) = (std::fs::read(dir.join("bulb-tc32.bin")), std::fs::read(dir.join("bulb-tc32.elf"))) else {
        eprintln!("skipped: no LILYGO image, cargo xtask build --board LILYGO_T_ZigBee-1.00");
        return None;
    };
    let o = Options { shift: elf_shift(&elf), idle: elf_idle(&elf), ..Options::default() };
    let mut s = Sim::new(&bin, o).unwrap();
    s.set_counter_at(Some(COUNTER_AT)).unwrap();
    Some(s)
}

fn settled() -> Option<(Sim, u16)> {
    let mut s = sim()?;
    while s.now() < 10_000.0 {
        s.run(50.0).unwrap();
    }
    let (short, _) = s.joined().expect("joined in 10 s");
    assert_eq!(s.counter(), Some(0));
    Some((s, short))
}

fn run(s: &mut Sim, ms: f64, log: &mut String) {
    let end = s.now() + ms;
    while s.now() < end {
        s.run(50.0).unwrap();
        log.push_str(&s.take_log());
    }
}

fn associations(log: &str) -> usize {
    log.matches("coord: association-request").count()
}

#[test]
fn a_power_cut_keeps_the_network_and_counts_a_power_on() {
    let Some((mut s, short)) = settled() else { return };
    let mut log = s.take_log();
    let before = associations(&log);
    s.power(false).unwrap();
    assert_eq!(s.observe()[O_POWER], 0.0);
    assert_eq!(s.observe()[O_PINS], 0.0, "no LED without power");
    run(&mut s, 2000.0, &mut log);
    s.power(true).unwrap();
    run(&mut s, 3000.0, &mut log);
    let o = *s.observe();
    assert_eq!((o[O_POWER], o[O_RESETS], o[O_CAUSE]), (1.0, 1.0, C_POWER_ON as f64));
    let after = &log[log.find("power on").unwrap()..];
    assert!(after.contains(&format!("coord: device-announce short={short:#06x}")), "the bulb announces itself again from NV: {after}");
    assert_eq!(o[O_COUNTER], 1.0);
    assert_eq!(associations(&log), before, "no new association");
    assert_eq!(s.joined().map(|j| j.0), Some(short));
    assert!(log.contains("restart #1: power-on, power-on counter 1"), "{log}");
}

#[test]
fn resetb_restarts_the_chip_without_counting_a_power_on() {
    let Some((mut s, short)) = settled() else { return };
    let mut log = String::new();
    s.reset().unwrap();
    run(&mut s, 3000.0, &mut log);
    let o = *s.observe();
    assert_eq!((o[O_RESETS], o[O_CAUSE], o[O_COUNTER]), (1.0, C_RESETB as f64, 0.0));
    assert_eq!(s.joined().map(|j| j.0), Some(short));
    assert!(log.contains("restart #1: RESETB, power-on counter 0"), "{log}");
    s.power(false).unwrap();
    assert!(s.reset().is_err());
}

#[test]
fn the_factory_reset_sequence_leaves_the_network_and_joins_again() {
    let Some((mut s, short)) = settled() else { return };
    let mut log = s.take_log();
    let before = associations(&log);
    s.factory_reset().unwrap();
    let o = *s.observe();
    assert_eq!((o[O_PLAN_MS], o[O_PLAN_STEPS]), (PLAN_MS, 6.0));
    let mut steps = vec![];
    while s.observe()[O_PLAN_MS] > 0.0 {
        run(&mut s, 50.0, &mut log);
        let k = s.observe()[O_PLAN_STEP];
        if steps.last() != Some(&k) {
            steps.push(k);
        }
        assert!(s.now() < 60_000.0, "the sequence ends");
    }
    assert_eq!(steps, [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 0.0], "power-ons done; the sixth ends the sequence");
    run(&mut s, 15_000.0, &mut log);
    assert_eq!(associations(&log), before + 1, "associates anew");
    assert!(log.contains(&format!("left the network: {short:#06x}")), "{log}");
    assert_eq!(s.joined().map(|j| j.0), Some(short));
    assert_eq!(s.observe()[O_RESETS], 6.0);
}

#[test]
fn the_fifth_power_on_of_the_sequence_does_not_reset_the_sixth_does() {
    let Some((mut s, short)) = settled() else { return };
    let mut log = s.take_log();
    let before = associations(&log);
    for (i, long) in bulb_core::reset::SEQUENCE.into_iter().enumerate() {
        s.power(false).unwrap();
        run(&mut s, CUT_MS, &mut log);
        s.power(true).unwrap();
        run(&mut s, if long { LONG_ON_MS } else { SHORT_ON_MS }, &mut log);
        assert_eq!(associations(&log), before, "power-on {} of the sequence", i + 1);
    }
    assert_eq!(s.counter(), Some(7));
    s.power(false).unwrap();
    run(&mut s, CUT_MS, &mut log);
    s.power(true).unwrap();
    run(&mut s, 10_000.0, &mut log);
    assert_eq!(associations(&log), before + 1);
    assert_eq!(s.joined().map(|j| j.0), Some(short));
}

#[test]
fn erasing_nv_starts_the_image_as_new() {
    let Some((mut s, _)) = settled() else { return };
    let mut log = s.take_log();
    let before = associations(&log);
    s.erase_nv().unwrap();
    assert_eq!(s.counter(), Some(0));
    run(&mut s, 10_000.0, &mut log);
    assert_eq!(associations(&log), before + 1);
    assert!(s.joined().is_some());
}

#[test]
fn a_pin_held_low_stays_low_through_a_power_cycle() {
    let Some((mut s, _)) = settled() else { return };
    let pd7 = 3 * 8 + 7;
    s.hold_pin(pd7, Some(false)).unwrap();
    s.run(20.0).unwrap();
    assert_eq!(s.observe()[O_PADS + 3] as u8 >> 7 & 1, 0);
    s.power(false).unwrap();
    s.run(500.0).unwrap();
    s.power(true).unwrap();
    s.run(500.0).unwrap();
    assert_eq!(s.observe()[O_PADS + 3] as u8 >> 7 & 1, 0, "still held after the chip's clock started again");
    s.hold_pin(pd7, Some(true)).unwrap();
    s.run(20.0).unwrap();
    assert_eq!(s.observe()[O_PADS + 3] as u8 >> 7 & 1, 1);
}

#[test]
fn the_exports_refuse_what_the_board_cannot_do() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/tc32-lilygo_t_zigbee-1.00");
    let Ok(bin) = std::fs::read(dir.join("bulb-tc32.bin")) else { return };
    assert_eq!(exports::sim_power(0), E_NO_SIM);
    let at = exports::image_buf(bin.len());
    unsafe { std::ptr::copy_nonoverlapping(bin.as_ptr(), at, bin.len()) };
    assert_eq!(exports::sim_new(3, 11, 1, 0, 0, 0, 0), E_OK);
    assert_eq!(exports::sim_counter_at(0x7_f001), E_ARG);
    assert_eq!(exports::sim_counter_at(0x10_0000), E_ARG);
    assert_eq!(exports::sim_counter_at(COUNTER_AT as i32), E_OK);
    assert_eq!(exports::sim_run(100.0), E_OK);
    assert_eq!(exports::sim_power(2), E_ARG);
    assert_eq!(exports::sim_power(0), E_OK);
    assert_eq!(exports::sim_reset(), E_OFF);
    assert_eq!(exports::sim_run(100.0), E_OK);
    let obs = |i: usize| unsafe { *exports::sim_observe().add(i) };
    assert_eq!((obs(O_POWER), obs(O_RESETS)), (0.0, 0.0));
    assert_eq!(exports::sim_power(1), E_OK);
    assert_eq!(exports::sim_run(100.0), E_OK);
    assert_eq!((obs(O_POWER), obs(O_RESETS), obs(O_COUNTER)), (1.0, 1.0, 2.0));
    assert_eq!(exports::sim_reset(), E_OK);
    assert_eq!(exports::sim_factory_reset(), E_OK);
    assert_eq!(exports::sim_run(100.0), E_OK);
    assert_eq!((obs(O_PLAN_MS), obs(O_PLAN_DONE_MS)), (PLAN_MS, 0.0), "waits for the power-on to count as one that lasted");
    assert_eq!(exports::sim_erase_nv(), E_OK);
    assert_eq!(obs(O_PLAN_MS), 0.0);
}

#[test]
fn after_resetb_left_the_count_open_the_sequence_starts_with_a_power_on_and_still_resets() {
    let Some(mut s) = sim() else { return };
    let mut log = String::new();
    run(&mut s, 3000.0, &mut log);
    assert_eq!(s.counter(), Some(1));
    s.reset().unwrap();
    run(&mut s, 7000.0, &mut log);
    assert_eq!(s.counter(), Some(1), "a warm start counts nothing and closes nothing");
    let before = associations(&log);
    s.factory_reset().unwrap();
    assert_eq!(s.observe()[O_POWER], 0.0);
    while s.observe()[O_PLAN_MS] > 0.0 {
        run(&mut s, 50.0, &mut log);
        assert!(s.now() < 90_000.0, "the sequence ends");
    }
    run(&mut s, 15_000.0, &mut log);
    assert_eq!(associations(&log), before + 1, "{log}");
}

fn time_of(line: &str) -> f64 {
    line.trim_start_matches('[').split(" ms]").next().and_then(|t| t.trim().parse().ok()).unwrap_or(f64::NAN)
}

#[test]
fn a_restart_by_the_watchdog_or_by_the_firmware_itself_goes_on_in_the_time_of_the_world() {
    for (watchdog, cause, why) in [(true, C_WATCHDOG, "watchdog"), (false, C_SOFTWARE, "software reset")] {
        let Some((mut s, short)) = settled() else { return };
        let mut log = s.take_log();
        let t0 = s.now();
        common::restart_by_itself(&mut s, 500.0, watchdog);
        run(&mut s, 3000.0, &mut log);
        let o = *s.observe();
        assert_eq!((o[O_RESETS], o[O_CAUSE], o[O_COUNTER]), (1.0, cause as f64, 0.0), "{why}");
        let line = log.lines().find(|l| l.contains(&format!("restart #1: {why}"))).unwrap_or_else(|| panic!("{why}: {log}"));
        let t = time_of(line);
        assert!((t - (t0 + 500.0)).abs() < 50.0, "{why}: the restart is logged at {t} ms, 0.5 s after {t0} ms");
        assert!((o[O_UP_MS] - (s.now() - t)).abs() < 1.0 && o[O_UP_MS] < 3000.0, "{why}: up {} ms since the restart", o[O_UP_MS]);
        let after = &log[log.find(line).unwrap()..];
        let announce = after.lines().find(|l| l.contains(&format!("coord: device-announce short={short:#06x}")));
        let at = announce.map(time_of).unwrap_or_else(|| panic!("{why}: the bulb announces itself again from NV: {after}"));
        assert!(at > t && at < t + 1500.0, "{why}: announced at {at} ms, the restart at {t} ms");
        assert_eq!(s.joined().map(|j| j.0), Some(short));
    }
}
