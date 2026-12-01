use std::path::PathBuf;

use webemu::{elf_idle, elf_shift, Options, Sim, OBS_LEN, OBS_PINS, O_DUTY, O_DUT_FRAMES, O_JOINED, O_RESETS, O_SHORT};

const FRAME_MS: f64 = 1000.0 / 60.0;

fn image() -> (Vec<u8>, Vec<u8>) {
    let dir = std::env::var_os("WEBEMU_IMAGE_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/tc32"));
    let read = |name: &str| {
        let p = dir.join(name);
        std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e} (`cargo xtask build` builds it)", p.display()))
    };
    (read("bulb-tc32.bin"), read("bulb-tc32.elf"))
}

fn options(elf: &[u8]) -> Options {
    Options { shift: elf_shift(elf), idle: elf_idle(elf), ..Options::default() }
}

fn frames(s: &mut Sim, max_ms: f64, until: impl Fn(&Sim) -> bool) {
    let end = s.now() + max_ms;
    while s.now() < end && !until(s) {
        s.run(FRAME_MS).unwrap();
        s.observe();
    }
}

fn duty0(s: &mut Sim) -> f64 {
    s.observe()[O_DUTY]
}

#[test]
fn the_elf_names_the_link_offset_and_the_idle_loop() {
    let (img, elf) = image();
    assert!(elf_shift(&elf).is_some());
    let (at, size) = elf_idle(&elf).unwrap();
    assert!(size > 0 && at > 0);
    assert!(Sim::new(&img, options(&elf)).is_ok());
}

#[test]
fn alone_the_bulb_boots_and_scans_for_a_network() {
    let (img, elf) = image();
    let mut s = Sim::new(&img, options(&elf)).unwrap();
    s.set_coordinator(false);
    frames(&mut s, 3000.0, |_| false);
    let o = *s.observe();
    assert!(s.now() >= 3000.0);
    assert_eq!(o[O_RESETS], 0.0);
    assert!(o[O_DUT_FRAMES] > 0.0, "{}", s.summary());
    assert_eq!(o[O_JOINED], 0.0);
    assert_eq!(o[O_SHORT], -1.0);
    assert!(s.joined().is_none() && !s.zcl(0x0006, 0x00, &[]));
    let log = s.take_log();
    assert!(log.starts_with("image "), "{log}");
    assert!(log.lines().count() > 1);
    assert!(s.take_log().is_empty());
}

#[test]
fn the_bulb_joins_the_coordinator_and_follows_on_off_and_level() {
    let (img, elf) = image();
    let mut s = Sim::new(&img, options(&elf)).unwrap();
    frames(&mut s, 60_000.0, |s| s.joined().is_some());
    let (short, _) = s.joined().unwrap_or_else(|| panic!("not joined: {}", s.summary()));
    let o = *s.observe();
    assert_eq!(o[O_JOINED], 1.0);
    assert_eq!(o[O_SHORT], f64::from(short));
    frames(&mut s, 2000.0, |_| false);
    assert!(s.zcl(0x0006, 0x00, &[]));
    frames(&mut s, 1000.0, |_| false);
    assert_eq!(duty0(&mut s), 0.0, "{}", s.summary());
    assert!(s.zcl(0x0006, 0x01, &[]));
    frames(&mut s, 1000.0, |_| false);
    let on = duty0(&mut s);
    assert!(on > 0.5, "{on}");
    assert!(s.zcl(0x0008, 0x04, &[64, 0, 0]));
    frames(&mut s, 1000.0, |_| false);
    let dim = duty0(&mut s);
    assert!(dim > 0.0 && dim < on, "{dim} {on}");
    let pins = s.observe()[OBS_LEN - OBS_PINS..].to_vec();
    assert!(pins.iter().all(|p| (0.0..=1.0).contains(p)));
    assert!(s.take_log().contains(&format!("joined as {short:#06x}")));
}
