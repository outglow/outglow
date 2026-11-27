use tc32emu::{Machine, PinFunction, Sleep};
use zbnode::NodeActivity;

use crate::layout::*;

pub const METER_STEP_MS: f64 = 10.0;

pub struct Meter {
    off_ms: f64,
    off_since: Option<f64>,
    at: f64,
    drive: [f64; ACT_PINS],
    driven_ms: [f64; ACT_PINS],
}

fn driven(m: &mut Machine, port: usize, pin: usize) -> f64 {
    match m.pin_function(port, pin) {
        PinFunction::Gpio { output: true } | PinFunction::Pwm(_) => m.pin_drive(port, pin),
        PinFunction::Gpio { output: false } | PinFunction::Other(_) => 0.0,
    }
}

pub fn tx_level(regs: &[u8]) -> u8 {
    let vant = (regs[0x1225] & 0x40) << 1;
    vant | (regs[0x1227] & 0x1F) << 1 | regs[0x1226] >> 7
}

impl Meter {
    pub fn new(now: f64) -> Meter {
        Meter { off_ms: 0.0, off_since: None, at: now, drive: [0.0; ACT_PINS], driven_ms: [0.0; ACT_PINS] }
    }

    pub fn next(&self) -> f64 {
        self.at + METER_STEP_MS
    }

    pub fn integrate(&mut self, now: f64) {
        let dt = now - self.at;
        for (ms, d) in self.driven_ms.iter_mut().zip(self.drive) {
            *ms += d * dt;
        }
        self.at = now;
    }

    pub fn resample(&mut self, m: &mut Machine, powered: bool) {
        for (i, d) in self.drive.iter_mut().enumerate() {
            *d = if powered { driven(m, i / 8, i % 8) } else { 0.0 };
        }
    }

    pub fn power(&mut self, on: bool, now: f64) {
        match (on, self.off_since) {
            (true, Some(since)) => {
                self.off_ms += now - since;
                self.off_since = None;
            }
            (false, None) => self.off_since = Some(now),
            (true, None) | (false, Some(_)) => {}
        }
    }

    pub fn read(&self, now: f64, a: &NodeActivity, m: &Machine, out: &mut [f64; ACT_LEN]) {
        out.fill(0.0);
        out[A_T] = now;
        out[A_OFF_MS] = self.off_ms + self.off_since.map_or(0.0, |since| now - since);
        out[A_AWAKE_MS] = a.chip.awake_ms;
        out[A_STALL_MS] = a.chip.stall_ms;
        for (i, sleep) in Sleep::ALL.iter().enumerate() {
            let s = a.chip.slept_in(*sleep);
            out[A_SLEPT + 2 * i] = s.pad_ms;
            out[A_SLEPT + 2 * i + 1] = s.k32_ms;
        }
        out[A_RX_ON_MS] = a.radio.rx_on_ms;
        out[A_TX_MODE_MS] = a.radio.tx_mode_ms;
        out[A_TX_MS] = a.radio.tx_ms;
        out[A_FLASH_PROGRAM_MS] = a.chip.flash.program_us as f64 / 1000.0;
        out[A_FLASH_ERASE_MS] = a.chip.flash.erase_us as f64 / 1000.0;
        out[A_TX_LEVEL] = f64::from(tx_level(&m.regs));
        let pending = now - self.at;
        for (i, (ms, d)) in self.driven_ms.iter().zip(self.drive).enumerate() {
            out[A_PIN_DRIVEN_MS + i] = ms + d * pending;
        }
    }
}
