use std::rc::Rc;

use super::thumb::*;
use crate::{Activity, Flash, FlashTally, Machine, WakeSource, FLASH_MEM, REG_BASE};

const WORK_TICKS: u32 = 160_000;
const PERIOD_32K: u32 = 32_768;
const CPI: i64 = 8;
const CHECK: i64 = 32;

fn duty_program() -> Vec<u16> {
    let mut a = Asm::new();
    a.label("period")
        .ops(&[ldr_imm(1, 7, 0), ldr_imm(2, 1, 0), ldr_imm(3, 7, 4)])
        .label("work")
        .ops(&[ldr_imm(0, 1, 0), sub_rrr(0, 0, 2), alu(CMP, 0, 3)])
        .bc(CC, "work")
        .ops(&[
            ldr_imm(0, 7, 5),
            add_rrr(6, 6, 0),
            ldr_imm(1, 7, 1),
            str_imm(6, 1, 0),
            ldr_imm(1, 7, 2),
            mov_imm(0, 0x08),
            strb_imm(0, 1, 0),
            ldr_imm(1, 7, 3),
            mov_imm(0, 0x81),
            strb_imm(0, 1, 0),
        ])
        .b("period");
    a.finish()
}

fn duty_machine() -> Machine {
    let mut fl = Flash::new(FLASH_MEM);
    fl.mem[8] = 0x4B;
    let mut m = Machine::new(fl, -1, CPI).unwrap();
    load(&mut m, &duty_program(), &[(7, DATA), (6, 0)]);
    let table = [REG_BASE + 0x740, REG_BASE + 0x74C, REG_BASE + 0x74B, REG_BASE + 0x6F, WORK_TICKS, PERIOD_32K];
    for (i, v) in table.iter().enumerate() {
        set_sram_u32(&mut m, DATA + 4 * i as u32, *v);
    }
    let ctrl = m.regs[0x74A] as u32 | 0x02;
    m.reg_write(0x74A, 1, ctrl).unwrap();
    m.analog[0x26] = 0x20;
    m
}

fn run_sliced(m: &mut Machine, total_ms: i64, slice_cycles: i64) {
    let end = total_ms * m.cpu_hz / 1000;
    while m.cycles < end {
        let to = end.min(m.cycles + slice_cycles);
        m.run(to, &[], CHECK).unwrap();
    }
}

fn wake_now(m: &mut Machine) {
    while m.asleep.is_some() {
        m.sleep_until(m.cycles + 1);
    }
}

#[test]
fn a_program_working_10_ms_of_every_second_is_awake_one_second_in_a_hundred() {
    let mut m = duty_machine();
    run_sliced(&mut m, 100_000, i64::MAX / 2);
    wake_now(&mut m);
    let a = m.activity();
    let step = CHECK * CPI;
    assert!((a.awake_cycles - 24_000_000).abs() <= 100 * step, "awake cycles {}", a.awake_cycles);
    assert!((a.sleep_ms() - 99_000.0).abs() <= 1.0, "asleep {} ms", a.sleep_ms());
    assert_eq!((a.suspend_ms, a.deep_ms, a.stall_ms), (a.sleep_ms(), 0.0, 0.0));
    assert_eq!(a.awake_ms, a.awake_cycles as f64 / 24_000.0);
    assert!((a.awake_ms + a.sleep_ms() - m.elapsed_ms()).abs() < 1e-6);
    assert_eq!(a.wakes, [0, 100, 0, 0]);
    assert_eq!(a.wake_count(WakeSource::Timer), 100);
    assert_eq!(m.wakes.len(), 100);
    assert!(m.wakes.iter().all(|w| w.status == WakeSource::Timer.status()));
}

#[test]
fn the_totals_do_not_depend_on_how_the_run_is_cut_into_steps() {
    let totals = |slice_cycles: i64| -> Activity {
        let mut m = duty_machine();
        run_sliced(&mut m, 5_000, slice_cycles);
        wake_now(&mut m);
        m.activity()
    };
    let whole = totals(i64::MAX / 2);
    assert_eq!(whole.wake_count(WakeSource::Timer), 5);
    for slice_cycles in [2_400, 175_201, 24_000_000] {
        assert_eq!(totals(slice_cycles), whole, "slices of {} cycles", slice_cycles);
    }
}

