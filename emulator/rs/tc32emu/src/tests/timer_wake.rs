use super::chips::*;
use crate::{Chip, WakeSource};

#[test]
fn the_32k_alarm_wakes_at_its_value_on_either_chip() {
    let tick_ms = 1.0 / 32.768;
    for chip in Chip::ALL {
        let mut m = machine_of(chip);
        for ticks in [1u32, 7, 33, 100, 491] {
            m.cycles += 1234;
            let wake = alarm_in(&mut m, ticks);
            let start = m.ms();
            sleep(&mut m);
            sleep_for_ms(&mut m, 50.0);
            assert!(m.asleep.is_none(), "{chip:?} {ticks} ticks: no wake within 50 ms");
            let slept = m.ms() - start;
            assert!(k32(&mut m).wrapping_sub(wake) < 0x80000000, "{chip:?} {ticks} ticks: awake before the wake value");
            assert_eq!(m.analog[0x44], 0x02, "{chip:?} {ticks} ticks");
            assert!(slept <= ticks as f64 * tick_ms + 1e-6, "{chip:?} {ticks} ticks: slept {slept:.4} ms");
            analog_write(&mut m, 0x44, 0x0F);
            assert_eq!(m.analog[0x44], 0, "{chip:?}: the status is cleared by writing ones");
        }
    }
}

#[test]
fn a_byte_written_to_0x74c_is_the_tick_mode_and_sets_no_alarm() {
    for chip in Chip::ALL {
        let mut m = machine_of(chip);
        m.reg_write(0x74C, 1, 0x02).unwrap();
        assert_eq!(m.regs[0x748] & 0x04, 0x04, "{chip:?}: the system timer interrupt of the tick mode");
        m.reg_write(0x74C, 1, 0x00).unwrap();
        assert_eq!(m.regs[0x748] & 0x04, 0, "{chip:?}");
        enable(&mut m, WakeSource::Timer);
        sleep(&mut m);
        m.run_ms(1000.0, &[]).unwrap();
        assert!(m.asleep.is_some() && m.wakes.is_empty(), "{chip:?}: no alarm was set");
    }
}

#[test]
fn the_alarm_registers_of_one_chip_set_no_alarm_on_the_other() {
    for (chip, other) in [(Chip::Tlsr8258, Chip::Tlsr8278), (Chip::Tlsr8278, Chip::Tlsr8258)] {
        let mut m = machine_of(chip);
        let at = m.k32_now().wrapping_add(33);
        for (o, size, val) in alarm_writes(other, at) {
            m.reg_write(o, size, val).unwrap();
        }
        enable(&mut m, WakeSource::Timer);
        sleep(&mut m);
        sleep_for_ms(&mut m, 50.0);
        assert!(m.asleep.is_some() && m.wakes.is_empty(), "{chip:?} woke by the registers of the {other:?}");
    }
}

#[test]
fn on_the_8258_the_alarm_is_the_word_at_0x754_latched_by_0x74f_bit_3_in_the_manual_write_mode() {
    let latched = |mode: u32, strobe: u32| {
        let mut m = machine_of(Chip::Tlsr8258);
        let at = m.k32_now().wrapping_add(33);
        m.reg_write(0x74C, 1, mode).unwrap();
        m.reg_write(0x754, 4, at).unwrap();
        m.reg_write(0x74F, 1, strobe).unwrap();
        assert_eq!(m.reg_read(0x74F, 1).unwrap() & 0x08, 0, "the busy bit clears itself");
        assert_eq!(m.regs[0x74F] & 0x08, 0);
        m.reg_write(0x74C, 1, 0x20).unwrap();
        enable(&mut m, WakeSource::Timer);
        sleep(&mut m);
        sleep_for_ms(&mut m, 50.0);
        m.asleep.is_none()
    };
    let cases = [(0x2C, 0x08, true), (0x0C, 0x08, true), (0x2C, 0x00, false), (0x28, 0x08, false), (0x24, 0x08, false), (0x20, 0x08, false)];
    for (mode, strobe, wakes) in cases {
        assert_eq!(latched(mode, strobe), wakes, "mode 0x{mode:02x} strobe 0x{strobe:02x}");
    }
}

#[test]
fn on_the_8258_the_latch_leaves_the_system_timer_as_it_was() {
    let mut m = machine_of(Chip::Tlsr8258);
    m.reg_write(0x74F, 1, 0x01).unwrap();
    m.reg_write(0x74F, 1, 0x08).unwrap();
    assert_eq!(m.reg_read(0x74F, 1).unwrap(), 0x02, "running, not busy");
}

#[test]
fn what_the_alarm_word_of_the_8258_reads_is_a_setting() {
    for (reads_back, want) in [(true, 0x1234_5678u32), (false, 0)] {
        let mut m = machine_of(Chip::Tlsr8258);
        m.cfg.alarm_reads_back = reads_back;
        m.reg_write(0x754, 4, 0x1234_5678).unwrap();
        assert_eq!(m.reg_read(0x754, 4).unwrap(), want, "reads back {reads_back}");
    }
}
