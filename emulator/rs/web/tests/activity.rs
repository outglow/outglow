use std::collections::HashSet;
use std::path::PathBuf;

use scenarios::sims::sleepy_node::sleeper_image;
use tc32emu::Sleep;
use webemu::meter::{tx_level, METER_STEP_MS};
use webemu::*;

pub const SLEEPER_PERIOD_32K: u32 = 10 * 32_768;
pub const SLEEPER_WINDOW_TICKS: u32 = 160_000;

fn lilygo() -> Option<Sim> {
    let dir = std::env::var_os("WEBEMU_IMAGE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/tc32-lilygo_t_zigbee-1.00"));
    let (Ok(bin), Ok(elf)) = (std::fs::read(dir.join("bulb-tc32.bin")), std::fs::read(dir.join("bulb-tc32.elf"))) else {
        eprintln!("skipped: no LILYGO image, cargo xtask build --board LILYGO_T_ZigBee-1.00");
        return None;
    };
    let o = Options { shift: elf_shift(&elf), idle: elf_idle(&elf), ..Options::default() };
    Some(Sim::new(&bin, o).unwrap())
}

fn act(s: &mut Sim) -> [f64; ACT_LEN] {
    let mut a = [0.0; ACT_LEN];
    s.activity(&mut a);
    a
}

fn powered_ms(a: &[f64; ACT_LEN]) -> f64 {
    a[A_AWAKE_MS] + a[A_STALL_MS] + a[A_SLEPT..A_SLEPT + 2 * SLEEP_KINDS].iter().sum::<f64>()
}

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../site/test-node/fixtures/sleeper.bin")
}

#[test]
fn every_activity_field_has_its_own_indices_below_the_length_and_the_sleeps_are_named_in_the_emulators_order() {
    let mut used = HashSet::new();
    for f in ACT.iter() {
        for i in f.index..f.index + f.len {
            assert!(i < ACT_LEN && used.insert(i), "{} at {i}", f.name);
        }
    }
    assert_eq!(used.len(), ACT_LEN);
    let names: Vec<String> = Sleep::ALL.iter().map(|s| format!("{s:?}").to_lowercase()).collect();
    assert_eq!(SLEEPS.map(|(n, _)| n.to_string()).to_vec(), names);
    assert!(SLEEPS.iter().enumerate().all(|(i, (_, k))| *k as usize == i));
    let ts = protocol_ts();
    assert!(ts.contains("export const ACT_LEN = 52;") && ts.contains("  pinDrivenMs: 20,") && ts.contains("  deep32k: 4,"), "{ts}");
}

#[test]
fn the_tx_level_is_read_back_from_the_three_registers_rf_set_power_level_writes() {
    let mut regs = vec![0u8; 0x1300];
    assert_eq!(tx_level(&regs), 0);
    regs[0x1226] = 0x80;
    regs[0x1227] = 0x1F;
    assert_eq!(tx_level(&regs), 0x3F);
    regs[0x1225] = 0x40;
    regs[0x1226] = 0x00;
    regs[0x1227] = 0xF4;
    assert_eq!(tx_level(&regs), 0xA8);
    regs[0x1226] = 0x7F;
    assert_eq!(tx_level(&regs), 0xA8);
    regs[0x1225] = 0xBF;
    assert_eq!(tx_level(&regs), 0x28);
}

