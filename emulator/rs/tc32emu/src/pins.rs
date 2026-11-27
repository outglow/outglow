use crate::machine::le16;
use crate::Machine;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PwmPin {
    pub port: usize,
    pub pin: usize,
    pub mux: u8,
    pub channel: usize,
    pub inverted: bool,
}

pub const PWM_PINS: [PwmPin; 9] = [
    PwmPin { port: 0, pin: 0, mux: 1, channel: 0, inverted: true },
    PwmPin { port: 2, pin: 1, mux: 2, channel: 0, inverted: false },
    PwmPin { port: 2, pin: 2, mux: 0, channel: 0, inverted: false },
    PwmPin { port: 2, pin: 3, mux: 0, channel: 1, inverted: false },
    PwmPin { port: 2, pin: 4, mux: 0, channel: 2, inverted: false },
    PwmPin { port: 3, pin: 2, mux: 2, channel: 3, inverted: false },
    PwmPin { port: 1, pin: 1, mux: 0, channel: 4, inverted: false },
    PwmPin { port: 1, pin: 4, mux: 1, channel: 4, inverted: false },
    PwmPin { port: 1, pin: 5, mux: 1, channel: 5, inverted: false },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PwmState {
    pub enabled: bool,
    pub inverted: bool,
    pub max: u16,
    pub cmp: u16,
    pub div: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PinFunction {
    Gpio { output: bool },
    Pwm(PwmPin),
    Other(u8),
}

impl Machine {
    pub fn pin_mux(&self, port: usize, pin: usize) -> u8 {
        (self.regs[0x5A8 + 2 * port + (pin >> 2)] >> (2 * (pin & 3))) & 3
    }

    pub fn pin_function(&self, port: usize, pin: usize) -> PinFunction {
        let b = 0x580 + 8 * port;
        if self.regs[b + 6] >> pin & 1 != 0 {
            return PinFunction::Gpio { output: self.regs[b + 2] >> pin & 1 == 0 };
        }
        let mux = self.pin_mux(port, pin);
        PWM_PINS
            .iter()
            .find(|p| p.port == port && p.pin == pin && p.mux == mux)
            .map_or(PinFunction::Other(mux), |p| PinFunction::Pwm(*p))
    }

    pub fn pin_output_level(&self, port: usize, pin: usize) -> bool {
        self.regs[0x583 + 8 * port] >> pin & 1 != 0
    }

    pub fn pin_pull(&self, port: usize, pin: usize) -> u8 {
        let pulls = self.analog[0x0E + 2 * port] as u16 | (self.analog[0x0F + 2 * port] as u16) << 8;
        (pulls >> (2 * pin) & 3) as u8
    }

    pub fn pwm_state(&self, ch: usize) -> PwmState {
        PwmState {
            enabled: self.pwm_enabled(ch),
            inverted: self.regs[0x784] & (1 << ch) != 0,
            max: le16(&self.regs, 0x796 + 4 * ch),
            cmp: le16(&self.regs, 0x794 + 4 * ch),
            div: self.regs[0x782],
        }
    }

    pub fn pwm_duty(&self, ch: usize) -> f64 {
        let cmp = le16(&self.regs, 0x794 + 4 * ch) as f64;
        let max = le16(&self.regs, 0x796 + 4 * ch) as f64;
        if !self.pwm_enabled(ch) || max == 0.0 {
            return 0.0;
        }
        let d = (cmp / max).min(1.0);
        if self.regs[0x784] & (1 << ch) != 0 {
            1.0 - d
        } else {
            d
        }
    }

    pub fn pin_drive(&mut self, port: usize, pin: usize) -> f64 {
        match self.pin_function(port, pin) {
            PinFunction::Gpio { .. } => (self.pad_levels(port).0 >> pin & 1) as f64,
            PinFunction::Pwm(p) if p.inverted => 1.0 - self.pwm_duty(p.channel),
            PinFunction::Pwm(p) => self.pwm_duty(p.channel),
            PinFunction::Other(_) => 0.0,
        }
    }
}
