use super::chips::*;
use super::thumb::*;
use crate::{Chip, Machine, Retention, WakeSource, RETENTION_32K, SRAM_BASE};

const DEEP: u8 = 0x80;

fn keeps_32k(chip: Chip) -> u8 {
    match chip {
        Chip::Tlsr8258 => 0x07,
        Chip::Tlsr8278 => 0x04,
    }
}

fn pin_sleeper(chip: Chip, mode: u8, wake_on_low: bool) -> Machine {
    let mut m = machine_of(chip);
    set_mode(&mut m, mode);
    pin_ready(&mut m, wake_on_low);
    m
}

#[test]
fn suspend_wakes_on_a_matching_gpio_level_and_reports_it_in_analog_0x44() {
    for chip in Chip::ALL {
        let mut m = pin_sleeper(chip, 0, false);
        enable(&mut m, WakeSource::Pin);
        sleep(&mut m);
        let rc = m.reset_count;
        m.sleep_until(m.cycles + 100_000);
        assert!(m.asleep.is_none(), "{chip:?}");
        assert_eq!(m.analog[0x44], 0x08, "{chip:?}");
        assert_eq!(m.reset_count, rc, "{chip:?}: a suspend wake resumes without a reboot");
    }
}

#[test]
fn suspend_without_a_matching_source_stays_asleep() {
    for chip in Chip::ALL {
        let mut m = pin_sleeper(chip, 0, true);
        enable(&mut m, WakeSource::Pin);
        sleep(&mut m);
        m.sleep_until(m.cycles + 100_000);
        assert!(m.asleep.is_some(), "{chip:?}");
    }
}

#[test]
fn a_gpio_level_without_the_wake_enable_does_not_wake() {
    for chip in Chip::ALL {
        let mut m = pin_sleeper(chip, 0, false);
        sleep(&mut m);
        m.sleep_until(m.cycles + 100_000);
        assert!(m.asleep.is_some(), "{chip:?}");
    }
}

#[test]
fn deep_sleep_wake_reboots_and_keeps_the_wake_status() {
    for chip in Chip::ALL {
        let mut m = pin_sleeper(chip, DEEP, false);
        enable(&mut m, WakeSource::Pin);
        m.r[15] = CODE + 0x200;
        sleep(&mut m);
        let rc = m.reset_count;
        m.sleep_until(m.cycles + 100_000);
        assert!(m.asleep.is_none(), "{chip:?}");
        assert_eq!((m.reset_count, m.r[15]), (rc + 1, 0), "{chip:?}");
        assert_eq!(m.analog[0x44], 0x08, "{chip:?}");
    }
}

#[test]
fn deep_sleep_keeps_the_first_32k_of_sram_and_clears_the_rest() {
    for chip in Chip::ALL {
        let mut m = pin_sleeper(chip, keeps_32k(chip), false);
        enable(&mut m, WakeSource::Pin);
        m.flash.mem[0x0C..0x10].copy_from_slice(&[0x10, 0, 0, 0]);
        set_sram_u32(&mut m, SRAM_BASE + 0x7FFC, 0x1234_5678);
        set_sram_u32(&mut m, SRAM_BASE + 0x8000, 0x9ABC_DEF0);
        sleep(&mut m);
        m.sleep_until(m.cycles + 100_000);
        assert_eq!(sram_u32(&m, SRAM_BASE + 0x7FFC), 0x1234_5678, "{chip:?}");
        assert_eq!(sram_u32(&m, SRAM_BASE + 0x8000), 0, "{chip:?}");
    }
}

#[test]
fn low_power_comparator_wakes_only_when_enabled_and_fired() {
    for chip in Chip::ALL {
        for (enabled, fired, wakes) in [(true, true, true), (true, false, false), (false, true, false)] {
            let mut m = machine_of(chip);
            set_mode(&mut m, 0);
            if enabled {
                enable(&mut m, WakeSource::Comparator);
            }
            m.lpc_fired = fired;
            sleep(&mut m);
            m.sleep_until(m.cycles + 100_000);
            assert_eq!(m.asleep.is_none(), wakes, "{chip:?} enabled {enabled} fired {fired}");
            assert_eq!(m.analog[0x44] & 0x01 != 0, wakes, "{chip:?} status bit, enabled {enabled} fired {fired}");
        }
    }
}

