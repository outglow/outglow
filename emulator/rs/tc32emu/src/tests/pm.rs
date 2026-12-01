use std::rc::Rc;

use super::chips::*;
use super::thumb::HALT;
use crate::{AnalogKept, Chip, Config, KeptOver, Machine, RegBlock, Retention, WakeSource, CHIPS};

const CAL_TICKS: u32 = 7812;
const CYCLES_OF_16_TICKS: i64 = 11_719;

fn every_source_fires(m: &mut Machine) {
    let core: crate::CoreWakeSource = Rc::new(|_: &mut Machine| true);
    m.core_wake_sources.push(core);
    m.lpc_fired = true;
    pin_ready(m, false);
    let now = k32(m);
    alarm_at(m, now);
}

fn woken_by(chip: Chip, sources: u8, mode: u8) -> u8 {
    let mut m = machine_of(chip);
    every_source_fires(&mut m);
    set_mode(&mut m, mode);
    analog_write(&mut m, 0x26, sources);
    analog_write(&mut m, 0x44, 0x0F);
    sleep(&mut m);
    m.sleep_until(m.cycles + 100);
    assert_eq!(m.asleep.is_none(), m.analog[0x44] != 0);
    m.analog[0x44]
}

#[test]
fn each_bit_of_analog_0x26_enables_the_source_its_chip_gives_it() {
    let tables = [
        (Chip::Tlsr8258, [0u8, 0, 0, 0, 0x08, 0x04, 0x02, 0x01]),
        (Chip::Tlsr8278, [0, 0, 0, 0x08, 0x04, 0x02, 0, 0x01]),
    ];
    for (chip, statuses) in tables {
        for (bit, status) in statuses.iter().enumerate() {
            assert_eq!(woken_by(chip, 1 << bit, 0), *status, "{chip:?} bit {bit}");
        }
        assert_eq!(woken_by(chip, 0xFF, 0), 0x0F, "{chip:?}: every source at once");
    }
}

#[test]
fn the_enable_bit_of_a_source_is_the_one_the_table_test_found() {
    let want = [(Chip::Tlsr8258, [0x80u8, 0x40, 0x20, 0x10]), (Chip::Tlsr8278, [0x80, 0x20, 0x10, 0x08])];
    for (chip, bits) in want {
        assert_eq!(WakeSource::ALL.map(|source| chip.wake_enable(source)), bits, "{chip:?}");
    }
}

#[test]
fn the_core_source_of_the_8258_wakes_from_a_suspend_only() {
    let core = |chip: Chip| chip.wake_enable(WakeSource::Core);
    for (chip, mode, status) in [
        (Chip::Tlsr8258, 0x00u8, 0x04u8),
        (Chip::Tlsr8258, 0x80, 0),
        (Chip::Tlsr8258, 0x07, 0),
        (Chip::Tlsr8278, 0x00, 0x04),
        (Chip::Tlsr8278, 0x80, 0x04),
    ] {
        assert_eq!(woken_by(chip, core(chip), mode), status, "{chip:?} mode 0x{mode:02x}");
    }
}

#[test]
fn the_8258_reads_its_32k_counter_through_analog_0x40_to_0x43() {
    let mut m = machine_of(Chip::Tlsr8258);
    m.cycles += 3 * 24_000_000 + 4_321;
    let count = m.k32_now();
    assert_eq!(count, 98_309);
    let bytes = [0x40, 0x41, 0x42, 0x43].map(|addr| analog_read(&mut m, addr));
    assert_eq!(bytes, count.to_le_bytes());
    assert_eq!(k32(&mut m), count);
    assert_eq!(m.reg_read(0x74B, 1).unwrap(), 0, "0x74b is no register of the 8258");
    m.cfg.k32_frozen = true;
    assert_eq!(k32(&mut m), 0, "a 32 k clock that does not run");
}

