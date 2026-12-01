use std::collections::{BTreeSet, HashMap};

use super::{digest_u32, rbg_machine};
use super::chips::{analog_read, analog_write, machine_of};
use crate::{Chip, Machine, ADC_VBAT_CODE, SRAM_BASE, VDD_MV, VREF_1P2_MV};

fn adc_digests() -> HashMap<&'static str, &'static str> {
    [
        ("noise:0", "f39668f34e48954261e54f075e63acdd58c586ad3614b641fb3ebea7258247b8"),
        ("noise:0x0705", "49ddb0545586e3801bb99555ddd93e03df8f3787a57a03902297b4e16255610e"),
        ("off:0", "07b257c68af081ace0683be5705c4a6aa8334c38652412184434348c22c37f64"),
        ("stuck:0", "78459bb79475b8bdad8f407c1c9b428aa63b3f2a812470e31f90200d295ecf26"),
        ("biased:0", "4062d5b703c991556d2663c3efa46fa12b3d0e2a454759c779bd2a26ccf8c654"),
        ("ramp:4", "29dd47c52318dd68f273e99af8290af437f88e55947b8553bdc4ca65d225dfbd"),
        ("two:3", "3a3bed0fd0e3e7174d2a8dcfa515c4e295dff4d5c97a60e91e8413e1b17bceee"),
        ("attacker:4660", "ba3c7835e44eb5e04df37807ab3a4179f4e38c7152ae448448d081e7f0c43a74"),
        ("level:0x800", "32628d239eccabaa2186c444bcdbf4a4da58816be3767565321202fcfb58c772"),
    ]
    .into_iter()
    .collect()
}

const ADC_BUF: u32 = 0x848000;
const ADC_SLOTS: i64 = 8;
const ADC_PERIOD: i64 = 500;

fn adc_machine(mode: i64, param: u32) -> Machine {
    let mut m = rbg_machine();
    if mode >= 0 {
        m.reg_write(0xFFE8, 4, mode as u32 | param << 8).unwrap();
    }
    m
}

fn adc_slot(m: &Machine, i: i64) -> u32 {
    let o = (ADC_BUF - SRAM_BASE) as usize + 4 * i as usize;
    u32::from_le_bytes(m.sram[o..o + 4].try_into().unwrap())
}

fn adc_clear(m: &mut Machine) {
    let o = (ADC_BUF - SRAM_BASE) as usize;
    for i in 0..4 * ADC_SLOTS as usize {
        m.sram[o + i] = 0;
    }
}

fn adc_update(m: &mut Machine) {
    m.update_time().unwrap();
}

fn adc_start(m: &mut Machine, vbat: bool) {
    m.analog[0xEB] = if vbat { 0xFF } else { 0x4F };
    m.analog[0xEF] = 0xF0;
    m.analog[0xF1] = 0x0A;
    m.analog[0xFC] = 0x00;
    adc_clear(m);
    m.regs[0xB08] = (ADC_BUF & 0xFF) as u8;
    m.regs[0xB09] = ((ADC_BUF >> 8) & 0xFF) as u8;
    m.regs[0xB0A] = 1;
    m.regs[0xB10] |= 0x04;
    adc_update(m);
}

fn adc_codes(m: &mut Machine, n: usize) -> Vec<u32> {
    let mut out = vec![0; n];
    for x in out.iter_mut() {
        m.cycles += ADC_PERIOD;
        adc_update(m);
        *x = adc_slot(m, (m.adc_done - 1) % ADC_SLOTS);
    }
    out
}

