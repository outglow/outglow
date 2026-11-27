use std::rc::Rc;

use super::chips::*;
use super::thumb::*;
use crate::{k32_on, Activity, Chip, Config, Flash, FlashTally, Machine, Sleep, Slept, WakeSource, FLASH_MEM, REG_BASE};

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
    let mut m = Machine::with_config(fl, -1, CPI, Config::env().with_chip(Chip::Tlsr8278)).unwrap();
    load(&mut m, &duty_program(), &[(7, DATA), (6, 0)]);
    let table = [REG_BASE + 0x740, REG_BASE + 0x74C, REG_BASE + 0x74B, REG_BASE + 0x6F, WORK_TICKS, PERIOD_32K];
    for (i, v) in table.iter().enumerate() {
        set_sram_u32(&mut m, DATA + 4 * i as u32, *v);
    }
    let ctrl = m.regs[0x74A] as u32 | 0x02;
    m.reg_write(0x74A, 1, ctrl).unwrap();
    enable(&mut m, WakeSource::Timer);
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
    let (sleep, since) = m.sleeping().unwrap();
    assert_eq!(sleep, Sleep::Suspend);
    assert!(since <= m.ms() && m.ms() - since < 990.5, "asleep since {since} ms at {} ms", m.ms());
    wake_now(&mut m);
    assert_eq!(m.sleeping(), None);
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
    let slept: Vec<f64> = m.wakes.iter().map(|w| w.ms - w.from_ms).collect();
    assert!(m.wakes.iter().all(|w| w.sleep == Sleep::Suspend), "{:?}", m.wakes.first());
    assert!(slept.iter().all(|ms| (ms - 990.0).abs() < 0.5), "slept {:?}", &slept[..3]);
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

#[test]
fn a_deep_sleep_counts_apart_from_a_suspend_and_the_totals_outlive_its_reset() {
    for chip in Chip::ALL {
        let mut m = machine_of(chip);
        m.cycles += 24_000;
        alarm_in(&mut m, 3_277);
        sleep(&mut m);
        wake_now(&mut m);
        set_mode(&mut m, 0x80);
        alarm_in(&mut m, 6_554);
        sleep(&mut m);
        let resets = m.reset_count;
        wake_now(&mut m);
        assert_eq!((m.reset_count, m.cycles), (resets + 1, 0), "{chip:?}");
        m.cycles += 12_000;
        let a = m.activity();
        assert_eq!(a.awake_cycles, 36_000, "{chip:?}");
        assert!((a.suspend_ms - 100.0).abs() < 0.05, "{chip:?} suspend {} ms", a.suspend_ms);
        assert!((a.deep_ms - 200.0).abs() < 0.05, "{chip:?} deep {} ms", a.deep_ms);
        assert_eq!(a.wakes, [0, 2, 0, 0], "{chip:?}");
        assert!((m.elapsed_ms() - (a.awake_ms + a.sleep_ms())).abs() < 1e-9, "{chip:?}");
        assert!((m.elapsed_ms() - 301.5).abs() < 0.1, "{chip:?} elapsed {} ms", m.elapsed_ms());
    }
}

#[test]
fn each_wake_source_has_its_own_count() {
    use WakeSource::{Comparator, Core, Pin};
    for chip in Chip::ALL {
        let mut m = machine_of(chip);
        let core: crate::CoreWakeSource = Rc::new(|_: &mut Machine| true);
        m.core_wake_sources.push(core);
        m.lpc_fired = true;
        pin_ready(&mut m, false);
        for (enabled, want) in [
            (&[Comparator][..], [1u32, 0, 0, 0]),
            (&[Core][..], [1, 0, 1, 0]),
            (&[Pin][..], [1, 0, 1, 1]),
            (&[Comparator, Core, Pin][..], [2, 0, 2, 2]),
        ] {
            analog_write(&mut m, 0x26, 0);
            enabled.iter().for_each(|source| enable(&mut m, *source));
            sleep(&mut m);
            m.sleep_until(m.cycles + 100);
            assert!(m.asleep.is_none(), "{chip:?}");
            assert_eq!(m.activity().wakes, want, "{chip:?} sources {enabled:?}");
        }
        let a = m.activity();
        let counts: Vec<u32> = WakeSource::ALL.iter().map(|s| a.wake_count(*s)).collect();
        assert_eq!(counts, [2, 0, 2, 2], "{chip:?}");
    }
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

#[test]
fn each_kind_of_sleep_counts_apart_with_the_32k_clock_running_for_a_timer_or_comparator_wake_and_stopped_for_pads_alone() {
    use WakeSource::{Comparator, Pin, Timer};
    let kinds = [(0x00u8, Sleep::Suspend), (0x80, Sleep::Deep), (0x61, Sleep::Deep8k), (0x43, Sleep::Deep16k), (0x07, Sleep::Deep32k)];
    let sources = [(&[][..], false), (&[Pin][..], false), (&[Timer][..], true), (&[Comparator, Pin][..], true)];
    for (mode, kind) in kinds {
        for (enabled, k32) in sources {
            let mut m = machine_of(Chip::Tlsr8258);
            set_mode(&mut m, mode);
            enabled.iter().for_each(|source| enable(&mut m, *source));
            sleep(&mut m);
            let to = m.cycles + m.cpu_hz * 3 / 1000;
            while m.cycles < to {
                m.sleep_until(to);
            }
            assert!(m.asleep.is_some(), "mode 0x{mode:02x} {enabled:?}");
            let a = m.activity();
            let want = if k32 { Slept { pad_ms: 0.0, k32_ms: 3.0 } } else { Slept { pad_ms: 3.0, k32_ms: 0.0 } };
            for other in Sleep::ALL {
                let have = a.slept_in(other);
                assert_eq!(have, if other == kind { want } else { Slept::default() }, "mode 0x{mode:02x} {enabled:?}: {other:?}");
            }
            let deep = if kind == Sleep::Suspend { (3.0, 0.0) } else { (0.0, 3.0) };
            assert_eq!((a.suspend_ms, a.deep_ms), deep, "mode 0x{mode:02x}");
            assert_eq!(a.slept_in(kind).ms(), 3.0);
        }
    }
}

#[test]
fn a_deep_sleep_is_named_by_the_sram_its_mode_keeps() {
    assert_eq!(Sleep::of(0x00, 0x8000), Sleep::Suspend);
    let kept = [(0, Sleep::Deep), (1, Sleep::Deep8k), (0x2000, Sleep::Deep8k), (0x2001, Sleep::Deep16k), (0x4000, Sleep::Deep16k)];
    for (bytes, sleep) in kept.into_iter().chain([(0x4001, Sleep::Deep32k), (0x8000, Sleep::Deep32k), (0x20000, Sleep::Deep32k)]) {
        assert_eq!(Sleep::of(0x80, bytes), sleep, "{bytes:#x} kept");
    }
    assert!(!k32_on(Chip::Tlsr8258, 0x30) && k32_on(Chip::Tlsr8258, 0x40) && k32_on(Chip::Tlsr8258, 0x80));
    assert!(!k32_on(Chip::Tlsr8278, 0x18) && k32_on(Chip::Tlsr8278, 0x20) && k32_on(Chip::Tlsr8278, 0x80));
}
