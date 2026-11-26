use crate::flash::FlashTally;
use crate::machine::Machine;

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
pub(crate) enum Rest {
    Suspend,
    Deep,
    Stall,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Activity {
    pub awake_cycles: i64,
    pub awake_ms: f64,
    pub suspend_ms: f64,
    pub deep_ms: f64,
    pub stall_ms: f64,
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
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Tally {
    mark: i64,
    resting: [i64; 3],
    awake_cycles: i64,
    ms: [f64; 4],
    wakes: [u32; 4],
}

impl Tally {
    pub(crate) fn from(cycles: i64) -> Tally {
        Tally { mark: cycles, ..Tally::default() }
    }

    pub(crate) fn rest(&mut self, kind: Rest, cycles: i64) {
        self.resting[kind as usize] += cycles;
    }

    pub(crate) fn woke(&mut self, status: u8) {
        for (source, n) in WakeSource::ALL.iter().zip(self.wakes.iter_mut()) {
            *n += u32::from(status & source.status() != 0);
        }
    }

    pub(crate) fn fold(&mut self, cycles: i64, hz: i64) {
        let [suspend, deep, stall] = std::mem::take(&mut self.resting);
        let awake = cycles - self.mark - suspend - deep - stall;
        self.awake_cycles += awake;
        for (ms, c) in self.ms.iter_mut().zip([awake, suspend, deep, stall]) {
            *ms += c as f64 * 1000.0 / hz as f64;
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
        let [awake_ms, suspend_ms, deep_ms, stall_ms] = t.ms;
        Activity {
            awake_cycles: t.awake_cycles,
            awake_ms,
            suspend_ms,
            deep_ms,
            stall_ms,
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