#[test]
fn adc_timing() {
    let code = ADC_VBAT_CODE as u32;
    let mut m = adc_machine(-1, 0);
    adc_start(&mut m, false);
    for i in 0..ADC_SLOTS {
        assert_eq!(adc_slot(&m, i), m.adc_code, "pin input: slot {}", i);
    }
    let mut m = adc_machine(1, 0);
    adc_start(&mut m, true);
    assert_eq!(adc_slot(&m, 0), 0, "VBAT: a conversion at once");
    m.cycles += ADC_PERIOD - 1;
    adc_update(&mut m);
    assert_eq!(adc_slot(&m, 0), 0, "VBAT: a conversion before the first period");
    m.cycles += 1;
    adc_update(&mut m);
    assert!(adc_slot(&m, 0) == code && adc_slot(&m, 1) == 0, "VBAT: the first conversion");
    adc_clear(&mut m);
    m.cycles += ADC_PERIOD * (ADC_SLOTS + 2);
    adc_update(&mut m);
    assert_eq!(m.adc_done, ADC_SLOTS + 3, "VBAT: conversions after 11 periods");
    for i in 0..ADC_SLOTS {
        assert_eq!(adc_slot(&m, i), code, "VBAT: the ring did not go round (slot {})", i);
    }
    m.cycles += ADC_PERIOD * 1000;
    adc_update(&mut m);
    assert_eq!(m.adc_done, ADC_SLOTS + 1003, "VBAT: after a jump of 1000 periods");
    m.regs[0xB10] &= !0x04;
    adc_update(&mut m);
    assert!(!m.adc_on, "VBAT: the DMA off does not end the run");
    adc_clear(&mut m);
    m.regs[0xB10] |= 0x04;
    adc_update(&mut m);
    m.cycles += ADC_PERIOD;
    adc_update(&mut m);
    assert!(adc_slot(&m, 0) == code && adc_slot(&m, 1) == 0, "VBAT: enabled again");
    let mut m = adc_machine(1, 0);
    adc_start(&mut m, true);
    m.analog[0xFC] = 0x20;
    m.cycles += ADC_PERIOD * 4;
    adc_update(&mut m);
    assert_eq!(adc_slot(&m, 0), 0, "VBAT: a conversion while powered down");
    let mut m = adc_machine(7, 0);
    adc_start(&mut m, true);
    m.cycles += ADC_PERIOD * 4;
    adc_update(&mut m);
    assert_eq!(adc_slot(&m, 0), 0, "never: a conversion arrived");
    let mut m = adc_machine(1, 0);
    m.set_cpu_hz(48_000_000);
    adc_start(&mut m, true);
    m.cycles += 2 * ADC_PERIOD - 1;
    adc_update(&mut m);
    assert_eq!(adc_slot(&m, 0), 0, "VBAT at 48 MHz: a conversion before 1000 cycles");
    m.cycles += 1;
    adc_update(&mut m);
    assert_eq!(adc_slot(&m, 0), code, "VBAT at 48 MHz: no conversion after 1000 cycles");
}

fn adc_stats(cs: &[u32]) -> (f64, f64) {
    let mut mean = 0.0;
    for &c in cs {
        mean += c as f64;
    }
    mean /= cs.len() as f64;
    let mut sd = 0.0;
    for &c in cs {
        sd += (c as f64 - mean) * (c as f64 - mean);
    }
    (mean, (sd / cs.len() as f64).sqrt())
}