#[test]
fn reading_the_totals_does_not_change_them_and_a_reset_of_the_totals_starts_from_zero() {
    let mut m = duty_machine();
    run_sliced(&mut m, 2_500, 240_000);
    let a = m.activity();
    assert_eq!(m.activity(), a);
    assert!(a.awake_cycles > 0 && a.suspend_ms > 0.0 && a.wakes[1] == 2);
    let before = m.elapsed_ms();
    m.reset_activity();
    assert_eq!(m.activity(), Activity::default());
    assert_eq!(m.elapsed_ms(), before);
    m.cycles += 48_000;
    let a = m.activity();
    assert_eq!((a.awake_cycles, a.awake_ms), (48_000, 2.0));
}

#[test]
fn cycles_at_another_cpu_clock_count_the_time_they_took() {
    let mut m = machine();
    m.cycles += 24_000;
    m.reg_write(0x66, 1, 0x20).unwrap();
    assert_eq!(m.cpu_hz, 48_000_000);
    m.cycles += 24_000;
    let a = m.activity();
    assert_eq!((a.awake_cycles, a.awake_ms), (48_000, 1.5));
    assert_eq!(m.elapsed_ms(), 1.5);
}

#[test]
fn a_stall_is_neither_awake_nor_asleep() {
    let mut m = machine();
    m.cycles += 1_000;
    m.reg_write(0x78, 4, 0).unwrap();
    m.reg_write(0x6F, 1, 0x80).unwrap();
    let to = m.cycles + 48_000;
    m.stall_until(to).unwrap();
    let a = m.activity();
    assert_eq!((a.awake_cycles, a.stall_ms, a.sleep_ms()), (1_000, 2.0, 0.0));
}

fn alarm_in(m: &mut Machine, ticks: u32) {
    let at = m.reg_read(0x750, 4).unwrap().wrapping_add(ticks);
    m.reg_write(0x74C, 4, at).unwrap();
    m.reg_write(0x74B, 1, 0x08).unwrap();
    m.analog[0x26] = 0x20;
}

fn set_mode(m: &mut Machine, mode: u8) {
    m.reg_write(0xB8, 1, 0x7E).unwrap();
    m.reg_write(0xB9, 1, mode as u32).unwrap();
    m.reg_write(0xBA, 1, 0x60).unwrap();
}

#[test]
fn a_deep_sleep_counts_apart_from_a_suspend_and_the_totals_outlive_its_reset() {
    let mut m = machine();
    m.cycles += 24_000;
    alarm_in(&mut m, 3_277);
    m.reg_write(0x6F, 1, 0x81).unwrap();
    wake_now(&mut m);
    set_mode(&mut m, 0x04);
    alarm_in(&mut m, 6_554);
    m.reg_write(0x6F, 1, 0x81).unwrap();
    let resets = m.reset_count;
    wake_now(&mut m);
    assert_eq!((m.reset_count, m.cycles), (resets + 1, 0));
    m.cycles += 12_000;
    let a = m.activity();
    assert_eq!(a.awake_cycles, 36_000);
    assert!((a.suspend_ms - 100.0).abs() < 0.05, "suspend {} ms", a.suspend_ms);
    assert!((a.deep_ms - 200.0).abs() < 0.05, "deep {} ms", a.deep_ms);
    assert_eq!(a.wakes, [0, 2, 0, 0]);
    assert!((m.elapsed_ms() - (a.awake_ms + a.sleep_ms())).abs() < 1e-9);
    assert!((m.elapsed_ms() - 301.5).abs() < 0.1 && m.ms() == 0.5, "elapsed {} ms, since reset {} ms", m.elapsed_ms(), m.ms());
}

