use crate::reg::{self, analog_modify, analog_read, analog_write};
use crate::sleep::Pin;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sense {
    pub pin: Pin,
    pub input: u8,
}

impl Sense {
    pub const fn new(pin: Pin) -> Sense {
        let input = match (pin.port, pin.bit) {
            (PORT_B, bit @ 0..=7) => bit + 1,
            (PORT_C, 4) => 9,
            (PORT_C, 5) => 10,
            _ => panic!("the pin is no input of the ADC"),
        };
        Sense { pin, input }
    }

    const fn mask(self) -> u8 {
        1 << self.pin.bit
    }

    const fn input_enable(self) -> u8 {
        PB_IE + 3 * (self.pin.port - PORT_B)
    }
}

const PORT_B: u8 = 1;
const PORT_C: u8 = 2;
const PB_IE: u8 = 0xbd;
const GPIO_OEN: usize = 2;
const GPIO_OUT: usize = 3;
const GPIO_FUNC: usize = 6;

const RESET1: usize = 0x61;
const RESET1_ADC: u8 = 0x20;
const DFIFO_MODE: usize = 0xb10;
const DFIFO2_IN: u8 = 0x04;

const CLK_SETTING: u8 = 0x82;
const CLK_24M_TO_SAR: u8 = 0x40;
const VREF: u8 = 0xe7;
const AIN_MISC: u8 = 0xe8;
const RES_MISC: u8 = 0xec;
const TSAMPLE_MISC: u8 = 0xee;
const R_MAX_MC: u8 = 0xef;
const R_MAX_C: u8 = 0xf0;
const R_MAX_S: u8 = 0xf1;
const CHN_EN: u8 = 0xf2;
const HOLD: u8 = 0xf3;
const SAMPLE_CLK: u8 = 0xf4;
const DATA_L: u8 = 0xf7;
const DATA_H: u8 = 0xf8;
const VBAT_DIV: u8 = 0xf9;
const AIN_SCALE: u8 = 0xfa;
const PGA_CTRL: u8 = 0xfc;

pub const GROUND: u8 = 0x0f;
pub const CLK_DIV_4M: u8 = 5;
pub const CAPTURE_STATES: u8 = 240;
pub const SET_STATES: u8 = 10;
pub const MISC_ONLY: u8 = 0x04 | 2 << 4;
pub const DIVIDER_OFF: u8 = 0x0c;
pub const PRE_SCALE_ON: u8 = 0x10;
pub const DIFFERENTIAL_14_BIT: u8 = 0x40 | 0x03;
pub const VREF_1P2: u8 = 0x2a;
pub const SCALE_1_8_TRIMS: u8 = 0xfd;
pub const SIX_CYCLES: u8 = 0x01;
pub const OFF: u8 = 0xe5;
pub const ON: u8 = 0xc5;
pub const HOLD_DATA: u8 = 0x01;

pub const SAMPLES: usize = 8;
pub const SAMPLE_GAP_US: u32 = 25;
pub const PRE_SCALE: u32 = 8;
pub const VREF_MV: u32 = 1_175;
pub const NEGATIVE: u16 = 0x2000;
pub const CODE: u16 = 0x1fff;

#[inline(never)]
pub fn millivolts(sense: Sense) -> Option<u16> {
    set_up(sense);
    analog_write(PGA_CTRL, ON);
    let mut codes = [0u16; SAMPLES];
    codes.iter_mut().for_each(|c| {
        reg::delay_us(SAMPLE_GAP_US);
        *c = sample();
    });
    analog_write(PGA_CTRL, OFF);
    release(sense);
    convert(codes)
}

fn set_up(sense: Sense) {
    analog_write(PGA_CTRL, OFF);
    reg::write8(RESET1, RESET1_ADC);
    reg::write8(RESET1, 0x00);
    analog_modify(CLK_SETTING, 0xff, CLK_24M_TO_SAR);
    analog_write(SAMPLE_CLK, CLK_DIV_4M);
    reg::clear8(DFIFO_MODE, DFIFO2_IN);
    analog_write(R_MAX_MC, CAPTURE_STATES);
    analog_write(R_MAX_C, 0);
    analog_write(R_MAX_S, SET_STATES);
    analog_write(CHN_EN, MISC_ONLY);
    analog_modify(VBAT_DIV, !DIVIDER_OFF, 0);
    drive_high(sense);
    analog_write(AIN_MISC, sense.input << 4 | GROUND);
    analog_modify(RES_MISC, !DIFFERENTIAL_14_BIT, DIFFERENTIAL_14_BIT);
    analog_write(VREF, VREF_1P2);
    analog_write(TSAMPLE_MISC, SIX_CYCLES);
    analog_write(AIN_SCALE, SCALE_1_8_TRIMS);
    analog_modify(VBAT_DIV, 0xff, PRE_SCALE_ON);
}

fn drive_high(sense: Sense) {
    let gpio = reg::gpio(sense.pin.port);
    reg::set8(gpio + GPIO_FUNC, sense.mask());
    analog_modify(sense.input_enable(), !sense.mask(), 0);
    reg::set8(gpio + GPIO_OUT, sense.mask());
    reg::clear8(gpio + GPIO_OEN, sense.mask());
}

fn release(sense: Sense) {
    let gpio = reg::gpio(sense.pin.port);
    reg::set8(gpio + GPIO_OEN, sense.mask());
    reg::clear8(gpio + GPIO_OUT, sense.mask());
}

fn sample() -> u16 {
    analog_modify(HOLD, 0xff, HOLD_DATA);
    let code = u16::from_le_bytes([analog_read(DATA_L), analog_read(DATA_H)]);
    analog_modify(HOLD, !HOLD_DATA, 0);
    match code & NEGATIVE {
        0 => code & CODE,
        _ => 0,
    }
}

pub fn convert(mut codes: [u16; SAMPLES]) -> Option<u16> {
    codes.sort_unstable();
    let middle = codes[SAMPLES / 4..SAMPLES - SAMPLES / 4].iter().map(|&c| c as u32).sum::<u32>() / (SAMPLES as u32 / 2);
    (middle != 0).then(|| ((middle * PRE_SCALE * VREF_MV) >> 13) as u16)
}

#[cfg(test)]
#[path = "tests/adc.rs"]
mod tests;