#[test]
fn adc_modes() {
    let code = ADC_VBAT_CODE as u32;
    let digests = adc_digests();
    for (name, mode, param) in [
        ("noise:0", 0i64, 0u32),
        ("noise:0x0705", 0, 0x0705),
        ("off:0", 1, 0),
        ("stuck:0", 2, 0),
        ("biased:0", 3, 0),
        ("ramp:4", 4, 4),
        ("two:3", 5, 3),
        ("attacker:4660", 6, 4660),
        ("level:0x800", 8, 0x800),
    ] {
        let mut m = adc_machine(mode, param);
        adc_start(&mut m, true);
        let cs = adc_codes(&mut m, 64);
        assert_eq!(digest_u32(&cs), digests[name], "{}: digest", name);
        let mut more = cs.clone();
        more.extend(adc_codes(&mut m, 4096 - 64));
        let (mean, sd) = adc_stats(&more);
        match name {
            "noise:0" => assert!((sd - 2.0).abs() < 0.1 && (mean - code as f64).abs() < 0.15, "noise 2.0 LSB"),
            "noise:0x0705" => assert!(sd > 0.45 && sd < 0.65, "noise 0.5 LSB: {}", sd),
            "level:0x800" => assert!((sd - 2.0).abs() < 0.1 && (mean - 0x800 as f64).abs() < 0.15, "level"),
            "off:0" | "stuck:0" => {
                let want = if mode == 2 { 0x1555 } else { code };
                assert!(more.iter().all(|&v| v == want), "{}", name);
            }
            "biased:0" => {
                let same = more.iter().filter(|&&v| v == code).count();
                let f = same as f64 / more.len() as f64;
                assert!(f > 0.93 && f < 0.99, "biased: {}", f);
            }
            "ramp:4" => {
                for i in 1..2048 {
                    let d = more[i] as i64 - more[i - 1] as i64;
                    assert!(d == 0 || d == 1, "ramp: {} after {}", more[i], more[i - 1]);
                }
                let mut m2 = adc_machine(4, 1);
                adc_start(&mut m2, true);
                let wrap = adc_codes(&mut m2, 0x1FFF - code as usize + 2);
                assert!(wrap[wrap.len() - 2] == 0x1FFF && wrap[wrap.len() - 1] == 1, "ramp at the wrap");
            }
            "two:3" => assert!(more.iter().all(|&v| v == code || v == code + 3), "two"),
            "attacker:4660" => {
                let seen: BTreeSet<u32> = cs.iter().copied().collect();
                assert!(more.iter().all(|&v| v >= code - 32 && v <= code + 31), "attacker range");
                assert!(seen.len() > 30, "attacker: {} codes", seen.len());
            }
            _ => {}
        }
        m.reg_write(0xFFE8, 4, mode as u32 | param << 8).unwrap();
        m.regs[0xB10] &= !0x04;
        adc_update(&mut m);
        adc_start(&mut m, true);
        let again = adc_codes(&mut m, 64);
        assert_eq!(again, cs, "{}: setting it again does not start its sequence afresh", name);
    }
    assert!(adc_machine(-1, 0).reg_write(0xFFE8, 4, 9).is_err(), "an unknown mode is not refused");
}

fn polled(m: &mut Machine) -> u32 {
    let lo = analog_read(m, 0xF7) as u32;
    let hi = analog_read(m, 0xF8) as u32;
    assert_eq!(hi & 0x80, 0x80, "the valid bit of 0xf8");
    (hi & 0x7F) << 8 | lo
}

fn gpio_measuring(m: &mut Machine, port: usize, pin: usize) {
    let b = 0x580 + 8 * port;
    m.regs[b + 6] |= 1 << pin;
    m.regs[b + 3] |= 1 << pin;
    m.regs[b + 2] &= !(1 << pin);
}

fn misc_set_up(m: &mut Machine, input: u8, vref: u8, prescale: u8) {
    analog_write(m, 0xE8, input << 4 | 0x0F);
    analog_write(m, 0xE7, vref << 4);
    analog_write(m, 0xFA, prescale << 6 | 0x3D);
    analog_write(m, 0xFC, 0x00);
}

#[test]
fn the_8258_selects_the_misc_input_in_0xe8_and_the_8278_in_0xeb() {
    assert_eq!((Chip::Tlsr8258.adc_misc_input(), Chip::Tlsr8278.adc_misc_input()), (0xE8, 0xEB));
    let mut m = machine_of(Chip::Tlsr8258);
    m.reg_write(0xFFE8, 4, 1).unwrap();
    analog_write(&mut m, 0xEB, 0xFF);
    analog_write(&mut m, 0xE8, 0x4F);
    analog_write(&mut m, 0xFC, 0x00);
    assert_eq!(m.adc_input(), 4);
    assert_eq!(polled(&mut m), m.adc_code, "0xeb is the resolution of the left and right channels on the 8258");
    analog_write(&mut m, 0xE8, 0xFF);
    assert_eq!(polled(&mut m), ADC_VBAT_CODE as u32, "VBAT through 0xe8");
    let mut m = machine_of(Chip::Tlsr8278);
    m.reg_write(0xFFE8, 4, 1).unwrap();
    analog_write(&mut m, 0xE8, 0xFF);
    analog_write(&mut m, 0xEB, 0x4F);
    analog_write(&mut m, 0xFC, 0x00);
    assert_eq!(polled(&mut m), m.adc_code, "the 8278 reads its input from 0xeb");
}

