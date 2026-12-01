use std::path::PathBuf;

use bulb_core::colour::hs_duties;
use bulb_core::curve::duty;
use bulb_core::light::{split_duty, warm_dead_band};
use webemu::*;

const BOARD: &str = "EGLO_ZM_RGB_TW-4.60";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn sim() -> Option<Sim> {
    let dir = std::env::var_os("WEBEMU_COLOUR_DIR").map(PathBuf::from).unwrap_or_else(|| root().join("target/tc32-eglo_zm_rgb_tw-4.60"));
    let (Ok(bin), Ok(elf)) = (std::fs::read(dir.join("bulb-tc32.bin")), std::fs::read(dir.join("bulb-tc32.elf"))) else {
        eprintln!("skipped: no {BOARD} image in {}, cargo xtask build --board {BOARD}", dir.display());
        return None;
    };
    let mut s = Sim::new(&bin, Options { shift: elf_shift(&elf), idle: elf_idle(&elf), ..Options::default() }).unwrap();
    while s.now() < 10_000.0 && s.joined().is_none() {
        s.run(50.0).unwrap();
    }
    assert!(s.joined().is_some(), "not joined: {}", s.summary());
    Some(s)
}

fn channels() -> Vec<(String, usize)> {
    let ts = std::fs::read_to_string(root().join("site/src/emulator/boards.gen.ts")).unwrap();
    let line = ts.lines().find(|l| l.contains(&format!("name: \"{BOARD}\""))).unwrap();
    line.split("{ role: \"").skip(1).map(|c| {
        let role = c.split('"').next().unwrap().to_string();
        let pwm = c.split("pwm: ").nth(1).unwrap().split(',').next().unwrap().parse().unwrap();
        (role, pwm)
    }).collect()
}

struct Pwm {
    max: f64,
    cmp: Vec<(String, f64)>,
}

fn read(s: &mut Sim) -> Pwm {
    let mut p = [0.0; PINS_LEN];
    s.pins(&mut p);
    let field = |ch: usize, f: usize| p[PINS_PWM_AT + ch * PWM_STRIDE + PWM[f].index];
    let cmp = channels().into_iter().map(|(role, ch)| (role, field(ch, 3))).collect();
    Pwm { max: field(channels()[0].1, 2), cmp }
}

fn of(p: &Pwm, role: &str) -> u16 {
    p.cmp.iter().find(|c| c.0 == role).unwrap().1 as u16
}

fn send(s: &mut Sim, cluster: u16, cmd: u8, payload: &[u8]) {
    assert!(s.zcl(cluster, cmd, payload));
    s.run(1500.0).unwrap();
}

#[test]
fn hue_and_saturation_light_the_colour_channels_as_bulb_core_computes() {
    let Some(mut s) = sim() else { return };
    assert_eq!(channels().iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["warm", "cold", "r", "g", "b"]);
    send(&mut s, 0x0006, 0x01, &[]);
    send(&mut s, 0x0008, 0x04, &[254, 0, 0]);
    for (hue, sat, level) in [(0u8, 254u8, 254u8), (85, 254, 254), (170, 254, 254), (42, 200, 254), (213, 120, 128), (0, 254, 40), (197, 254, 254), (226, 150, 254)] {
        send(&mut s, 0x0008, 0x04, &[level, 0, 0]);
        send(&mut s, 0x0300, 0x06, &[hue, sat, 0, 0]);
        let p = read(&mut s);
        let want = hs_duties(hue, sat, level, p.max as u16);
        let have = [of(&p, "r"), of(&p, "g"), of(&p, "b")];
        assert_eq!(have, want, "hue {hue}, saturation {sat}, level {level}");
        if (hue, sat, level) == (197, 254, 254) {
            assert_eq!(want, [17763, 0, 48000], "as test-browser/emulator.mjs expects the purple swatch");
        }
        assert_eq!((of(&p, "warm"), of(&p, "cold")), (0, 0), "the whites are off in colour");
    }
}

