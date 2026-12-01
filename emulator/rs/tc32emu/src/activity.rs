use crate::flash::FlashTally;
use crate::machine::Machine;
use crate::pm::{Chip, RETENTION_16K, RETENTION_8K};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakeSource {
    Comparator,
    Timer,
    Core,
    Pin,
}

impl WakeSource {
    pub const ALL: [WakeSource; 4] = [WakeSource::Comparator, WakeSource::Timer, WakeSource::Core, WakeSource::Pin];

    pub fn status(self) -> u8 {
        1 << self as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sleep {
    Suspend,
    Deep,
    Deep8k,
    Deep16k,
    Deep32k,
}

const DEEP_BY_KEPT: [(usize, Sleep); 3] = [(0, Sleep::Deep), (RETENTION_8K, Sleep::Deep8k), (RETENTION_16K, Sleep::Deep16k)];

impl Sleep {
    pub const ALL: [Sleep; 5] = [Sleep::Suspend, Sleep::Deep, Sleep::Deep8k, Sleep::Deep16k, Sleep::Deep32k];

    pub fn of(mode: u8, kept: usize) -> Sleep {
        match mode {
            0 => Sleep::Suspend,
            _ => DEEP_BY_KEPT.iter().find(|(most, _)| kept <= *most).map_or(Sleep::Deep32k, |(_, s)| *s),
        }
    }
}

pub fn k32_on(chip: Chip, sources: u8) -> bool {
    sources & (chip.wake_enable(WakeSource::Timer) | chip.wake_enable(WakeSource::Comparator)) != 0
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slept {
    pub pad_ms: f64,
    pub k32_ms: f64,
}

impl Slept {
    pub fn ms(&self) -> f64 {
        self.pad_ms + self.k32_ms
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rest {
    Sleep(Sleep, bool),
    Stall,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Activity {
    pub awake_cycles: i64,
    pub awake_ms: f64,
    pub suspend_ms: f64,
    pub deep_ms: f64,
    pub stall_ms: f64,
    pub slept: [Slept; 5],
    pub wakes: [u32; 4],
    pub flash: FlashTally,
}

impl Activity {
    pub fn sleep_ms(&self) -> f64 {
        self.suspend_ms + self.deep_ms
    }

    pub fn wake_count(&self, source: WakeSource) -> u32 {
        self.wakes[source as usize]
    }

    pub fn slept_in(&self, sleep: Sleep) -> Slept {
        self.slept[sleep as usize]
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Tally {
    mark: i64,
    stalling: i64,
    sleeping: [[i64; 2]; 5],
    awake_cycles: i64,
    awake_ms: f64,
    stall_ms: f64,
    slept: [[f64; 2]; 5],
    wakes: [u32; 4],
}

impl Tally {
    pub(crate) fn from(cycles: i64) -> Tally {
        Tally { mark: cycles, ..Tally::default() }
    }

    pub(crate) fn rest(&mut self, kind: Rest, cycles: i64) {
        match kind {
            Rest::Sleep(sleep, k32) => self.sleeping[sleep as usize][usize::from(k32)] += cycles,
            Rest::Stall => self.stalling += cycles,
        }
    }

    pub(crate) fn woke(&mut self, status: u8) {
        for (source, n) in WakeSource::ALL.iter().zip(self.wakes.iter_mut()) {
            *n += u32::from(status & source.status() != 0);
        }
    }

    pub(crate) fn fold(&mut self, cycles: i64, hz: i64) {
        let ms = |c: i64| c as f64 * 1000.0 / hz as f64;
        let stall = std::mem::take(&mut self.stalling);
        let sleeping = std::mem::take(&mut self.sleeping);
        let asleep: i64 = sleeping.iter().flatten().sum();
        let awake = cycles - self.mark - asleep - stall;
        self.awake_cycles += awake;
        self.awake_ms += ms(awake);
        self.stall_ms += ms(stall);
        for (slept, c) in self.slept.iter_mut().flatten().zip(sleeping.iter().flatten()) {
            *slept += ms(*c);
        }
        self.mark = cycles;
    }

    pub(crate) fn restart(&mut self, cycles: i64, hz: i64) {
        self.fold(cycles, hz);
        self.mark = 0;
    }
}

impl Machine {
    pub fn activity(&self) -> Activity {
        let mut t = self.tally;
        t.fold(self.cycles, self.cpu_hz);
        let slept = t.slept.map(|[pad_ms, k32_ms]| Slept { pad_ms, k32_ms });
        let suspend_ms = slept[Sleep::Suspend as usize].ms();
        let deep_ms = slept[Sleep::Deep as usize..].iter().map(Slept::ms).sum();
        Activity {
            awake_cycles: t.awake_cycles,
            awake_ms: t.awake_ms,
            suspend_ms,
            deep_ms,
            stall_ms: t.stall_ms,
            slept,
            wakes: t.wakes,
            flash: self.flash.tally,
        }
    }

    pub fn reset_activity(&mut self) {
        self.tally = Tally::from(self.cycles);
        self.flash.tally = FlashTally::default();
    }

    pub fn elapsed_ms(&self) -> f64 {
        self.elapsed_base + self.ms()
    }
}
