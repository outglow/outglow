use std::path::PathBuf;

use webemu::layout::*;
use webemu::{elf_idle, elf_shift, Options, Sim};

const FRAME_MS: f64 = 1000.0 / 60.0;

fn image() -> (Vec<u8>, Vec<u8>) {
    let dir = std::env::var_os("WEBEMU_IMAGE_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/tc32"));
    let read = |name: &str| {
        let p = dir.join(name);
        std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e} (`cargo xtask build` builds it)", p.display()))
    };
    (read("bulb-tc32.bin"), read("bulb-tc32.elf"))
}

fn sim(cpi: i64) -> Sim {
    let (img, elf) = image();
    Sim::new(&img, Options { shift: elf_shift(&elf), idle: elf_idle(&elf), cpi, ..Options::default() }).unwrap()
}

struct Rec {
    kind: u8,
    t: f64,
    body: Vec<u8>,
}

fn records(s: &mut Sim) -> Vec<Rec> {
    let mut b = Vec::new();
    s.take_records(&mut b);
    let mut out = Vec::new();
    let mut at = BUF_HEAD_LEN;
    while at < b.len() {
        let len = u16::from_le_bytes([b[at + 2], b[at + 3]]) as usize;
        let t = f64::from_le_bytes(b[at + 8..at + 16].try_into().unwrap());
        out.push(Rec { kind: b[at], t, body: b[at + REC_HEAD_LEN..at + REC_HEAD_LEN + len].to_vec() });
        at += REC_HEAD_LEN + len;
    }
    out
}

fn until(s: &mut Sim, max_ms: f64, recs: &mut Vec<Rec>, what: &str, cond: impl Fn(&mut Sim) -> bool) {
    let end = s.now() + max_ms;
    while s.now() < end && !cond(s) {
        s.run(FRAME_MS).unwrap();
        recs.extend(records(s));
    }
    assert!(cond(s), "{what} by {:.1} s: {:?}", s.now() / 1000.0, s.ble_table());
}

fn state(s: &mut Sim) -> u8 {
    s.ble_table()[B_STATE] as u8
}

fn duty0(s: &mut Sim) -> f64 {
    s.observe()[O_DUTY]
}

fn app(recs: &[Rec], what: u8) -> Vec<&Rec> {
    recs.iter().filter(|r| r.kind == K_BLE_APP && r.body[0] == what).collect()
}

fn connected(cpi: i64) -> (Sim, Vec<Rec>) {
    let mut s = sim(cpi);
    let mut recs = Vec::new();
    until(&mut s, 2000.0, &mut recs, "the bulb advertises", |s| {
        let mut out = Vec::new();
        s.ble_adverts(&mut out);
        !out.is_empty()
    });
    s.ble_connect(0).unwrap();
    until(&mut s, 20_000.0, &mut recs, "connected and logged in", |s| state(s) == BS_READY);
    (s, recs)
}

#[test]
fn the_page_sees_the_bulbs_advertising_with_its_name_and_product() {
    let mut s = sim(3);
    s.set_coordinator(false);
    for _ in 0..120 {
        s.run(FRAME_MS).unwrap();
    }
    let mut out = Vec::new();
    s.ble_adverts(&mut out);
    assert!(out.len() > ADV_LEN, "{out:?}");
    let name_len = out[2] as usize;
    let name = String::from_utf8_lossy(&out[ADV_LEN..ADV_LEN + name_len]).into_owned();
    let product = u16::from_le_bytes([out[4], out[5]]);
    let count = u32::from_le_bytes(out[8..12].try_into().unwrap());
    let rssi = f64::from_le_bytes(out[32..40].try_into().unwrap());
    assert_eq!(out[0], 0);
    assert!(out[1] & AF_CONNECTABLE != 0 && out[1] & AF_CONNECTED == 0);
    assert!(!name.is_empty(), "name");
    assert_eq!(product, 0x20A7, "the dimmable bulb's BLE product");
    assert!((4..=8).contains(&count), "{count} advertising events in 2 s");
    assert!(rssi < -30.0 && rssi > -97.0, "{rssi}");
}

#[test]
fn the_app_connects_logs_in_and_its_on_changes_the_pwm_with_the_status_0x80_logged() {
    let (mut s, mut recs) = connected(3);
    let t = *s.ble_table();
    assert_eq!(t[B_LOGGED_IN], 1.0);
    assert!(t[B_HANDLES] >= 5.0, "{t:?}");
    assert!(t[B_ADDR] > 0.0);
    let mut gatt = Vec::new();
    s.ble_gatt(&mut gatt);
    assert_eq!(gatt.len() % CHR_LEN, 0);
    let roles: Vec<u8> = gatt.chunks(CHR_LEN).map(|c| c[3]).filter(|r| *r != 0).collect();
    for r in [0x11, 0x12, 0x14] {
        assert!(roles.contains(&r), "Telink characteristic 0x{r:x} in {roles:x?}");
    }
    assert!(app(&recs, BA_LOGIN).iter().any(|r| r.body[4] == 1), "a login record");

    s.ble_command(BO_OFF, 0, 0).unwrap();
    until(&mut s, 2000.0, &mut recs, "off", |s| duty0(s) == 0.0);
    let n0 = recs.len();
    s.ble_command(BO_ON, 0, 0).unwrap();
    until(&mut s, 2000.0, &mut recs, "the app's On lights PWM0", |s| duty0(s) > 0.5);
    for _ in 0..30 {
        s.run(FRAME_MS).unwrap();
        recs.extend(records(&mut s));
    }
    let after = &recs[n0..];
    let status = app(after, BA_STATUS);
    assert!(!status.is_empty(), "a status after On");
    let d = &status.last().unwrap().body[BLE_APP_LEN..];
    assert_eq!(d.len(), 19);
    assert_eq!(d[12] & 1, 1, "the status says on");
    assert!(app(after, BA_NOTIFY).iter().any(|r| r.body[1] == 0x80 && r.body.len() == BLE_APP_LEN + 20), "the raw notification 0x80");
    let pdus: Vec<String> = after
        .iter()
        .filter(|r| r.kind == K_BLE && r.body[0] == BD_FROM_BULB && r.body[1] == BL_ATT)
        .map(|r| String::from_utf8_lossy(&r.body[BLE_PDU_LEN..]).into_owned())
        .collect();
    assert!(pdus.iter().any(|p| p.split("Handle Value Ntf 1b").nth(1).is_some_and(|v| v.get(4..6) == Some("80"))), "{pdus:#?}");
    assert!(recs.iter().filter(|r| r.kind == K_BLE).all(|r| !String::from_utf8_lossy(&r.body[BLE_PDU_LEN..]).contains("] empty")));
    let t = *s.ble_table();
    assert_eq!(t[B_STATUS_FLAGS] as u8 & 1, 1);
    assert!(t[B_STATUSES] >= 1.0 && t[B_COMMANDS] == 2.0, "{t:?}");
    assert!(status.iter().all(|r| r.t > 0.0));
}