#[test]
fn the_lilygo_image_listens_all_the_time_never_sleeps_sends_at_its_default_power_and_drives_its_green_led() {
    let Some(mut s) = lilygo() else { return };
    while s.joined().is_none() && s.now() < 10_000.0 {
        s.run(50.0).unwrap();
    }
    assert!(s.joined().is_some());
    let a0 = act(&mut s);
    s.run(60_000.0).unwrap();
    let a = act(&mut s);
    let d = |i: usize| a[i] - a0[i];
    let span = d(A_T);
    assert!((span - 60_000.0).abs() < 1.0, "{span}");
    assert!(d(A_RX_ON_MS) / span >= 0.99, "receiver on {} ms of {span}", d(A_RX_ON_MS));
    assert!(a[A_SLEPT..A_SLEPT + 2 * SLEEP_KINDS].iter().all(|ms| *ms == 0.0), "{:?}", &a[A_SLEPT..A_RX_ON_MS]);
    assert!((powered_ms(&a) - a[A_T]).abs() < 1.0, "awake and stalled {} ms of {} ms", powered_ms(&a), a[A_T]);
    assert_eq!((a[A_OFF_MS], a[A_TX_LEVEL]), (0.0, 0x3F as f64));
    assert!(d(A_TX_MODE_MS) >= d(A_TX_MS) && d(A_TX_MS) > 0.0);
    let o = *s.observe();
    let green = d(A_PIN_DRIVEN_MS) / span;
    assert!((green - o[O_PINS]).abs() < 1e-6 && (green - 1.0).abs() < 1e-9, "PA0 driven {green} of the time, drive {}: lit after the join", o[O_PINS]);
    assert_eq!(d(A_PIN_DRIVEN_MS + 3 * 8 + 4), 0.0, "PD4 is not driven");
}

#[test]
fn time_without_supply_counts_apart_and_its_pins_drive_nothing() {
    let Some(mut s) = lilygo() else { return };
    s.run(3000.0).unwrap();
    let a0 = act(&mut s);
    s.power(false).unwrap();
    s.run(2000.0).unwrap();
    let a1 = act(&mut s);
    assert!((a1[A_OFF_MS] - 2000.0).abs() < METER_STEP_MS, "{}", a1[A_OFF_MS]);
    assert!((powered_ms(&a1) - powered_ms(&a0)).abs() < METER_STEP_MS);
    assert!(a1[A_PIN_DRIVEN_MS..].iter().zip(&a0[A_PIN_DRIVEN_MS..]).all(|(b, a)| b == a));
    s.power(true).unwrap();
    s.run(1000.0).unwrap();
    let a2 = act(&mut s);
    assert_eq!(a2[A_OFF_MS], a1[A_OFF_MS]);
    assert!((a2[A_T] - a2[A_OFF_MS] - powered_ms(&a2)).abs() < 2.0, "{:?}", &a2[..A_PIN_DRIVEN_MS]);
}

#[test]
fn the_sleeper_image_suspends_with_its_32k_clock_running_and_listens_ten_ms_in_ten_seconds() {
    let img = sleeper_image(SLEEPER_PERIOD_32K, SLEEPER_WINDOW_TICKS);
    let mut s = Sim::new(&img, Options { shift: Some(0), ..Options::default() }).unwrap();
    s.run(60_000.0).unwrap();
    let a = act(&mut s);
    let suspend = Sleep::Suspend as usize;
    assert!(a[A_SLEPT + 2 * suspend + 1] / a[A_T] > 0.99, "{:?}", &a[..A_PIN_DRIVEN_MS]);
    assert_eq!(a[A_SLEPT + 2 * suspend], 0.0);
    assert!(a[A_RX_ON_MS] > 50.0 && a[A_RX_ON_MS] < 80.0, "{}", a[A_RX_ON_MS]);
    assert!(a[A_PIN_DRIVEN_MS..].iter().all(|ms| *ms == 0.0));
}

#[test]
fn the_sleeper_fixture_of_the_node_tests_is_the_sleeper_image() {
    let want = sleeper_image(SLEEPER_PERIOD_32K, SLEEPER_WINDOW_TICKS);
    let path = fixture_path();
    if std::env::var_os("WEBEMU_WRITE_FIXTURES").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &want).unwrap();
    }
    let have = std::fs::read(&path).unwrap_or_default();
    assert!(have == want, "{} is stale: WEBEMU_WRITE_FIXTURES=1 cargo test --manifest-path emulator/rs/web/Cargo.toml --test activity", path.display());
}