#[test]
fn a_gpio_driven_high_reads_the_supply_through_the_reference_and_the_pre_scaling() {
    let mut m = machine_of(Chip::Tlsr8258);
    misc_set_up(&mut m, 7, 2, 3);
    assert_eq!(polled(&mut m), m.adc_code, "PB6 neither an output nor high");
    gpio_measuring(&mut m, 1, 6);
    let code = polled(&mut m);
    assert_eq!(code, 2876, "3.3 V / 8 against 1175 mV, rounded");
    assert_eq!((code * 8 * VREF_1P2_MV) >> 13, VDD_MV, "the vendor's conversion gives the supply back");
    m.vdd_mv = 2_000;
    assert_eq!(polled(&mut m), 1743);
    misc_set_up(&mut m, 7, 2, 2);
    assert_eq!(polled(&mut m), 3486, "pre-scaling 1/4");
    misc_set_up(&mut m, 7, 0, 3);
    assert_eq!(polled(&mut m), 3413, "the 0.6 V reference");
    misc_set_up(&mut m, 7, 1, 3);
    assert_eq!(polled(&mut m), 2276, "the 0.9 V reference");
    m.vdd_mv = 6_000;
    misc_set_up(&mut m, 7, 2, 0);
    assert_eq!(polled(&mut m), 0x1FFF, "above the reference the code is full scale");
    misc_set_up(&mut m, 7, 3, 3);
    assert_eq!(polled(&mut m), m.adc_code, "a reference of VBAT/N is not modelled");
    m.vdd_mv = 3_000;
    misc_set_up(&mut m, 7, 2, 3);
    m.reg_write(0xFFE4, 4, 1 << 24 | 7 << 16 | 0x0123).unwrap();
    assert_eq!(polled(&mut m), 0x0123, "a code set for the input wins");
    m.reg_write(0xFFE4, 4, 0).unwrap();
    assert_eq!(polled(&mut m), 2614);
    misc_set_up(&mut m, 9, 2, 3);
    assert_eq!(polled(&mut m), m.adc_code, "PC4 is not driven");
    gpio_measuring(&mut m, 2, 4);
    assert_eq!(polled(&mut m), 2614, "PC4 is input 9");
    misc_set_up(&mut m, 10, 2, 3);
    gpio_measuring(&mut m, 2, 5);
    assert_eq!(polled(&mut m), 2614, "PC5 is input 10");
    m.regs[0x58B] &= !(1 << 6);
    misc_set_up(&mut m, 7, 2, 3);
    assert_eq!(polled(&mut m), m.adc_code, "PB6 driven low");
    misc_set_up(&mut m, 0, 2, 3);
    assert_eq!(polled(&mut m), m.adc_code, "no input");
}

#[test]
fn the_dfifo_of_a_gpio_driven_high_holds_the_supply() {
    let mut m = machine_of(Chip::Tlsr8258);
    misc_set_up(&mut m, 2, 2, 3);
    gpio_measuring(&mut m, 1, 1);
    adc_clear(&mut m);
    m.regs[0xB08] = (ADC_BUF & 0xFF) as u8;
    m.regs[0xB09] = ((ADC_BUF >> 8) & 0xFF) as u8;
    m.regs[0xB0A] = 1;
    m.regs[0xB10] |= 0x04;
    adc_update(&mut m);
    assert!((0..ADC_SLOTS).all(|i| adc_slot(&m, i) == 2876), "PB1 at 3.3 V in every slot");
}