#[test]
fn a_colour_temperature_lights_the_whites_as_bulb_core_computes() {
    let Some(mut s) = sim() else { return };
    send(&mut s, 0x0006, 0x01, &[]);
    send(&mut s, 0x0008, 0x04, &[254, 0, 0]);
    for mireds in [153u16, 250, 370] {
        let [lo, hi] = mireds.to_le_bytes();
        send(&mut s, 0x0300, 0x0a, &[lo, hi, 0, 0]);
        let p = read(&mut s);
        let max = p.max as u16;
        let total = duty(254, max, true);
        let warm = warm_dead_band(split_duty(total, mireds, (153, 370)).0, max).min(total);
        assert_eq!((of(&p, "warm"), of(&p, "cold")), (warm, total - warm), "{mireds} mireds");
        assert_eq!([of(&p, "r"), of(&p, "g"), of(&p, "b")], [0; 3], "the colour is off in white");
    }
}

fn zcl_records(s: &mut Sim) -> Vec<Vec<u8>> {
    let mut buf = Vec::new();
    s.take_records(&mut buf);
    let mut out = Vec::new();
    let mut at = BUF_HEAD_LEN;
    while at < buf.len() {
        let len = u16::from_le_bytes([buf[at + 2], buf[at + 3]]) as usize;
        if buf[at] == K_ZCL {
            out.push(buf[at + REC_HEAD_LEN..at + REC_HEAD_LEN + len].to_vec());
        }
        at += REC_HEAD_LEN + len;
    }
    out
}

#[test]
fn read_attributes_and_group_commands_go_out_and_the_replies_come_back_as_records_once() {
    let Some(mut s) = sim() else { return };
    let (short, _) = s.joined().unwrap();
    send(&mut s, 0x0300, 0x0a, &[250, 0, 0, 0]);
    zcl_records(&mut s);
    assert!(s.zcl_to(To::Endpoint(1), 0x0300, 0x00, &[0x07, 0x00], None, true).is_some());
    s.run(1500.0).unwrap();
    let recs = zcl_records(&mut s);
    let rsp: Vec<&Vec<u8>> = recs.iter().filter(|r| u16::from_le_bytes([r[4], r[5]]) == 0x0300 && r[10] == 0x01).collect();
    assert_eq!(rsp.len(), 1, "one Read Attributes Response: {recs:02x?}");
    let r = rsp[0];
    assert_eq!(u16::from_le_bytes([r[0], r[1]]), short);
    assert_eq!((r[2], u16::from_le_bytes([r[6], r[7]]), r[8] & 0x03), (1, 0x0104, 0), "endpoint 1, HA, a general command");
    assert_eq!(&r[ZCL_LEN..], &[0x07, 0x00, 0x00, 0x21, 250, 0], "ColorTemperatureMireds, SUCCESS, uint16, 250");
    assert!(s.zdo(0x0005, &short.to_le_bytes()).is_some());
    s.run(1000.0).unwrap();
    let recs = zcl_records(&mut s);
    let ep = recs.iter().find(|r| u16::from_le_bytes([r[6], r[7]]) == 0 && u16::from_le_bytes([r[4], r[5]]) == 0x8005).expect("Active_EP_rsp");
    assert_eq!(ep[ZCL_LEN + 1], 0, "SUCCESS");
    send(&mut s, 0x0006, 0x00, &[]);
    assert!(s.zcl_to(To::Group(0x0777), 0x0006, 0x01, &[], None, false).is_some());
    s.run(1000.0).unwrap();
    assert_eq!(read(&mut s).cmp.iter().map(|c| c.1).sum::<f64>(), 0.0, "On to a group the bulb is not in");
    assert!(s.zcl_to(To::Endpoint(1), 0x0004, 0x00, &[0x77, 0x07, 0], None, false).is_some());
    s.run(1000.0).unwrap();
    assert!(s.zcl_to(To::Group(0x0777), 0x0006, 0x01, &[], None, false).is_some());
    s.run(1000.0).unwrap();
    assert!(read(&mut s).cmp.iter().map(|c| c.1).sum::<f64>() > 0.0, "On to its group");
}