#[test]
fn with_a_connection_the_cpi_stays_3_and_a_higher_cpi_cannot_connect() {
    let (mut s, mut recs) = connected(3);
    assert_eq!(s.ble_table()[B_CPI], 3.0);
    assert_eq!(s.ble_table()[B_CPI_MAX], BLE_CPI_MAX as f64);
    for _ in 0..300 {
        s.run(FRAME_MS).unwrap();
        recs.extend(records(&mut s));
    }
    let t = *s.ble_table();
    assert_eq!(t[B_STATE] as u8, BS_READY, "the connection holds for 5 s at cpi 3");
    assert!(t[B_EVENTS] > 150.0, "{t:?}");
    assert_eq!(s.ble_connect(0).unwrap_err().0, E_BLE);

    let mut fast = sim(24);
    for _ in 0..60 {
        fast.run(FRAME_MS).unwrap();
    }
    let (code, text) = fast.ble_connect(0).unwrap_err();
    assert_eq!(code, E_CPI);
    assert!(text.contains("cpi 3"), "{text}");
    assert_eq!(fast.ble_table()[B_STATE] as u8, BS_NONE);
}

#[test]
fn a_disconnect_ends_the_connection_and_a_restart_of_the_bulb_too() {
    let (mut s, mut recs) = connected(3);
    s.ble_disconnect().unwrap();
    until(&mut s, 3000.0, &mut recs, "disconnected", |s| state(s) == BS_CLOSED);
    assert!(s.ble_command(BO_ON, 0, 0).is_err());
    s.ble_connect(0).unwrap();
    until(&mut s, 20_000.0, &mut recs, "connected again", |s| state(s) == BS_READY);
    s.reset().unwrap();
    until(&mut s, 1000.0, &mut recs, "gone with the restart", |s| state(s) == BS_CLOSED);
    for _ in 0..30 {
        s.run(FRAME_MS).unwrap();
    }
    let mut out = Vec::new();
    s.ble_adverts(&mut out);
    assert!(!out.is_empty() && out[1] & AF_CONNECTED == 0);
}

#[test]
fn in_a_world_of_two_bulbs_the_app_connects_to_the_second_and_drives_its_pwm_alone() {
    let (img, elf) = image();
    let mut s = Sim::new(&img, Options { shift: elf_shift(&elf), idle: elf_idle(&elf), log_frames: false, ..Options::default() }).unwrap();
    s.set_mac(0xF_F000).unwrap();
    let a = webemu::Added { shift: elf_shift(&elf), idle: elf_idle(&elf), mac_at: Some(0xF_F000), ..Default::default() };
    let b = s.add_device(&img, "bulb B", a).unwrap();
    s.place(b, 3.0, 0.0).unwrap();
    let mut recs = Vec::new();
    until(&mut s, 3000.0, &mut recs, "both advertise", |s| {
        let mut out = Vec::new();
        s.ble_adverts(&mut out);
        out.len() >= 2 * ADV_LEN
    });
    let mut out = Vec::new();
    s.ble_adverts(&mut out);
    let mut at = 0;
    let mut addrs = Vec::new();
    while at < out.len() {
        addrs.push(u64::from_le_bytes(out[at + 16..at + 24].try_into().unwrap()));
        at += ADV_LEN + out[at + 2] as usize;
    }
    assert_eq!(addrs.len(), 2);
    assert_ne!(addrs[0], addrs[1], "two addresses");
    s.ble_connect(b).unwrap();
    until(&mut s, 20_000.0, &mut recs, "the second bulb logged in", |s| state(s) == BS_READY);
    assert_eq!(s.ble_table()[B_NODE], b as f64);
    assert_eq!(s.ble_table()[B_ADDR], addrs[1] as f64);
    let duty = |s: &mut Sim, i: usize| {
        s.select(i).unwrap();
        s.observe()[O_DUTY]
    };
    s.ble_command(BO_OFF, 0, 0).unwrap();
    until(&mut s, 2000.0, &mut recs, "bulb B off", |s| duty(s, b) == 0.0);
    assert!(duty(&mut s, 0) > 0.5, "the first bulb stays on");
    s.ble_command(BO_ON, 0, 0).unwrap();
    until(&mut s, 2000.0, &mut recs, "bulb B on", |s| duty(s, b) > 0.5);
}
