use zigbee::hal::{Clock, Depth, Sleep, Wake};
use zigbee::util::due;

use crate::board;
use crate::cell::Shared;
use crate::flash;
use crate::radio;
use crate::reg::{self, analog_modify, analog_read, analog_write, read16, read8, write32, write8};
use crate::zb::Tc32Hal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pin {
    pub port: u8,
    pub bit: u8,
}

impl Pin {
    const fn mask(self) -> u8 {
        1 << self.bit
    }

    const fn pull(self) -> u8 {
        0x0e + 2 * self.port + self.bit / 4
    }

    const fn pull_shift(self) -> u8 {
        2 * (self.bit % 4)
    }
}

pub const INPUTS: [Pin; 2] = [Pin { port: 3, bit: 7 }, Pin { port: 0, bit: 1 }];

const PULL_UP_10K: u8 = 0b11;
const GPIO_IE: usize = 1;
const GPIO_OEN: usize = 2;
#[cfg(feature = "sensor")]
const GPIO_OUT: usize = 3;
const GPIO_FUNC: usize = 6;
const PAD_POLARITY: u8 = 0x21;
const PAD_ENABLE: u8 = 0x27;

const SOURCES: u8 = 0x26;
const STATUS: u8 = 0x44;
const SLEEP_MODE: u8 = 0x7e;
const SLEEP_MARK: u8 = 0x7f;
const SRC_PAD: u8 = 0x10;
const SRC_TIMER: u8 = 0x40;
pub const ST_TIMER: u8 = 0x02;
pub const ST_PAD: u8 = 0x08;
pub const ST_ALL: u8 = 0x0f;
const COMPARATOR_OFF: u8 = 0x08;
const RC_32K_OFF: u8 = 0x01;

const TICK_MODE_LOAD: u8 = 0x2c;
const TICK_MODE_SLEEP: u8 = 0x20;
const TICK_MODE_RUN: u8 = 0x92;
const TICK_LATCH: u8 = 0x08;
const TICK_START: u8 = 0x01;
const ENTRY_TICKS: u32 = 560;
const EXIT_TICKS: u32 = 320;
const TICKS_PER_MS: u32 = 1_000 * reg::TICKS_PER_US;

const SUSPEND_POWER: u8 = 0x87;
const AWAKE_POWER: u8 = 0x80;
const SLEEP_GATES: u8 = 0x0c;
const AWAKE_GATES: u8 = 0x64;
const MSPI_PADS_ON: u8 = 0x0f;
const AFTER_STOP_POLLS: u32 = 64;
const SETTLE_POLLS: u32 = 200;

pub const CHUNK_MS: u32 = 200_000;
pub const CAL_32K_MIN: u32 = 7_812;
pub const CLOCK_ERROR_PPM: u32 = 1_000_000 / CAL_32K_MIN;
pub const SHORTEST_US: u32 = 1_765;
pub const SETTLE_MS: u32 = 5;

#[derive(Clone, Copy)]
pub struct Mode {
    pub sleep: u8,
    wake: u8,
    power: u8,
    ldo: u8,
    pub early_us: u32,
    first: fn(),
    mark: fn(),
}

fn suspend_first() {
    analog_write(0x04, 0x48);
}

fn suspend_mark() {
    write8(reg::PM_602, 0x08);
    analog_write(SLEEP_MARK, 0x01);
}

fn retention_first() {
    analog_modify(0x02, !0x07, 0x05);
}

fn retention_mark() {
    analog_write(SLEEP_MARK, 0x00);
}

pub const SUSPEND: Mode = Mode { sleep: 0x00, wake: 0x5e, power: 0x96, ldo: 4, early_us: 1_365, first: suspend_first, mark: suspend_mark };
pub const RETENTION: Mode = Mode { sleep: 0x07, wake: 0xde, power: 0x56, ldo: 1, early_us: 1_100, first: retention_first, mark: retention_mark };

