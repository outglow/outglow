use super::*;
use crate::sim::{self, Op};
use std::cell::RefCell;
use std::rc::Rc;

const PB6: Sense = Sense::new(Pin { port: 1, bit: 6 });
const PB: usize = 0x588;
const AT_3V3: u16 = 2_876;

fn feeding(codes: &[u16]) -> Rc<RefCell<Vec<u32>>> {
    let left = Rc::new(RefCell::new(codes.to_vec()));
    let at = Rc::new(RefCell::new(Vec::new()));
    let seen = at.clone();
    sim::with(|c| {
        c.on(move |c, op| {
            if op == Op::W8(reg::ANA_ADDR, DATA_L) {
                let code = left.borrow_mut().remove(0);
                c.set_analog(DATA_L, code as u8);
                c.set_analog(DATA_H, 0x80 | (code >> 8) as u8);
                seen.borrow_mut().push(c.tick);
            }
        })
    });
    at
}

#[test]
fn the_inputs_of_the_adc_are_pb0_to_pb7_pc4_and_pc5() {
    let inputs: Vec<u8> = (0..8).map(|bit| Sense::new(Pin { port: 1, bit }).input).collect();
    assert_eq!(inputs, [1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!((Sense::new(Pin { port: 2, bit: 4 }).input, Sense::new(Pin { port: 2, bit: 5 }).input), (9, 10));
    for pin in [Pin { port: 2, bit: 3 }, Pin { port: 0, bit: 1 }, Pin { port: 3, bit: 7 }, Pin { port: 1, bit: 8 }] {
        assert!(std::panic::catch_unwind(|| Sense::new(pin)).is_err(), "{pin:?}");
    }
    assert_eq!((PB6.input_enable(), Sense::new(Pin { port: 2, bit: 5 }).input_enable()), (0xbd, 0xc0));
}

#[test]
fn eight_codes_are_sorted_and_the_middle_four_averaged_into_millivolts() {
    assert_eq!(convert([AT_3V3; SAMPLES]), Some(3_300));
    assert_eq!(convert([0, 2_870, 2_880, 2_874, 2_878, CODE, 1, 2_876]), Some((((2_870u32 + 2_874 + 2_876 + 2_878) / 4 * 8 * 1_175) >> 13) as u16));
    assert_eq!(convert([2_000, 2_002, 2_004, 2_006, 2_008, 2_010, 2_012, 2_014]), Some(((2_007u32 * 9_400) >> 13) as u16));
    assert_eq!(convert([0; SAMPLES]), None, "no reading");
    assert_eq!(convert([0, 0, 0, 0, 0, 0, 1, 1]), None);
    assert_eq!(convert([0, 0, 0, 0, 0, 4, 4, 4]), Some(1), "one code is 1.15 mV");
    assert_eq!(convert([CODE; SAMPLES]), Some(((CODE as u32 * 9_400) >> 13) as u16), "full scale, 9.4 V before the pre-scaling");
}

#[test]
fn the_supply_is_read_from_a_pin_driven_high_with_the_vendors_set_up_and_everything_is_off_again() {
    let _s = sim::session();
    sim::with(|c| {
        c.set_analog(CLK_SETTING, 0x24);
        c.set_analog(RES_MISC, 0x30);
        c.set_analog(VBAT_DIV, 0x0d);
        c.set_analog(PB_IE, 0xff);
        c.poke8(PB + GPIO_OEN, 0xff);
        c.poke8(DFIFO_MODE, 0x07);
    });
    feeding(&[AT_3V3, 2_870, 2_880, AT_3V3 | NEGATIVE, AT_3V3, 2_878, 2_874, AT_3V3]);
    assert_eq!(millivolts(PB6), Some(3_298), "the middle four 2874, 2876, 2876, 2876 of the eight, the negative one as 0");
    let writes = sim::with(|c| c.analog_writes());
    let set_up = [
        (PGA_CTRL, OFF),
        (CLK_SETTING, 0x64),
        (SAMPLE_CLK, 5),
        (R_MAX_MC, 240),
        (R_MAX_C, 0),
        (R_MAX_S, 10),
        (CHN_EN, 0x24),
        (VBAT_DIV, 0x01),
        (PB_IE, 0xbf),
        (AIN_MISC, 0x7f),
        (RES_MISC, 0x73),
        (VREF, 0x2a),
        (TSAMPLE_MISC, 0x01),
        (AIN_SCALE, 0xfd),
        (VBAT_DIV, 0x11),
        (PGA_CTRL, ON),
    ];
    assert_eq!(writes[..set_up.len()], set_up);
    let held: Vec<(u8, u8)> = writes[set_up.len()..writes.len() - 1].to_vec();
    assert_eq!(held, [(HOLD, 0x01), (HOLD, 0x00)].repeat(SAMPLES), "each pair of data registers read while held");
    assert_eq!(writes.last(), Some(&(PGA_CTRL, OFF)), "the ADC powered down");
    let digital: Vec<Op> = sim::with(|c| c.writes()).into_iter().filter(|o| matches!(o, Op::W8(a, _) if *a == RESET1 || *a == DFIFO_MODE || (PB..PB + 8).contains(a))).collect();
    assert_eq!(digital, [
        Op::W8(RESET1, 0x20),
        Op::W8(RESET1, 0x00),
        Op::W8(DFIFO_MODE, 0x03),
        Op::W8(PB + GPIO_FUNC, 0x40),
        Op::W8(PB + GPIO_OUT, 0x40),
        Op::W8(PB + GPIO_OEN, 0xbf),
        Op::W8(PB + GPIO_OEN, 0xff),
        Op::W8(PB + GPIO_OUT, 0x00),
    ], "the ADC reset, DFIFO2 off, PB6 a GPIO set high before its output is enabled, then an input again and low");
}

#[test]
fn the_samples_are_at_least_two_periods_of_the_96_khz_rate_apart() {
    let _s = sim::session();
    let at = feeding(&[AT_3V3; SAMPLES]);
    let start = sim::with(|c| c.tick);
    millivolts(PB6);
    let at = at.borrow();
    let gaps: Vec<u32> = std::iter::once(start).chain(at.iter().copied()).collect::<Vec<_>>().windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!(gaps.len(), SAMPLES);
    let period_ticks = (CAPTURE_STATES as u32 + SET_STATES as u32) * reg::TICKS_PER_US / 24;
    assert!(gaps.iter().all(|g| *g > SAMPLE_GAP_US * reg::TICKS_PER_US && *g > 2 * period_ticks), "{gaps:?}");
}

#[test]
fn a_reading_of_nothing_but_negative_codes_is_none() {
    let _s = sim::session();
    feeding(&[NEGATIVE | 5; SAMPLES]);
    assert_eq!(millivolts(PB6), None);
}
