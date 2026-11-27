use std::path::PathBuf;

use webemu::*;
use webemu::exports;

fn image() -> Option<(Vec<u8>, Vec<u8>)> {
    let dir = std::env::var_os("WEBEMU_IMAGE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/tc32-lilygo_t_zigbee-1.00"));
    let bin = std::fs::read(dir.join("bulb-tc32.bin")).ok()?;
    let elf = std::fs::read(dir.join("bulb-tc32.elf")).ok()?;
    Some((bin, elf))
}

fn sim() -> Option<Sim> {
    let Some((bin, elf)) = image() else {
        eprintln!("skipped: no LILYGO image, cargo xtask build --board LILYGO_T_ZigBee-1.00");
        return None;
    };
    let o = Options { shift: elf_shift(&elf), idle: elf_idle(&elf), ..Options::default() };
    Some(Sim::new(&bin, o).unwrap())
}

fn kinds(buf: &[u8]) -> Vec<(u8, u32)> {
    let mut v = Vec::new();
    let mut at = BUF_HEAD_LEN;
    while at < buf.len() {
        let len = u16::from_le_bytes([buf[at + 2], buf[at + 3]]) as usize;
        v.push((buf[at], u32::from_le_bytes(buf[at + 4..at + 8].try_into().unwrap())));
        at += REC_HEAD_LEN + len;
    }
    v
}

#[test]
fn the_lilygo_image_joins_and_the_world_keeps_only_the_last_frames() {
    let Some(mut s) = sim() else { return };
    let mut out = Vec::new();
    let mut all = Vec::new();
    while s.now() < 5000.0 && s.joined.is_none() {
        s.run(50.0).unwrap();
        assert!(s.w.air.frames.len() <= AIR_KEEP, "{} frames kept", s.w.air.frames.len());
        s.take_records(&mut out);
        all.extend(kinds(&out));
    }
    let o = *s.observe();
    assert_eq!(o[O_JOINED], 1.0, "joined within {} ms", s.now());
    assert_ne!(o[O_SHORT], -1.0);
    assert_eq!(o[O_VERSION], API_VERSION as f64);
    assert!(o[O_FRAMES] > AIR_KEEP as f64);
    assert_eq!(o[O_RECORDS_DROPPED], 0.0);
    let n = |k: u8| all.iter().filter(|r| r.0 == k).count();
    assert_eq!(n(K_FRAME), o[O_FRAMES] as usize);
    assert_eq!(n(K_LAYERS), n(K_FRAME));
    assert_eq!(n(K_JOINED), 1);
    assert!(n(K_WORLD) > 0);
    assert!(all.windows(2).all(|w| w[1].1 == w[0].1 + 1), "records in order, none missing");
}

#[test]
fn the_logs_of_the_radios_and_the_coordinator_stay_short() {
    let Some(mut s) = sim() else { return };
    let mut out = Vec::new();
    while s.now() < 120_000.0 {
        s.run(1000.0 / 60.0).unwrap();
        s.take_records(&mut out);
        s.take_log();
    }
    let r = s.w.air.dut.ble_radio.b();
    let ble = [r.adv_tx.len(), r.cmds.len(), r.misses.len(), r.fifo_log.len(), r.leads.len(), r.rx_on.len()];
    assert!(ble.iter().all(|&n| n <= 2 * LOG_KEEP), "{ble:?}");
    drop(r);
    let c = &s.w.coord;
    let coord = [c.events.len(), c.st.tx_log.len(), c.st.no_ack.len(), c.zcl_rsp.len()];
    assert!(coord.iter().all(|&n| n <= 2 * LOG_KEEP), "{coord:?}");
    assert!(s.w.air.frames.len() <= AIR_KEEP);
    assert!(s.ring.bytes() == 0);
}

#[test]
fn a_small_ring_keeps_the_last_records_in_order_and_counts_the_rest() {
    let Some(mut s) = sim() else { return };
    s.ring.set_capacity(2048);
    s.run(3000.0).unwrap();
    let mut out = Vec::new();
    s.take_records(&mut out);
    let o = *s.observe();
    let got = kinds(&out);
    let dropped = u32::from_le_bytes(out[4..8].try_into().unwrap()) as usize;
    assert!(dropped > 0);
    assert_eq!(o[O_RECORDS_DROPPED] as usize, dropped);
    assert_eq!(dropped + got.len(), o[O_RECORDS] as usize);
    assert!(out.len() <= BUF_HEAD_LEN + 2048);
    assert!(got.windows(2).all(|w| w[1].1 == w[0].1 + 1));
    assert_eq!(got.last().unwrap().1 as f64, o[O_RECORDS] - 1.0);
}

fn put(at: *mut u8, b: &[u8]) {
    unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), at, b.len()) }
}

