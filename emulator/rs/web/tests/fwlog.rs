use std::path::PathBuf;

use webemu::fwlog::{Entry, Reader};
use webemu::*;
use zigbee::fwlog::{id, ring, why};
use zigbee::hal::Trace;
use zigbee::stack::State;

mod common;

const AT: u32 = 0x84_1000;

fn sram() -> Vec<u8> {
    vec![0; 0x10000]
}

fn put(sram: &mut [u8], addr: u32, v: u32) {
    let at = (addr - 0x84_0000) as usize;
    sram[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn log(sram: &mut [u8], head: &mut u32, tick: u32, kind: u8, aux: u32) {
    let w = ring::encode(tick, &Trace { kind, aux, ..Trace::default() });
    for (i, v) in w.into_iter().enumerate() {
        put(sram, AT + (ring::at(*head) + 4 * i) as u32, v);
    }
    *head += 1;
    put(sram, AT + ring::HEAD as u32, *head);
}

fn read(r: &mut Reader, sram: &[u8], now_ms: f64, now_tick: u32) -> Vec<Entry> {
    let mut out = Vec::new();
    r.read(sram, now_ms, now_tick, &mut out);
    out
}

#[test]
fn the_reader_takes_new_entries_in_order_with_their_time_and_counts_those_the_ring_overwrote() {
    let mut s = sram();
    let mut r = Reader::new(AT);
    assert!(read(&mut r, &s, 0.0, 0).is_empty(), "no magic yet: the firmware has not started");
    put(&mut s, AT, ring::MAGIC);
    let mut head = 0;
    for i in 0..3 {
        log(&mut s, &mut head, 16_000 * i, 0x20, i);
    }
    let e = read(&mut r, &s, 1000.0, 16_000 * 4);
    assert_eq!(e.iter().map(|e| (e.t, e.ev.aux, e.lost)).collect::<Vec<_>>(), [(996.0, 0, 0), (997.0, 1, 0), (998.0, 2, 0)]);
    assert!(read(&mut r, &s, 1000.0, 16_000 * 4).is_empty(), "nothing twice");
    for i in 0..ring::ENTRIES as u32 + 88 {
        log(&mut s, &mut head, 0xffff_ff00u32.wrapping_add(i * 16), 0x21, 3 + i);
    }
    let e = read(&mut r, &s, 5000.0, 0xffff_ff00u32.wrapping_add(1000 * 16));
    assert_eq!(e.len(), ring::ENTRIES);
    assert_eq!((e[0].lost, e[0].ev.aux, e[1].lost), (88, 3 + 88, 0));
    assert!(e.windows(2).all(|w| w[0].ev.aux + 1 == w[1].ev.aux && w[0].t < w[1].t), "in order across the wrap of the tick");
    assert_eq!((r.events, r.lost), (3 + ring::ENTRIES as u64, 88));
    assert!((e[e.len() - 1].t - (5000.0 - (1000.0 - (ring::ENTRIES as f64 + 87.0)) / 1000.0)).abs() < 1e-9);
    put(&mut s, AT + ring::HEAD as u32, 0);
    head = 0;
    log(&mut s, &mut head, 5, 0x22, 7);
    let e = read(&mut r, &s, 6000.0, 5);
    assert_eq!(e.iter().map(|e| (e.ev.kind, e.ev.aux, e.lost)).collect::<Vec<_>>(), [(0x22, 7, 0)], "a restarted ring is read from its start");
}

#[test]
fn after_a_restart_the_ring_of_the_run_before_is_not_read_again_in_the_new_clock() {
    let mut s = sram();
    let mut r = Reader::new(AT);
    put(&mut s, AT, ring::MAGIC);
    let mut head = 0;
    for i in 0..3 {
        log(&mut s, &mut head, 16_000 * i, 0x20, i);
    }
    assert_eq!(read(&mut r, &s, 1000.0, 16_000 * 4).len(), 3);
    log(&mut s, &mut head, 16_000 * 5, 0x21, 3);
    log(&mut s, &mut head, 16_000 * 6, 0x21, 4);
    let mut out = Vec::new();
    r.restart(&s, Some(1010.0), &mut out);
    assert_eq!(out.iter().map(|e| (e.t, e.ev.aux)).collect::<Vec<_>>(), [(1001.0, 3), (1002.0, 4)], "the last entries of the run before, in its clock");
    assert!(read(&mut r, &s, 1010.5, 8000).is_empty(), "the old ring until the new run's startup writes its own");
    put(&mut s, AT + ring::HEAD as u32, 0);
    head = 0;
    assert!(read(&mut r, &s, 1011.0, 16_000).is_empty());
    log(&mut s, &mut head, 24_000, 0x22, 5);
    let e = read(&mut r, &s, 1012.0, 32_000);
    assert_eq!(e.iter().map(|e| (e.t, e.ev.aux)).collect::<Vec<_>>(), [(1011.5, 5)]);
    for i in 0..4 {
        log(&mut s, &mut head, 52_000 + 16 * i, 0x23, 6 + i);
    }
    let mut out = Vec::new();
    r.restart(&s, Some(1013.0), &mut out);
    assert!(out.is_empty(), "entries the old clock puts after the restart are not taken for the old run's");
    assert!(read(&mut r, &s, 1014.0, 48_000).is_empty());
    put(&mut s, AT + ring::HEAD as u32, 0);
    head = 0;
    log(&mut s, &mut head, 800, 0x24, 10);
    let mut out = Vec::new();
    r.restart(&s, None, &mut out);
    assert!(out.is_empty());
    let e = read(&mut r, &s, 1015.0, 8800);
    assert_eq!(e.iter().map(|e| (e.t, e.ev.aux)).collect::<Vec<_>>(), [(1014.5, 10)], "a ring the new run already began is read at once");
    assert_eq!((r.events, r.lost), (7, 0));
}

#[test]
fn a_record_of_the_firmware_holds_the_event_its_losses_and_its_tick() {
    let e = Entry { t: 1.0, tick: 0x0102_0304, ev: Trace { kind: 1, detail: 2, seq: 3, src: 0x0405, peer: 0x0607, aux: 0x0809_0a0b }, lost: 0x0c0d_0e0f };
    let b = webemu::fwlog::body(&e);
    assert_eq!(b.len(), FIRMWARE_LEN);
    assert_eq!(b, [1, 2, 3, 0, 5, 4, 7, 6, 0x0b, 0x0a, 9, 8, 0x0f, 0x0e, 0x0d, 0x0c, 4, 3, 2, 1]);
}

fn image(dir: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    let root = std::env::var_os("WEBEMU_IMAGE_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target"));
    let d = root.join(dir);
    Some((std::fs::read(d.join("bulb-tc32.bin")).ok()?, std::fs::read(d.join("bulb-tc32.elf")).ok()?))
}

fn records(s: &mut Sim) -> Vec<(u8, f64, Vec<u8>)> {
    let mut buf = Vec::new();
    s.take_records(&mut buf);
    let mut v = Vec::new();
    let mut at = BUF_HEAD_LEN;
    while at < buf.len() {
        let len = u16::from_le_bytes([buf[at + 2], buf[at + 3]]) as usize;
        let t = f64::from_le_bytes(buf[at + 8..at + 16].try_into().unwrap());
        v.push((buf[at], t, buf[at + REC_HEAD_LEN..at + REC_HEAD_LEN + len].to_vec()));
        at += REC_HEAD_LEN + len;
    }
    v
}

fn trace_of(b: &[u8]) -> Trace {
    Trace {
        kind: b[0],
        detail: b[1],
        seq: b[2],
        src: u16::from_le_bytes([b[4], b[5]]),
        peer: u16::from_le_bytes([b[6], b[7]]),
        aux: u32::from_le_bytes(b[8..12].try_into().unwrap()),
    }
}

#[test]
fn the_lilygo_trace_image_logs_its_join_its_neighbour_and_a_mac_entry_for_every_frame_it_sends() {
    let Some((bin, elf)) = image("tc32-lilygo_t_zigbee-1.00-trace") else {
        eprintln!("skipped: no LILYGO trace image, cargo xtask build --board LILYGO_T_ZigBee-1.00 --profile bulb-trace");
        return;
    };
    let ring_at = scenarios::image::elf_symbol(&elf, "ZB_TRACE").expect("the trace image has its ring");
    let o = Options { shift: elf_shift(&elf), idle: elf_idle(&elf), ..Options::default() };
    let mut s = Sim::new(&bin, o).unwrap();
    s.set_fwlog(Some(ring_at));
    let mut all = Vec::new();
    while s.now() < 10_000.0 {
        s.run(250.0).unwrap();
        all.extend(records(&mut s));
    }
    assert!(s.joined().is_some(), "joined in 10 s");
    let fw: Vec<(f64, Trace)> = all.iter().filter(|r| r.0 == K_FIRMWARE).map(|r| (r.1, trace_of(&r.2))).collect();
    assert!(fw.windows(2).all(|w| w[0].0 <= w[1].0 + 1e-6), "in the order of time");
    assert!(fw.iter().all(|(_, t)| zigbee::fwlog::def(t.kind).is_some()), "every event is in the table");
    let boot = fw.iter().find(|(_, t)| t.kind == id::BOOT).expect("the boot");
    assert!(boot.0 < 50.0, "the boot at {} ms", boot.0);
    let up = fw
        .iter()
        .find(|(_, t)| t.kind == id::STATE && t.seq == State::Up as u8 && t.src == why::NETWORK_KEY as u16)
        .expect("the state goes up with the network key");
    let joined = all.iter().find(|r| r.0 == K_JOINED).unwrap().1;
    assert!(up.0 <= joined, "up at {} ms, the coordinator saw it at {joined} ms", up.0);
    assert!(fw.iter().any(|(_, t)| t.kind == id::STATE && t.seq == State::WaitKey as u8), "associated first");
    assert!(fw.iter().any(|(_, t)| t.kind == id::PARENT && t.src == 0x0000 && t.seq > 0), "the coordinator is its first neighbour, with its LQI");
    assert!(fw.iter().any(|(_, t)| t.kind == id::NV_STORE || t.kind == id::NV_PAIR), "NV is written");
    let frames: Vec<&Vec<u8>> = all.iter().filter(|r| r.0 == K_FRAME && r.2[9] == 0 && r.2[12] & 7 != 2).map(|r| &r.2).collect();
    let macs: Vec<&Trace> = fw.iter().map(|x| &x.1).filter(|t| t.kind == id::MAC).collect();
    assert!(macs.iter().all(|t| t.aux & 0xff >= 1), "every transmission took at least one attempt");
    let sent: u32 = macs.iter().map(|t| (t.aux & 0xff) - ((t.aux >> 8) & 0xff)).sum();
    let n = frames.len() as u32;
    assert!(sent.abs_diff(n) <= 2, "{sent} attempts on air by the MAC entries, {n} frames of the device but ACKs in the log");
}

#[test]
fn an_image_without_a_ring_gives_no_firmware_records() {
    let Some((bin, elf)) = image("tc32-lilygo_t_zigbee-1.00") else {
        eprintln!("skipped: no LILYGO image, cargo xtask build --board LILYGO_T_ZigBee-1.00");
        return;
    };
    assert_eq!(scenarios::image::elf_symbol(&elf, "ZB_TRACE"), None);
    let o = Options { shift: elf_shift(&elf), idle: elf_idle(&elf), ..Options::default() };
    let mut s = Sim::new(&bin, o).unwrap();
    s.set_fwlog(None);
    s.run(3000.0).unwrap();
    assert!(records(&mut s).iter().all(|r| r.0 != K_FIRMWARE));
}

#[test]
fn after_a_watchdog_restart_the_firmware_log_goes_on_in_the_time_of_the_world() {
    let Some((bin, elf)) = image("tc32-lilygo_t_zigbee-1.00-trace") else {
        eprintln!("skipped: no LILYGO trace image, cargo xtask build --board LILYGO_T_ZigBee-1.00 --profile bulb-trace");
        return;
    };
    let ring_at = scenarios::image::elf_symbol(&elf, "ZB_TRACE").expect("the trace image has its ring");
    let o = Options { shift: elf_shift(&elf), idle: elf_idle(&elf), ..Options::default() };
    let mut s = Sim::new(&bin, o).unwrap();
    s.set_fwlog(Some(ring_at));
    let mut all = Vec::new();
    while s.now() < 10_000.0 {
        s.run(250.0).unwrap();
        all.extend(records(&mut s));
    }
    assert!(s.joined().is_some(), "joined in 10 s");
    let t0 = s.now();
    common::restart_by_itself(&mut s, 500.0, true);
    while s.now() < t0 + 3000.0 {
        s.run(250.0).unwrap();
        all.extend(records(&mut s));
    }
    let start = all.iter().find(|r| r.0 == K_RESET && r.1 > t0).map(|r| r.1).expect("the restart is a record");
    assert!((start - (t0 + 500.0)).abs() < 50.0, "the restart at {start} ms, 0.5 s after {t0} ms");
    let fw: Vec<(f64, Trace)> = all.iter().filter(|r| r.0 == K_FIRMWARE).map(|r| (r.1, trace_of(&r.2))).collect();
    assert!(fw.windows(2).all(|w| w[0].0 <= w[1].0 + 1e-6), "in the order of time across the restart");
    let boots: Vec<f64> = fw.iter().filter(|(_, t)| t.kind == id::BOOT).map(|x| x.0).collect();
    assert_eq!(boots.len(), 2, "{boots:?}");
    assert!(boots[1] >= start && boots[1] < start + 50.0, "the second boot at {} ms, the restart at {start} ms", boots[1]);
    let up = fw.iter().filter(|(_, t)| t.kind == id::STATE && t.seq == State::Up as u8).map(|x| x.0).next_back().unwrap();
    assert!(up > start && up < start + 1000.0, "up again from NV at {up} ms");
}