#[test]
fn the_8278_reads_its_32k_counter_at_0x750_and_its_analog_0x40_is_a_plain_register() {
    let mut m = machine_of(Chip::Tlsr8278);
    m.cycles += 3 * 24_000_000 + 4_321;
    assert_eq!(m.reg_read(0x750, 4).unwrap(), 98_309);
    assert_eq!(m.reg_read(0x74B, 1).unwrap(), 0x20, "bit 5 follows the 32 k clock");
    assert_eq!([0x40, 0x41, 0x42, 0x43].map(|addr| analog_read(&mut m, addr)), [0; 4]);
    analog_write(&mut m, 0x41, 0x5A);
    assert_eq!(analog_read(&mut m, 0x41), 0x5A);
    m.cfg.k32_frozen = true;
    assert_eq!((m.reg_read(0x750, 4).unwrap(), m.reg_read(0x74B, 1).unwrap()), (0, 0));
}

fn calibration(m: &mut Machine) -> u32 {
    m.reg_read(0x750, 2).unwrap()
}

#[test]
fn the_8258_measures_16_cycles_of_32k_into_0x750_while_bit_7_of_the_tick_mode_is_set() {
    let mut m = machine_of(Chip::Tlsr8258);
    assert_eq!(m.reg_read(0x74C, 1).unwrap(), 0x90, "the reset value has the calibration on");
    m.cycles = CYCLES_OF_16_TICKS - 1;
    assert_eq!(calibration(&mut m), 0, "15 cycles after the reset");
    m.cycles = CYCLES_OF_16_TICKS;
    assert_eq!(calibration(&mut m), CAL_TICKS);
    assert_eq!(m.reg_read(0x750, 4).unwrap(), CAL_TICKS, "the upper half is not the counter");
    m.reg_write(0x750, 2, 0).unwrap();
    assert_eq!(calibration(&mut m), 0, "zeroed by the start-up code");
    m.cycles += CYCLES_OF_16_TICKS - 1;
    assert_eq!(calibration(&mut m), 0, "15 cycles after the zeroing");
    m.cycles += 1;
    assert_eq!(calibration(&mut m), CAL_TICKS);
    m.reg_write(0x750, 2, 8000).unwrap();
    assert_eq!(calibration(&mut m), 8000, "a written value stands until the next result");
    m.cycles += CYCLES_OF_16_TICKS;
    assert_eq!(calibration(&mut m), CAL_TICKS);
}

#[test]
fn the_8258_gives_no_calibration_result_with_bit_7_clear_or_a_32k_clock_that_stands() {
    let mut m = machine_of(Chip::Tlsr8258);
    m.reg_write(0x74C, 1, 0x10).unwrap();
    m.cycles += 10 * CYCLES_OF_16_TICKS;
    assert_eq!(calibration(&mut m), 0, "bit 7 clear");
    m.reg_write(0x74C, 1, 0x92).unwrap();
    assert_eq!(calibration(&mut m), CAL_TICKS, "bit 7 set again");
    let mut m = machine_of(Chip::Tlsr8258);
    m.cfg.k32_frozen = true;
    m.cycles += 10 * CYCLES_OF_16_TICKS;
    assert_eq!(calibration(&mut m), 0, "no 32 k clock");
}

#[test]
fn a_reset_of_the_8258_starts_the_calibration_again() {
    let mut m = machine_of(Chip::Tlsr8258);
    m.reg_write(0x74C, 1, 0x02).unwrap();
    m.cycles += 10 * CYCLES_OF_16_TICKS;
    m.reset(-1, false).unwrap();
    assert_eq!((m.regs[0x74C], calibration(&mut m)), (0x90, 0));
    m.cycles = CYCLES_OF_16_TICKS;
    assert_eq!(calibration(&mut m), CAL_TICKS);
}

#[test]
fn the_8278_reads_the_calibration_at_0x754_and_its_tick_mode_resets_to_0() {
    let mut m = machine_of(Chip::Tlsr8278);
    assert_eq!(m.reg_read(0x754, 4).unwrap(), CAL_TICKS);
    assert_eq!(m.reg_read(0x74C, 1).unwrap(), 0);
    m.reg_write(0x754, 4, 0x1234_5678).unwrap();
    assert_eq!(m.reg_read(0x754, 4).unwrap(), CAL_TICKS);
}

