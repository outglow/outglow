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
