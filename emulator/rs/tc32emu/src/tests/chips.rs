use crate::{Chip, Config, Flash, Machine, WakeSource, FLASH_MEM};

pub const PIN: u8 = 0x08;

pub fn machine_of(chip: Chip) -> Machine {
    let mut fl = Flash::new(FLASH_MEM);
    fl.mem[8] = 0x4B;
    Machine::with_config(fl, -1, 1, Config::env().with_chip(chip)).unwrap()
}

pub fn analog_write(m: &mut Machine, addr: u8, val: u8) {
    for (o, v) in [(0xB8, addr), (0xB9, val), (0xBA, 0x60), (0xBA, 0x00)] {
        m.reg_write(o, 1, v as u32).unwrap();
    }
}

pub fn analog_read(m: &mut Machine, addr: u8) -> u8 {
    m.reg_write(0xB8, 1, addr as u32).unwrap();
    m.reg_write(0xBA, 1, 0x40).unwrap();
    let v = m.reg_read(0xB9, 1).unwrap() as u8;
    m.reg_write(0xBA, 1, 0x00).unwrap();
    v
}

pub fn enable(m: &mut Machine, source: WakeSource) {
    let sources = analog_read(m, 0x26) | m.cfg.chip.wake_enable(source);
    analog_write(m, 0x26, sources);
}

pub fn pin_ready(m: &mut Machine, wake_on_low: bool) {
    analog_write(m, 0x27, PIN);
    analog_write(m, 0x21, if wake_on_low { PIN } else { 0 });
    let pulls = analog_read(m, 0x0E);
    analog_write(m, 0x0E, (pulls & !(3 << 6)) | (1 << 6));
}

pub fn k32(m: &mut Machine) -> u32 {
    match m.cfg.chip {
        Chip::Tlsr8258 => u32::from_le_bytes([0x40, 0x41, 0x42, 0x43].map(|addr| analog_read(m, addr))),
        Chip::Tlsr8278 => m.reg_read(0x750, 4).unwrap(),
    }
}

pub fn alarm_writes(chip: Chip, at: u32) -> Vec<(usize, usize, u32)> {
    match chip {
        Chip::Tlsr8258 => vec![(0x74C, 1, 0x2C), (0x754, 4, at), (0x74F, 1, 0x08), (0x74C, 1, 0x20)],
        Chip::Tlsr8278 => vec![(0x74C, 4, at), (0x74B, 1, 0x08)],
    }
}

pub fn alarm_at(m: &mut Machine, at: u32) {
    for (o, size, val) in alarm_writes(m.cfg.chip, at) {
        m.reg_write(o, size, val).unwrap();
    }
}

pub fn alarm_in(m: &mut Machine, ticks: u32) -> u32 {
    let at = k32(m).wrapping_add(ticks);
    alarm_at(m, at);
    enable(m, WakeSource::Timer);
    at
}

pub fn set_mode(m: &mut Machine, mode: u8) {
    analog_write(m, 0x7E, mode);
}

pub fn sleep(m: &mut Machine) {
    m.reg_write(0x6F, 1, 0x81).unwrap();
    assert!(m.asleep.is_some());
}

pub fn sleep_for_ms(m: &mut Machine, ms: f64) {
    let end = m.cycles + (ms * m.cpu_hz as f64 / 1000.0).round() as i64;
    while m.asleep.is_some() && m.cycles < end {
        m.sleep_until(end);
    }
}