#[test]
fn the_8258_shows_a_pending_wake_in_analog_0x44_before_the_sleep() {
    let mut m = machine_of(Chip::Tlsr8258);
    pin_ready(&mut m, false);
    assert_eq!(analog_read(&mut m, 0x44), 0, "the pin is not a wake source yet");
    enable(&mut m, WakeSource::Pin);
    assert_eq!(analog_read(&mut m, 0x44), 0x08);
    analog_write(&mut m, 0x44, 0x0F);
    assert_eq!(m.analog[0x44], 0);
    assert_eq!(analog_read(&mut m, 0x44), 0x08, "the level is still there");
    pin_ready(&mut m, true);
    analog_write(&mut m, 0x44, 0x0F);
    assert_eq!(analog_read(&mut m, 0x44), 0, "the pin is not at its wake level");
    let at = alarm_in(&mut m, 33);
    assert_eq!(analog_read(&mut m, 0x44), 0, "the alarm is ahead");
    m.cycles += 2 * CYCLES_OF_16_TICKS + 1_000;
    assert!(m.k32_now().wrapping_sub(at) < 0x8000_0000);
    assert_eq!(analog_read(&mut m, 0x44), 0x02, "the alarm has passed");
}

#[test]
fn the_8278_shows_a_wake_in_analog_0x44_only_after_a_sleep() {
    let mut m = machine_of(Chip::Tlsr8278);
    pin_ready(&mut m, false);
    enable(&mut m, WakeSource::Pin);
    assert_eq!(analog_read(&mut m, 0x44), 0);
    sleep(&mut m);
    m.sleep_until(m.cycles + 100);
    assert_eq!(analog_read(&mut m, 0x44), 0x08);
    analog_write(&mut m, 0x44, 0x08);
    assert_eq!(analog_read(&mut m, 0x44), 0);
}

fn image_reloaded_after(chip: Chip, mode: u8) -> bool {
    let mut m = machine_of(chip);
    m.flash.mem[0x0C..0x10].copy_from_slice(&[0x02, 0, 0, 0]);
    m.flash.mem[0x10..0x20].fill(0xC3);
    m.cfg.retention = vec![Retention { mode, keep: 0x8000 }];
    m.sram[0x10..0x30].fill(0x77);
    set_mode(&mut m, mode);
    m.lpc_fired = true;
    enable(&mut m, WakeSource::Comparator);
    sleep(&mut m);
    m.sleep_until(m.cycles + 100);
    assert_eq!((m.asleep, m.reset_count, m.boot_copy), (None, 2, 0x20));
    assert_eq!(m.sram[0x20..0x30], [0x77; 16], "past the image");
    let reloaded = m.sram[0x10..0x20] == [0xC3; 16];
    assert!(reloaded || m.sram[0x10..0x20] == [0x77; 16], "neither the image nor what was there");
    reloaded
}

#[test]
fn a_retention_wake_of_the_8258_does_not_load_the_image_from_flash_again() {
    for (chip, mode, reloaded) in [
        (Chip::Tlsr8258, 0x07u8, false),
        (Chip::Tlsr8258, 0x43, false),
        (Chip::Tlsr8258, 0x61, false),
        (Chip::Tlsr8258, 0x80, true),
        (Chip::Tlsr8278, 0x07, true),
        (Chip::Tlsr8278, 0x80, true),
    ] {
        assert_eq!(image_reloaded_after(chip, mode), reloaded, "{chip:?} mode 0x{mode:02x}");
    }
}

fn mark(addr: usize) -> u8 {
    (addr as u8).wrapping_mul(7) | 1
}

fn marked(m: &Machine) -> Vec<usize> {
    (0..256).filter(|addr| m.analog[*addr] == mark(*addr)).collect()
}