pub const fn mode(depth: Depth) -> Mode {
    match depth {
        Depth::Light => SUSPEND,
        Depth::Deep => RETENTION,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub tick: u32,
    pub k32: u32,
    pub cal: u32,
}

static MARK: Shared<Mark> = Shared::new(Mark { tick: 0, k32: 0, cal: 0 });
static UNTIL: Shared<Option<u32>> = Shared::new(None);
static HELD: Shared<u8> = Shared::new(0);

pub fn start() {
    analog_modify(0x2d, 0x7f, 0x00);
    analog_modify(0x05, !0x03, 0x02);
    analog_write(0x30, 0x60);
    analog_write(0xc6, 0xf6);
    analog_write(0xc6, 0xf7);
    while analog_read(0xcf) & 0x40 == 0 {}
    analog_write(0x32, analog_read(0xc9));
    analog_write(0x31, analog_read(0xca));
    analog_write(0xc6, 0xf6);
    analog_write(0x30, 0x20);
    pins();
}

pub fn pins() {
    for p in INPUTS {
        let gpio = reg::gpio(p.port);
        reg::set8(gpio + GPIO_FUNC, p.mask());
        reg::set8(gpio + GPIO_IE, p.mask());
        reg::set8(gpio + GPIO_OEN, p.mask());
        analog_modify(p.pull(), !(0b11 << p.pull_shift()), PULL_UP_10K << p.pull_shift());
    }
}

#[cfg(feature = "sensor")]
#[doc = include_str!("../docs/held-output.md")]
pub fn held_output(p: Pin, high: bool) {
    let gpio = reg::gpio(p.port);
    reg::set8(gpio + GPIO_FUNC, p.mask());
    reg::clear8(gpio + GPIO_IE, p.mask());
    match high {
        true => reg::set8(gpio + GPIO_OUT, p.mask()),
        false => reg::clear8(gpio + GPIO_OUT, p.mask()),
    }
    reg::clear8(gpio + GPIO_OEN, p.mask());
    let pull = if high { PULL_UP_10K } else { 0 };
    analog_modify(p.pull(), !(0b11 << p.pull_shift()), pull << p.pull_shift());
}

fn pressed() -> u8 {
    INPUTS.iter().enumerate().filter(|(_, p)| read8(reg::gpio(p.port)) & p.mask() == 0).fold(0, |m, (i, _)| m | 1 << i)
}

fn news() -> Option<u8> {
    let now = pressed();
    let new = now & !HELD.get();
    HELD.set(now);
    (new != 0).then(|| new.trailing_zeros() as u8)
}

fn arm() {
    let held = HELD.get();
    for (i, p) in INPUTS.iter().enumerate() {
        let low = if held & 1 << i == 0 { p.mask() } else { 0 };
        analog_modify(PAD_POLARITY + p.port, !p.mask(), low);
        analog_modify(PAD_ENABLE + p.port, !p.mask(), p.mask());
    }
}

fn read_k32() -> u32 {
    u32::from_be_bytes([0x43, 0x42, 0x41, 0x40].map(analog_read))
}

pub fn k32() -> u32 {
    let mut last = read_k32();
    loop {
        let now = read_k32();
        if now.wrapping_sub(last) <= 1 {
            return now;
        }
        last = now;
    }
}

fn calibration() -> u32 {
    loop {
        let c = read16(reg::CAL_32K) as u32;
        if c != 0 {
            return c;
        }
    }
}

pub fn alarm(k32: u32, ticks: u32, cal: u32) -> u32 {
    k32.wrapping_add(((ticks as u64 * 16 + cal as u64 / 2) / cal as u64) as u32)
}

pub fn slept(from: u32, to: u32, cal: u32) -> u32 {
    ((to.wrapping_sub(from) as u64 * cal as u64) >> 4) as u32
}

pub fn power_down(m: &Mode, sources: u8) -> u8 {
    let rc = if sources & SRC_TIMER == 0 { RC_32K_OFF } else { 0 };
    m.power | COMPARATOR_OFF | rc
}

pub fn delays(cal: u32) -> (u8, u8) {
    let xtal = 0x7f - ((64_000 + cal / 2) / cal) as u8;
    let dcdc = !(((1_000 * 128 + cal / 2) / cal) as u8);
    (xtal, dcdc)
}

fn set_tick(tick: u32) {
    write32(reg::SYSTEM_TICK, tick.wrapping_add(EXIT_TICKS));
    write8(reg::SYSTEM_TICK_MODE, 0x00);
    write8(reg::SYSTEM_TICK_MODE, TICK_MODE_RUN);
    write8(reg::SYSTEM_TICK_CTRL, TICK_START);
}

pub fn restore_tick() {
    let m = MARK.get();
    set_tick(m.tick.wrapping_add(slept(m.k32, k32(), m.cal)));
}

#[allow(unsafe_code)]
#[cfg_attr(target_os = "none", link_section = ".ram_code")]
#[inline(never)]
extern "C" fn stop() {
    analog_write(0x34, SUSPEND_POWER);
    flash::power_down();
    write8(reg::MSPI_PADS, 0x00);
    analog_write(0x82, SLEEP_GATES);
    write8(reg::PWDN_CTRL, reg::PWDN_SLEEP);
    let mut n = 0;
    while n < AFTER_STOP_POLLS {
        read8(reg::PWDN_CTRL);
        n += 1;
    }
    analog_write(0x82, AWAKE_GATES);
    write8(reg::MSPI_PADS, MSPI_PADS_ON);
    flash::release();
    analog_write(0x34, AWAKE_POWER);
    let mut n = 0;
    while n < SETTLE_POLLS {
        read8(reg::PWDN_CTRL);
        n += 1;
    }
}

pub fn enter(m: &Mode, sources: u8, wake_tick: u32) -> u8 {
    let s = reg::irq_disable();
    let cal = calibration();
    let mark = Mark { tick: reg::tick().wrapping_add(ENTRY_TICKS), k32: k32(), cal };
    MARK.set(mark);
    analog_write(SOURCES, sources);
    analog_write(STATUS, ST_ALL);
    let clk = read8(reg::CLK_SEL);
    write8(reg::CLK_SEL, 0x00);
    (m.first)();
    analog_write(SLEEP_MODE, m.sleep);
    analog_write(0x2b, m.wake);
    analog_write(0x2c, power_down(m, sources));
    analog_modify(0x07, !0x07, m.ldo);
    (m.mark)();
    let (xtal, dcdc) = delays(cal);
    analog_write(0x20, xtal);
    analog_write(0x1f, dcdc);
    write8(reg::SYSTEM_TICK_MODE, TICK_MODE_LOAD);
    write32(reg::ALARM_32K, alarm(mark.k32, wake_tick.wrapping_sub(reg::tick()), cal));
    write8(reg::SYSTEM_TICK_CTRL, TICK_LATCH);
    while read8(reg::SYSTEM_TICK_CTRL) & TICK_LATCH != 0 {}
    write8(reg::SYSTEM_TICK_MODE, TICK_MODE_SLEEP);
    if analog_read(STATUS) & ST_ALL == 0 {
        stop();
    }
    set_tick(mark.tick.wrapping_add(slept(mark.k32, k32(), cal)));
    board::wait_for_crystal();
    write8(reg::CLK_SEL, clk);
    let st = analog_read(STATUS) & ST_ALL;
    reg::irq_restore(s);
    st
}

pub fn sources(until: Option<u32>) -> u8 {
    match until {
        Some(_) => SRC_PAD | SRC_TIMER,
        None => SRC_PAD,
    }
}

impl Sleep for Tc32Hal {
    fn sleep(&mut self, until: Option<u32>, depth: Depth) -> Wake {
        board::watchdog_feed();
        let why = match radio::listening() {
            true => self.listen(until),
            false => self.rest(until, &mode(depth)),
        };
        board::watchdog_feed();
        why
    }
}

impl Tc32Hal {
    fn listen(&mut self, until: Option<u32>) -> Wake {
        loop {
            board::watchdog_feed();
            if radio::has_frame() {
                return Wake::Radio;
            }
            if let Some(n) = news() {
                return Wake::Input(n);
            }
            if let Some(u) = until.filter(|u| due(self.now_ms(), *u)) {
                return self.wait_until(u);
            }
        }
    }

    fn wait_until(&mut self, until: u32) -> Wake {
        loop {
            board::watchdog_feed();
            if let Some(n) = news() {
                return Wake::Input(n);
            }
            if due(self.now_ms(), until) {
                return Wake::Timer;
            }
        }
    }

    fn rest(&mut self, until: Option<u32>, m: &Mode) -> Wake {
        loop {
            let now = self.now_ms();
            let left = until.map(|u| if due(now, u) { 0 } else { u.wrapping_sub(now).min(CHUNK_MS) });
            match (until, left) {
                (Some(u), Some(ms)) if ms * 1_000 < SHORTEST_US + m.early_us => return self.wait_until(u),
                _ => {}
            }
            let ticks = left.map_or(0, |ms| ms * TICKS_PER_MS - m.early_us * reg::TICKS_PER_US);
            arm();
            UNTIL.set(until);
            let saved = radio::suspend();
            let st = enter(m, sources(until), reg::tick().wrapping_add(ticks));
            radio::resume(saved);
            if let Some(why) = self.woke(st, until) {
                return why;
            }
        }
    }

    pub(crate) fn woke(&mut self, st: u8, until: Option<u32>) -> Option<Wake> {
        if st & ST_PAD != 0 {
            return news().map(Wake::Input);
        }
        match (until, st & ST_TIMER != 0) {
            (Some(u), true) => {
                let now = self.now_ms();
                let far = !due(now, u) && u.wrapping_sub(now) > SETTLE_MS;
                (!far).then(|| self.wait_until(u))
            }
            (_, _) => Some(Wake::Other),
        }
    }

    pub fn after_retention(&mut self) -> Wake {
        analog_write(SLEEP_MODE, 0x00);
        analog_write(SLEEP_MARK, 0x01);
        let st = analog_read(STATUS) & ST_ALL;
        self.woke(st, UNTIL.get()).unwrap_or(Wake::Other)
    }
}

#[cfg(test)]
#[path = "tests/sleep.rs"]
mod tests;
