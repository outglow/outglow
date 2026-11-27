use crate::activity::WakeSource;
use crate::machine::{le32, Machine, STIMER_HZ};

pub const RETENTION_8K: usize = 0x2000;
pub const RETENTION_16K: usize = 0x4000;
pub const RETENTION_32K: usize = 0x8000;
pub const K32_CAL_CYCLES: u32 = 16;
pub const K32_CAL_TICKS: u32 = (STIMER_HZ * K32_CAL_CYCLES as i64 / 32768) as u32;
pub const TICK_MODE_CAL: u8 = 0x80;
pub const TICK_MODE_32K_WRITE: u8 = 0x0C;
pub const TICK_CTRL_32K_BUSY: u8 = 0x08;
pub const SUSPEND_BASEBAND_DOWN: u8 = 0x01;
pub const RETENTION_FLAG: u8 = 0x7F;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chip {
    Tlsr8258,
    Tlsr8278,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retention {
    pub mode: u8,
    pub keep: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeptOver {
    DeepSleep,
    Retention,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnalogKept {
    pub first: u8,
    pub last: u8,
    pub over: KeptOver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegBlock {
    pub first: usize,
    pub end: usize,
}

const fn kept(first: u8, last: u8, over: KeptOver) -> AnalogKept {
    AnalogKept { first, last, over }
}

const RETENTION_8258: [Retention; 4] = [
    Retention { mode: 0x80, keep: 0 },
    Retention { mode: 0x61, keep: RETENTION_8K },
    Retention { mode: 0x43, keep: RETENTION_16K },
    Retention { mode: 0x07, keep: RETENTION_32K },
];

const ANALOG_KEPT_8258: [AnalogKept; 9] = [
    kept(0x0C, 0x0C, KeptOver::Retention),
    kept(0x0E, 0x15, KeptOver::DeepSleep),
    kept(0x1F, 0x20, KeptOver::DeepSleep),
    kept(0x21, 0x24, KeptOver::DeepSleep),
    kept(0x26, 0x2A, KeptOver::DeepSleep),
    kept(0x33, 0x33, KeptOver::Retention),
    kept(0x35, 0x39, KeptOver::DeepSleep),
    kept(0x7E, 0x7F, KeptOver::Retention),
    kept(0x87, 0x87, KeptOver::Retention),
];

const SUSPEND_LOST_8258: [RegBlock; 3] =
    [RegBlock { first: 0x400, end: 0x500 }, RegBlock { first: 0xF00, end: 0x1000 }, RegBlock { first: 0x1200, end: 0x1300 }];

impl Chip {
    pub const ALL: [Chip; 2] = [Chip::Tlsr8258, Chip::Tlsr8278];

    pub fn wake_enable(self, source: WakeSource) -> u8 {
        match (self, source) {
            (Chip::Tlsr8258, WakeSource::Pin) => 0x10,
            (Chip::Tlsr8258, WakeSource::Core) => 0x20,
            (Chip::Tlsr8258, WakeSource::Timer) => 0x40,
            (Chip::Tlsr8278, WakeSource::Pin) => 0x08,
            (Chip::Tlsr8278, WakeSource::Core) => 0x10,
            (Chip::Tlsr8278, WakeSource::Timer) => 0x20,
            (Chip::Tlsr8258 | Chip::Tlsr8278, WakeSource::Comparator) => 0x80,
        }
    }

    pub fn retention_wake(self, mode: u8) -> bool {
        match self {
            Chip::Tlsr8258 => mode & RETENTION_FLAG != 0,
            Chip::Tlsr8278 => false,
        }
    }

    pub fn core_wakes_from(self, mode: u8) -> bool {
        match self {
            Chip::Tlsr8258 => mode == 0,
            Chip::Tlsr8278 => true,
        }
    }

    pub fn tick_mode_reset(self) -> u8 {
        match self {
            Chip::Tlsr8258 => 0x90,
            Chip::Tlsr8278 => 0x00,
        }
    }

    pub fn retention(self) -> Vec<Retention> {
        match self {
            Chip::Tlsr8258 => RETENTION_8258.to_vec(),
            Chip::Tlsr8278 => Vec::new(),
        }
    }

    pub fn adc_misc_input(self) -> usize {
        match self {
            Chip::Tlsr8258 => 0xE8,
            Chip::Tlsr8278 => 0xEB,
        }
    }

    pub fn retention_default(self) -> usize {
        match self {
            Chip::Tlsr8258 => 0,
            Chip::Tlsr8278 => RETENTION_32K,
        }
    }

    pub fn analog_kept(self) -> Vec<AnalogKept> {
        match self {
            Chip::Tlsr8258 => ANALOG_KEPT_8258.to_vec(),
            Chip::Tlsr8278 => Vec::new(),
        }
    }

    pub fn suspend_lost(self) -> Vec<RegBlock> {
        match self {
            Chip::Tlsr8258 => SUSPEND_LOST_8258.to_vec(),
            Chip::Tlsr8278 => Vec::new(),
        }
    }
}

impl Machine {
    pub(crate) fn k32_reg_read(&mut self, o: usize, size: usize) -> Option<u32> {
        match self.cfg.chip {
            Chip::Tlsr8258 => self.k32_reg_read_8258(o, size),
            Chip::Tlsr8278 => self.k32_reg_read_8278(o, size),
        }
    }

    fn k32_reg_read_8258(&mut self, o: usize, size: usize) -> Option<u32> {
        if o < 0x752 && o + size > 0x750 {
            self.k32_calibrate();
        }
        if (o, size) == (0x754, 4) && !self.cfg.alarm_reads_back {
            return Some(0);
        }
        None
    }

    fn k32_reg_read_8278(&mut self, o: usize, size: usize) -> Option<u32> {
        match (o, size) {
            (0x74B, 1) => Some((self.k32_running() & 1) << 5),
            (0x750, 4) => Some(self.k32_running()),
            (0x754, 4) => Some(K32_CAL_TICKS),
            _ => None,
        }
    }

    fn k32_running(&mut self) -> u32 {
        if self.cfg.k32_frozen {
            return 0;
        }
        self.k32_now()
    }

    fn k32_calibrate(&mut self) {
        let on = self.regs[0x74C] & TICK_MODE_CAL != 0 && !self.cfg.k32_frozen;
        if on && self.k32_now().wrapping_sub(self.k32_cal_from) >= K32_CAL_CYCLES {
            self.regs[0x750..0x752].copy_from_slice(&(K32_CAL_TICKS as u16).to_le_bytes());
        }
    }

    pub(crate) fn k32_reg_written(&mut self, o: usize, size: usize, val: u32) {
        match self.cfg.chip {
            Chip::Tlsr8258 => {
                if o + size > 0x750 {
                    self.k32_cal_from = self.k32_now();
                }
            }
            Chip::Tlsr8278 => {
                if (o, size) == (0x74B, 1) && val & 0x08 != 0 {
                    self.k32_wake = Some(le32(&self.regs, 0x74C));
                }
            }
        }
    }

    pub(crate) fn tick_ctrl_written(&mut self, val: u8) -> u8 {
        match self.cfg.chip {
            Chip::Tlsr8258 => {
                if val & TICK_CTRL_32K_BUSY != 0 && self.regs[0x74C] & TICK_MODE_32K_WRITE == TICK_MODE_32K_WRITE {
                    self.k32_wake = Some(le32(&self.regs, 0x754));
                }
                val & !TICK_CTRL_32K_BUSY
            }
            Chip::Tlsr8278 => val,
        }
    }

    pub(crate) fn analog_read(&mut self, addr: usize) -> u8 {
        match (self.cfg.chip, addr) {
            (Chip::Tlsr8258, 0x40..=0x43) => (self.k32_running() >> (8 * (addr - 0x40))) as u8,
            (Chip::Tlsr8258, 0x44) => {
                let pending = self.wake_status(self.analog[0x7E]);
                self.analog[0x44] |= pending;
                self.analog[0x44]
            }
            _ => self.analog[addr],
        }
    }

    pub(crate) fn analog_kept(&self, woke: Option<u8>) -> Vec<(usize, u8)> {
        let Some(mode) = woke else { return Vec::new() };
        let retention = self.cfg.chip.retention_wake(mode);
        self.cfg
            .analog_kept
            .iter()
            .filter(|k| retention || k.over == KeptOver::DeepSleep)
            .flat_map(|k| k.first..=k.last)
            .map(|a| (a as usize, self.analog[a as usize]))
            .collect()
    }

    pub(crate) fn suspend_loss(&mut self) {
        if self.analog[0x34] & SUSPEND_BASEBAND_DOWN != 0 {
            let Machine { cfg, regs, .. } = self;
            cfg.suspend_lost.iter().for_each(|b| regs[b.first..b.end].fill(0));
        }
    }
}