fn kept_after_deep_sleep(m: &mut Machine, mode: u8) -> usize {
    m.flash.mem[0x0C..0x10].copy_from_slice(&[0x10, 0, 0, 0]);
    m.sram.fill(0xA5);
    set_mode(m, mode);
    pin_ready(m, false);
    enable(m, WakeSource::Pin);
    sleep(m);
    m.sleep_until(m.cycles + 100_000);
    assert!(m.asleep.is_none(), "mode 0x{:02x}: no wake", mode);
    m.sram.iter().rposition(|b| *b == 0xA5).map_or(0, |i| i + 1)
}

#[test]
fn on_the_8278_every_deep_sleep_mode_keeps_32k() {
    let mut m = machine_of(Chip::Tlsr8278);
    assert_eq!((m.cfg.retention_default, m.cfg.retention.len()), (RETENTION_32K, 0));
    for mode in [0x01u8, 0x02, 0x04, 0x0C, 0x80, 0xFF] {
        assert_eq!(kept_after_deep_sleep(&mut m, mode), 0x8000, "mode 0x{:02x}", mode);
    }
}

#[test]
fn on_the_8258_each_retention_mode_keeps_its_lowest_blocks_and_plain_deep_sleep_nothing() {
    let mut m = machine_of(Chip::Tlsr8258);
    for (mode, keep) in [(0x80u8, 0usize), (0x61, 0x2000), (0x43, 0x4000), (0x07, 0x8000), (0x05, 0), (0xFF, 0)] {
        assert_eq!(kept_after_deep_sleep(&mut m, mode), keep, "mode 0x{:02x}", mode);
    }
}

#[test]
fn each_row_of_the_retention_table_decides_what_its_mode_keeps() {
    let rows = [
        Retention { mode: 0x01, keep: 0 },
        Retention { mode: 0x02, keep: 0x4000 },
        Retention { mode: 0x03, keep: 0x8000 },
        Retention { mode: 0x04, keep: 0x20000 },
    ];
    for chip in Chip::ALL {
        let mut m = machine_of(chip);
        m.cfg.retention = rows.to_vec();
        m.cfg.retention_default = 0x1000;
        let size = m.sram.len();
        for row in rows {
            assert_eq!(kept_after_deep_sleep(&mut m, row.mode), row.keep.min(size), "{chip:?} mode 0x{:02x}", row.mode);
        }
        assert_eq!(kept_after_deep_sleep(&mut m, 0x05), 0x1000, "{chip:?}: a mode without a row");
    }
}

#[test]
fn suspend_keeps_all_of_sram_whatever_the_table_says() {
    for chip in Chip::ALL {
        let mut m = machine_of(chip);
        m.cfg.retention_default = 0;
        m.cfg.retention.clear();
        let size = m.sram.len();
        assert_eq!(kept_after_deep_sleep(&mut m, 0), size, "{chip:?}");
    }
}

#[test]
fn a_sleeping_machine_run_to_a_time_stops_at_the_first_cycle_there_however_the_run_is_cut() {
    let target = 123.4567;
    let first = (target * 24_000.0f64).ceil() as i64;
    for steps in [&[target][..], &[0.3, 50.0, 123.4, target][..], &[100.00001, 123.45669, target][..]] {
        let mut m = machine();
        m.reg_write(0x6F, 1, 0x81).unwrap();
        for to in steps {
            m.run_ms(*to, &[]).unwrap();
        }
        assert!(m.asleep.is_some());
        assert_eq!(m.cycles, first, "steps {:?}", steps);
        m.run_ms(target, &[]).unwrap();
        assert_eq!(m.cycles, first, "already there");
    }
}

#[test]
fn an_awake_machine_run_to_a_time_goes_a_cycle_past_it_as_before() {
    let mut m = machine();
    put(&mut m, CODE, &[HALT]);
    m.r[15] = CODE;
    m.run_ms(1.0, &[]).unwrap();
    assert_eq!(m.cycles, 24_032);
}