fn analog_marked_after_a_deep_sleep(mut m: Machine, mode: u8) -> Vec<usize> {
    for addr in 0..256 {
        m.analog[addr] = mark(addr);
    }
    m.analog[0x26] = 0x80;
    m.analog[0x44] = 0;
    m.analog[0x7E] = mode;
    m.lpc_fired = true;
    sleep(&mut m);
    m.sleep_until(m.cycles + 100);
    assert_eq!((m.asleep, m.reset_count, m.analog[0x44]), (None, 2, 0x01));
    m.analog[0x26] = if m.analog[0x26] == 0x80 { mark(0x26) } else { 0 };
    m.analog[0x7E] = if m.analog[0x7E] == mode { mark(0x7E) } else { 0 };
    marked(&m)
}

fn spans(ranges: &[(usize, usize)]) -> Vec<usize> {
    ranges.iter().flat_map(|(first, last)| *first..=*last).collect()
}

const KEPT_BY_EVERY_RESET: (usize, usize) = (0x3A, 0x3C);
const KEPT_IN_DEEP_SLEEP: [(usize, usize); 6] =
    [(0x0E, 0x15), (0x1F, 0x20), (0x21, 0x24), (0x26, 0x2A), (0x35, 0x39), KEPT_BY_EVERY_RESET];
const KEPT_IN_RETENTION: [(usize, usize); 10] =
    [(0x0C, 0x0C), (0x0E, 0x15), (0x1F, 0x20), (0x21, 0x24), (0x26, 0x2A), (0x33, 0x33), (0x35, 0x39), KEPT_BY_EVERY_RESET, (0x7E, 0x7F), (0x87, 0x87)];

#[test]
fn the_analog_registers_the_8258_keeps_through_a_deep_sleep_and_through_retention() {
    let m = || machine_of(Chip::Tlsr8258);
    assert_eq!(analog_marked_after_a_deep_sleep(m(), 0x80), spans(&KEPT_IN_DEEP_SLEEP));
    for mode in [0x07, 0x43, 0x61] {
        assert_eq!(analog_marked_after_a_deep_sleep(m(), mode), spans(&KEPT_IN_RETENTION), "mode 0x{mode:02x}");
    }
}

#[test]
fn the_8278_keeps_only_0x3a_to_0x3c_and_so_does_any_reset_that_is_no_wake() {
    for mode in [0x80, 0x07] {
        let kept = analog_marked_after_a_deep_sleep(machine_of(Chip::Tlsr8278), mode);
        assert_eq!(kept, spans(&[KEPT_BY_EVERY_RESET]), "mode 0x{mode:02x}");
    }
    for chip in Chip::ALL {
        let mut m = machine_of(chip);
        for addr in 0..256 {
            m.analog[addr] = mark(addr);
        }
        m.reset(-1, false).unwrap();
        assert_eq!(marked(&m), spans(&[KEPT_BY_EVERY_RESET]), "{chip:?}");
        assert_eq!((m.analog[0x35], m.analog[0x39], m.analog[0x7E], m.analog[0x7F]), (0x20, 0xFF, 0, 0x01), "{chip:?}");
    }
}

#[test]
fn the_rows_of_the_table_decide_which_analog_registers_a_sleep_keeps() {
    let mut m = machine_of(Chip::Tlsr8258);
    m.cfg.analog_kept = vec![
        AnalogKept { first: 0x50, last: 0x52, over: KeptOver::DeepSleep },
        AnalogKept { first: 0x60, last: 0x60, over: KeptOver::Retention },
    ];
    let deep = analog_marked_after_a_deep_sleep(m, 0x80);
    assert_eq!(deep, spans(&[KEPT_BY_EVERY_RESET, (0x50, 0x52)]));
    let mut m = machine_of(Chip::Tlsr8258);
    m.cfg.analog_kept = vec![
        AnalogKept { first: 0x50, last: 0x52, over: KeptOver::DeepSleep },
        AnalogKept { first: 0x60, last: 0x60, over: KeptOver::Retention },
    ];
    let retention = analog_marked_after_a_deep_sleep(m, 0x07);
    assert_eq!(retention, spans(&[KEPT_BY_EVERY_RESET, (0x50, 0x52), (0x60, 0x60)]));
}

const RADIO_BLOCKS: [(usize, usize); 3] = [(0x400, 0x4FF), (0xF00, 0xFFF), (0x1200, 0x12FF)];