#[test]
fn each_wake_source_has_its_own_count() {
    let mut m = machine();
    let pin_ready = |m: &mut Machine| {
        m.analog[0x27] = 0x08;
        m.analog[0x21] &= !0x08;
        m.analog[0x0E] = (m.analog[0x0E] & !(3 << 6)) | (1 << 6);
    };
    let core: crate::CoreWakeSource = Rc::new(|_: &mut Machine| true);
    m.core_wake_sources.push(core);
    m.lpc_fired = true;
    pin_ready(&mut m);
    for (enabled, want) in [
        (0x80u8, [1u32, 0, 0, 0]),
        (0x10, [1, 0, 1, 0]),
        (0x08, [1, 0, 1, 1]),
        (0x98, [2, 0, 2, 2]),
    ] {
        m.analog[0x26] = enabled;
        m.reg_write(0x6F, 1, 0x81).unwrap();
        m.sleep_until(m.cycles + 100);
        assert!(m.asleep.is_none());
        assert_eq!(m.activity().wakes, want, "sources 0x{:02x}", enabled);
    }
    let a = m.activity();
    let counts: Vec<u32> = WakeSource::ALL.iter().map(|s| a.wake_count(*s)).collect();
    assert_eq!(counts, [2, 0, 2, 2]);
    let bits: Vec<u8> = WakeSource::ALL.iter().map(|s| s.status()).collect();
    assert_eq!(bits, [0x01, 0x02, 0x04, 0x08]);
}

#[test]
fn the_sleep_hook_sees_every_step_of_a_sleep_and_may_shorten_it() {
    let mut m = machine();
    m.cycles += 500;
    m.reg_write(0x6F, 1, 0x81).unwrap();
    let c0 = m.cycles;
    m.sleep_until(c0 + 1_000_000);
    assert_eq!(m.cycles - c0, 24_000, "a millisecond at a time without a hook");
    let seen = Rc::new(std::cell::Cell::new(0i64));
    let s = seen.clone();
    m.sleep_hook = Some(Rc::new(move |_: &mut Machine, left: i64| {
        s.set(left);
        left.min(100)
    }));
    let c1 = m.cycles;
    m.sleep_until(c1 + 5_000);
    assert_eq!((seen.get(), m.cycles - c1), (5_000, 100));
    m.sleep_hook = Some(Rc::new(|_: &mut Machine, _: i64| 0));
    let c2 = m.cycles;
    m.sleep_until(c2 + 5_000);
    assert_eq!(m.cycles - c2, 1, "a sleep always moves on");
    assert_eq!(m.activity().suspend_ms, 24_101.0 / 24_000.0);
}

fn spi(m: &mut Machine, data: &[u8]) {
    m.flash_select(true).unwrap();
    for b in data {
        m.flash_clock(*b).unwrap();
    }
    m.flash_select(false).unwrap();
}

fn wait_us(m: &mut Machine, us: i64) {
    m.cycles += us * m.cpu_hz / 1_000_000;
}

#[test]
fn flash_programs_and_erases_are_counted_with_the_time_the_part_is_busy() {
    let mut m = machine();
    m.flash.tpp_us = 1_600;
    m.flash.tse_us = 150_000;
    m.flash.tbe32_us = 500_000;
    m.flash.tbe64_us = 800_000;
    assert_eq!(m.activity().flash, FlashTally::default());
    for data in [&[0x12u8, 0x34, 0x56][..], &[0x78][..]] {
        spi(&mut m, &[0x06]);
        let mut cmd = vec![0x02, 0x04, 0x00, 0x00];
        cmd.extend_from_slice(data);
        spi(&mut m, &cmd);
        wait_us(&mut m, 2_000);
    }
    for (cmd, busy_us) in [(0x20u8, 150_000i64), (0x52, 500_000), (0xD8, 800_000)] {
        spi(&mut m, &[0x06]);
        spi(&mut m, &[cmd, 0x05, 0x00, 0x00]);
        wait_us(&mut m, busy_us + 1_000);
    }
    let want = FlashTally { programs: 2, program_bytes: 4, program_us: 3_200, erases: 3, erase_us: 1_450_000 };
    assert_eq!(m.activity().flash, want);
    spi(&mut m, &[0x06]);
    spi(&mut m, &[0xC7]);
    assert_eq!(m.activity().flash, FlashTally { erases: 4, ..want });
    spi(&mut m, &[0x02, 0x04, 0x00, 0x00, 0x00]);
    assert_eq!(m.activity().flash, FlashTally { erases: 4, ..want }, "a program without write enable");
    m.reset_activity();
    assert_eq!(m.activity().flash, FlashTally::default());
}