#[test]
fn sim_new_takes_the_offset_and_idle_loop_of_a_manifest_in_place_of_the_elf() {
    let Some((bin, elf)) = image() else { return };
    let (at, size) = elf_idle(&elf).unwrap();
    put(exports::image_buf(bin.len()), &bin);
    let lo = (at & !1) as i32;
    assert_eq!(exports::sim_new(3, 11, 1, 0, 0, lo + 2, lo), E_ARG);
    assert_eq!(exports::sim_new(3, 11, 1, 0, 0, -4, 0), E_ARG);
    assert_eq!(exports::sim_new(3, 11, 1, 0, 0, lo, lo + size as i32), E_OK);
    let mut joined = false;
    while exports::sim_now() < 5000.0 && !joined {
        assert_eq!(exports::sim_run(50.0), E_OK);
        joined = unsafe { *exports::sim_observe().add(O_JOINED) } == 1.0;
    }
    assert!(joined, "joined within {} ms", exports::sim_now());
    let n = exports::sim_log();
    let line = String::from_utf8(unsafe { std::slice::from_raw_parts(exports::out_ptr(), n) }.to_vec()).unwrap();
    assert!(line.contains(&format!("link offset 0x0, cpi 3, idle loop Some(({lo}, {size}))")), "{line}");
}

fn pin_field(p: &[f64; PINS_LEN], pin: usize, f: usize) -> f64 {
    p[pin * PIN_STRIDE + PIN[f].index]
}

fn joined_sim() -> Option<Sim> {
    let mut s = sim()?;
    while s.now() < 5000.0 && s.joined.is_none() {
        s.run(50.0).unwrap();
    }
    assert!(s.joined.is_some());
    Some(s)
}

#[test]
fn pa0_is_pwm0_inverted_and_pd4_never_changes_through_on_and_off() {
    let Some(mut s) = joined_sim() else { return };
    let mut p = [0.0; PINS_LEN];
    let (pa0, pd4) = (0, 3 * 8 + 4);
    let mut pd4_seen = Vec::new();
    let t0 = s.now();
    let mut k = 0;
    while s.now() < t0 + 60_000.0 {
        if k % 40 == 0 {
            assert!(s.zcl(6, if (k / 40) % 2 == 0 { 0 } else { 1 }, &[]));
        }
        k += 1;
        s.run(250.0).unwrap();
        s.pins(&mut p);
        assert_eq!(pin_field(&p, pa0, 0), F_PWM as f64);
        assert_eq!(pin_field(&p, pa0, 6), 0.0);
        assert_eq!(pin_field(&p, pa0, 7), 1.0);
        pd4_seen.push((pin_field(&p, pd4, 0), pin_field(&p, pd4, 3), s.observe()[O_PINS + pd4]));
    }
    assert!(pd4_seen.windows(2).all(|w| w[0] == w[1]), "PD4 changed: {:?}", pd4_seen.first());
    assert!(matches!(pd4_seen[0].0 as u8, F_GPIO_IN | F_GPIO_OUT | F_OTHER), "{:?}", pd4_seen[0]);
    assert_eq!(pd4_seen[0].2, 0.0);
}

#[test]
fn the_pwm_channel_keeps_its_period_and_pa0_falls_with_the_level() {
    let Some(mut s) = joined_sim() else { return };
    let mut p = [0.0; PINS_LEN];
    let pwm = |p: &[f64; PINS_LEN], f: usize| p[PINS_PWM_AT + PWM[f].index];
    assert!(s.zcl(8, 4, &[254, 0, 0]));
    s.run(1500.0).unwrap();
    s.pins(&mut p);
    let (max, duty, hz) = (pwm(&p, 2), pwm(&p, 5), pwm(&p, 4));
    assert_eq!(pwm(&p, 0), 1.0);
    assert!(max > 0.0 && hz > 100.0, "max {max}, {hz} Hz");
    assert!(s.zcl(8, 4, &[64, 0, 0]));
    s.run(1500.0).unwrap();
    s.pins(&mut p);
    assert_eq!(pwm(&p, 2), max);
    let on_pa0 = |d: f64| 1.0 - d;
    assert!(on_pa0(pwm(&p, 5)) < on_pa0(duty) / 2.0, "PWM0 {duty} then {}, PWM0_N on PA0 the opposite", pwm(&p, 5));
    assert!((s.observe()[O_PINS] - on_pa0(pwm(&p, 5))).abs() < 1e-9);
    assert_eq!(pwm(&p, 6) / max, hz);
}

#[test]
fn a_pin_held_from_outside_reads_its_level_until_let_go() {
    let Some(mut s) = joined_sim() else { return };
    let mut p = [0.0; PINS_LEN];
    let pd7 = 3 * 8 + 7;
    s.pins(&mut p);
    let free = (pin_field(&p, pd7, 3), pin_field(&p, pd7, 4));
    for level in [false, true] {
        s.hold_pin(pd7, Some(level)).unwrap();
        s.run(20.0).unwrap();
        s.pins(&mut p);
        assert_eq!((pin_field(&p, pd7, 3), pin_field(&p, pd7, 4)), (level as u8 as f64, 0.0));
    }
    s.hold_pin(pd7, None).unwrap();
    s.run(20.0).unwrap();
    s.pins(&mut p);
    assert_eq!((pin_field(&p, pd7, 3), pin_field(&p, pd7, 4)), free);
    assert!(s.hold_pin(32, None).is_err());
}