fn radio_registers_after_a_suspend(mut m: Machine, power: u8) -> Vec<usize> {
    let watched: Vec<usize> = (0x300..0x1400).filter(|o| !(0x500..0xF00).contains(o) || (0xC00..0xC40).contains(o)).collect();
    analog_write(&mut m, 0x34, power);
    alarm_in(&mut m, 33);
    for o in &watched {
        m.regs[*o] = 0x5A;
    }
    sleep(&mut m);
    sleep_for_ms(&mut m, 5.0);
    assert_eq!((m.asleep, m.reset_count), (None, 1));
    watched.into_iter().filter(|o| m.regs[*o] != 0x5A).collect()
}

#[test]
fn a_suspend_of_the_8258_with_the_baseband_powered_down_resets_the_radio_registers() {
    let m = || machine_of(Chip::Tlsr8258);
    assert_eq!(radio_registers_after_a_suspend(m(), 0x87), spans(&RADIO_BLOCKS));
    assert_eq!(radio_registers_after_a_suspend(m(), 0x81), spans(&RADIO_BLOCKS));
    assert_eq!(radio_registers_after_a_suspend(m(), 0x86), [0usize; 0], "the baseband stays powered");
    assert_eq!(radio_registers_after_a_suspend(m(), 0x80), [0usize; 0]);
    assert_eq!(radio_registers_after_a_suspend(machine_of(Chip::Tlsr8278), 0x87), [0usize; 0], "the 8278 model keeps them");
    let mut other = m();
    other.cfg.suspend_lost = vec![RegBlock { first: 0xC00, end: 0xC02 }];
    assert_eq!(radio_registers_after_a_suspend(other, 0x87), [0xC00, 0xC01], "the blocks are a setting");
}

#[test]
fn the_clock_and_the_32k_counter_run_through_a_deep_sleep_wake_and_start_again_at_any_other_reset() {
    for chip in Chip::ALL {
        let mut m = machine_of(chip);
        m.cycles += 240_000;
        set_mode(&mut m, 0x80);
        let at = alarm_in(&mut m, 3_277);
        sleep(&mut m);
        sleep_for_ms(&mut m, 200.0);
        assert_eq!((m.asleep, m.reset_count, m.cycles), (None, 2, 0), "{chip:?}");
        assert!((m.ms() - 110.0).abs() < 0.05, "{chip:?}: {} ms", m.ms());
        assert_eq!((m.ms(), m.wakes[0].ms), (m.elapsed_ms(), m.ms()), "{chip:?}");
        assert_eq!(m.k32_now(), at, "{chip:?}");
        m.cycles += 24_000;
        assert_eq!(m.k32_now(), at + 32, "{chip:?}");
        assert!((m.ms() - 111.0).abs() < 0.05, "{chip:?}");
        m.reset(-1, false).unwrap();
        assert_eq!((m.ms(), m.k32_now()), (0.0, 0), "{chip:?}");
        assert!((m.elapsed_ms() - 111.0).abs() < 0.05, "{chip:?}");
    }
}

#[test]
fn a_run_to_a_time_ends_there_when_the_machine_wakes_from_a_deep_sleep_on_the_way() {
    for chip in Chip::ALL {
        let mut m = machine_of(chip);
        m.flash.mem[..2].copy_from_slice(&crate::isa::to_tc32(HALT).to_le_bytes());
        m.cycles += 240_000;
        set_mode(&mut m, 0x80);
        alarm_in(&mut m, 3_277);
        sleep(&mut m);
        m.run_ms(150.0, &[]).unwrap();
        assert_eq!(m.r[15], 0, "{chip:?}: in the loop at the reset vector");
        assert_eq!((m.asleep, m.reset_count), (None, 2), "{chip:?}");
        assert!((150.0..150.01).contains(&m.ms()), "{chip:?}: at {} ms", m.ms());
        assert!((m.wakes[0].ms - 110.0).abs() < 0.05, "{chip:?}: woke at {} ms", m.wakes[0].ms);
    }
}

#[test]
fn the_jittered_32k_counter_runs_through_a_deep_sleep_wake_too() {
    let mut m = machine_of(Chip::Tlsr8258);
    m.reg_write(0xFFFC, 4, 7).unwrap();
    m.reg_write(0xFFF8, 4, 200).unwrap();
    m.cycles += 240_000;
    set_mode(&mut m, 0x07);
    let at = alarm_in(&mut m, 3_277);
    sleep(&mut m);
    sleep_for_ms(&mut m, 200.0);
    assert_eq!((m.asleep, m.reset_count), (None, 2));
    let after = m.k32_now() as i64 - at as i64;
    assert!(after.abs() <= 1, "{after} ticks after the alarm at {at}");
}

#[test]
fn the_system_timer_stands_in_a_sleep_and_is_set_again_from_the_32k_difference() {
    for chip in Chip::ALL {
        let mut m = machine_of(chip);
        m.reg_write(0x74F, 1, 0x01).unwrap();
        m.cycles += 480_000;
        let per_16_cycles = match chip {
            Chip::Tlsr8258 => m.reg_read(0x750, 2).unwrap(),
            Chip::Tlsr8278 => m.reg_read(0x754, 4).unwrap(),
        };
        assert_eq!(per_16_cycles, CAL_TICKS, "{chip:?}");
        let tick = m.reg_read(0x740, 4).unwrap();
        let before = k32(&mut m);
        alarm_at(&mut m, before.wrapping_add(3_277));
        enable(&mut m, WakeSource::Timer);
        sleep(&mut m);
        sleep_for_ms(&mut m, 200.0);
        assert!(m.asleep.is_none(), "{chip:?}");
        assert_eq!(m.reg_read(0x740, 4).unwrap(), tick, "{chip:?}: the system timer stood");
        let slept = k32(&mut m).wrapping_sub(before);
        m.reg_write(0x740, 4, tick + ((slept * per_16_cycles) >> 4)).unwrap();
        let ideal = (m.ms() * 16_000.0) as i64;
        let now = m.reg_read(0x740, 4).unwrap() as i64;
        assert!((now - ideal).abs() <= 2 * 488 + 1_600, "{chip:?}: system timer {now}, time {ideal}");
        m.cycles += 24_000;
        assert_eq!(m.reg_read(0x740, 4).unwrap() as i64, now + 16_000, "{chip:?}: it runs on");
    }
}

#[test]
fn a_chip_brings_its_own_tables_and_the_chip_names_of_the_environment() {
    let base = Config::env();
    let c58 = base.clone().with_chip(Chip::Tlsr8258);
    let c78 = base.clone().with_chip(Chip::Tlsr8278);
    assert_eq!((c58.chip, c78.chip), (Chip::Tlsr8258, Chip::Tlsr8278));
    assert_eq!(c58.retention_default, 0);
    assert_eq!(
        c58.retention,
        [(0x80u8, 0usize), (0x61, 0x2000), (0x43, 0x4000), (0x07, 0x8000)].map(|(mode, keep)| Retention { mode, keep })
    );
    assert_eq!([0x61u8, 0x43, 0x07, 0x80, 0x00, 0x05].map(|mode| c58.retained(mode)), [0x2000, 0x4000, 0x8000, 0, 0, 0]);
    assert_eq!((c58.analog_kept.len(), c58.suspend_lost.len()), (9, 3));
    assert_eq!((c78.retention_default, c78.retention.len(), c78.analog_kept.len(), c78.suspend_lost.len()), (0x8000, 0, 0, 0));
    assert_eq!(c78.clone().with_chip(Chip::Tlsr8258), c58);
    assert_eq!(c58.clone().with_chip(Chip::Tlsr8278), c78);
    assert!(c58.alarm_reads_back && c78.alarm_reads_back);
    assert_eq!(CHIPS, [("8258", Chip::Tlsr8258), ("8278", Chip::Tlsr8278)]);
    assert_eq!(Chip::ALL, [Chip::Tlsr8258, Chip::Tlsr8278]);
}
