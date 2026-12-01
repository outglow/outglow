use super::*;
use crate::sim::{self, Op};

const CAL: u16 = 7_812;
const K32_START: u32 = 0x0001_0000;
const PD: usize = 0x598;
const PA: usize = 0x580;
const SLEEP: Op = Op::W8(reg::PWDN_CTRL, reg::PWDN_SLEEP);

#[derive(Clone, Copy)]
enum Woken {
    AtAlarm,
    After(u32, u8),
}

fn k32_of(c: &sim::Chip) -> u32 {
    u32::from_le_bytes([c.analog(0x40), c.analog(0x41), c.analog(0x42), c.analog(0x43)])
}

fn set_k32(c: &mut sim::Chip, v: u32) {
    for (i, b) in v.to_le_bytes().iter().enumerate() {
        c.set_analog(0x40 + i as u8, *b);
    }
}

fn press(pd7: bool, pa1: bool) {
    sim::with(|c| {
        c.poke8(PD, if pd7 { 0x00 } else { 0x80 });
        c.poke8(PA, if pa1 { 0x00 } else { 0x02 });
    });
}

fn chip(woken: Woken, pending: u8) {
    press(false, false);
    sim::with(|c| {
        c.poke8(reg::CAL_32K, CAL as u8);
        c.poke8(reg::CAL_32K + 1, (CAL >> 8) as u8);
        set_k32(c, K32_START);
        let mut alarm = 0u32;
        c.on(move |c, op| match op {
            Op::W8(reg::SYSTEM_TICK_CTRL, TICK_LATCH) => c.poke8(reg::SYSTEM_TICK_CTRL, 0),
            Op::W32(reg::ALARM_32K, w) => alarm = w,
            Op::W32(reg::SYSTEM_TICK, t) => c.tick = t,
            Op::W8(reg::ANA_CTRL, 0x60) if c.peek8(reg::ANA_ADDR) == STATUS => c.set_analog(STATUS, pending),
            SLEEP => {
                let (to, st) = match woken {
                    Woken::AtAlarm => (alarm, ST_TIMER),
                    Woken::After(counts, st) => (k32_of(c).wrapping_add(counts), st),
                };
                set_k32(c, to);
                c.set_analog(STATUS, st);
            }
            _ => {}
        });
    });
}

fn log() -> Vec<Op> {
    sim::with(|c| c.log.clone())
}

fn sleeps() -> usize {
    log().iter().filter(|o| **o == SLEEP).count()
}

fn analog(ops: &[Op]) -> Vec<(u8, u8)> {
    ops.iter().filter_map(|o| match *o {
        Op::AnaW(a, v) => Some((a, v)),
        _ => None,
    }).collect()
}

fn last_w8(ops: &[Op], reg: usize) -> Option<u8> {
    ops.iter().rev().find_map(|o| match *o {
        Op::W8(r, v) if r == reg => Some(v),
        _ => None,
    })
}

fn alarms(ops: &[Op]) -> Vec<u32> {
    ops.iter().filter_map(|o| match *o {
        Op::W32(reg::ALARM_32K, w) => Some(w),
        _ => None,
    }).collect()
}

fn hal() -> Tc32Hal {
    let hal = Tc32Hal::new();
    radio::receiver(false);
    hal
}

#[test]
fn the_vendor_arithmetic_of_the_32k_clock() {
    assert_eq!(alarm(100, 16_000_000, 8_000), 100 + 32_000);
    assert_eq!(alarm(u32::MAX, 16 * 8_000, 8_000), 255);
    assert_eq!(alarm(0, 249, 8_000), 0);
    assert_eq!(alarm(0, 250, 8_000), 1);
    assert_eq!(alarm(0, 3_200_000_000, 7_812), 6_554_019);
    assert_eq!(slept(0, 32_000, 8_000), 16_000_000);
    assert_eq!(slept(u32::MAX - 1, 30, 7_812), 32 * 7_812 / 16);
    assert_eq!(slept(0, 6_553_600, 7_812), 3_199_795_200);
    assert_eq!(slept(0, 15, 7_812), 7_323);
    assert_eq!(delays(8_000), (0x77, 0xef));
    assert_eq!(delays(7_812), (0x77, 0xef));
    assert_eq!(delays(16_000), (0x7b, 0xf7));
    assert_eq!(delays(7_400), (0x76, 0xee), "64 000 / 7 400 is 8.6: 9, to the nearest");
    assert_eq!(delays(7_700), (0x77, 0xee), "128 000 / 7 700 is 16.6: 17, to the nearest");
    assert_eq!([power_down(&SUSPEND, sources(Some(0))), power_down(&SUSPEND, sources(None))], [0x9e, 0x9f]);
    assert_eq!([power_down(&RETENTION, sources(Some(0))), power_down(&RETENTION, sources(None))], [0x5e, 0x5f]);
    assert_eq!([sources(Some(7)), sources(None)], [0x50, 0x10]);
    assert_eq!([mode(Depth::Light).sleep, mode(Depth::Deep).sleep], [0x00, 0x07]);
    assert_eq!([SUSPEND.early_us, RETENTION.early_us], [1_365, 1_100]);
    assert_eq!(CLOCK_ERROR_PPM, 128);
}

#[test]
fn the_32k_calibration_is_read_again_until_it_is_not_0() {
    let _s = sim::session();
    let mut reads = 0;
    sim::with(|c| {
        c.on(move |c, op| {
            if matches!(op, Op::R16(reg::CAL_32K, _)) {
                reads += 1;
                if reads == 2 {
                    c.poke8(reg::CAL_32K, CAL as u8);
                    c.poke8(reg::CAL_32K + 1, (CAL >> 8) as u8);
                }
            }
        })
    });
    assert_eq!(calibration(), CAL as u32);
    assert_eq!(log().iter().filter(|o| matches!(o, Op::R16(reg::CAL_32K, _))).count(), 3, "twice 0, then the count");
}

#[test]
fn a_light_sleep_arms_the_alarm_and_the_pins_switches_the_radio_off_and_suspends_until_the_deadline() {
    let _s = sim::session();
    chip(Woken::AtAlarm, 0);
    sim::with(|c| c.poke8(reg::CLK_SEL, reg::CLK_SEL_48M_CRYSTAL));
    let mut hal = hal();
    let until = hal.now_ms().wrapping_add(1_000);
    let at = log().len();
    assert_eq!(hal.sleep(Some(until), Depth::Light), Wake::Timer);
    let ops = log()[at..].to_vec();
    let stop = ops.iter().position(|o| *o == SLEEP).unwrap();
    let (before, after) = ops.split_at(stop);
    assert_eq!(sleeps(), 1);
    assert_eq!((last_w8(before, 0xf02), last_w8(before, 0x428)), (Some(0x45), Some(0xe0)), "the radio off before the sleep");
    let a = analog(before);
    let pins: Vec<(u8, u8)> = a.iter().copied().filter(|(r, _)| [0x21, 0x24, 0x27, 0x2a].contains(r)).collect();
    assert_eq!(pins, [(0x24, 0x80), (0x2a, 0x80), (0x21, 0x02), (0x27, 0x02)], "PD7 and PA1 wake on a low level");
    let entry = a.iter().position(|w| *w == (SOURCES, 0x50)).unwrap();
    assert_eq!(
        a[entry..].to_vec(),
        [(0x26, 0x50), (0x44, 0x0f), (0x04, 0x48), (0x7e, 0x00), (0x2b, 0x5e), (0x2c, 0x9e), (0x07, 0x04), (0x7f, 0x01), (0x20, 0x77), (0x1f, 0xef), (0x34, 0x87), (0x82, 0x0c)]
    );
    let w = alarms(before);
    let ticks = 1_000 * TICKS_PER_MS - SUSPEND.early_us * reg::TICKS_PER_US;
    let nominal = ((ticks as u64 * 16 + CAL as u64 / 2) / CAL as u64) as u32;
    let counts = w[0].wrapping_sub(K32_START);
    assert!(w.len() == 1 && counts <= nominal && nominal - counts <= 2, "the alarm {counts} counts ahead, {nominal} for {ticks} ticks");
    let timer: Vec<Op> = before.iter().copied().filter(|o| matches!(o, Op::W8(reg::SYSTEM_TICK_MODE, _) | Op::W8(reg::SYSTEM_TICK_CTRL, _) | Op::W32(reg::ALARM_32K, _))).collect();
    assert_eq!(timer, [Op::W8(reg::SYSTEM_TICK_MODE, 0x2c), Op::W32(reg::ALARM_32K, w[0]), Op::W8(reg::SYSTEM_TICK_CTRL, 0x08), Op::W8(reg::SYSTEM_TICK_MODE, 0x20)]);
    assert_eq!(last_w8(before, reg::CLK_SEL), Some(0x00));
    assert_eq!((last_w8(before, reg::PM_602), last_w8(before, reg::MSPI_PADS)), (Some(0x08), Some(0x00)));
    let mspi: Vec<u8> = ops.iter().filter_map(|o| match *o {
        Op::W8(reg::MSPI_DATA, b) => Some(b),
        _ => None,
    }).collect();
    assert_eq!(mspi, [0xb9, 0xab], "the flash in deep power-down through the sleep");
    assert_eq!(analog(after)[..2].to_vec(), [(0x82, 0x64), (0x34, 0x80)]);
    let tick_at = after.iter().position(|o| matches!(o, Op::W32(reg::SYSTEM_TICK, _))).unwrap();
    assert_eq!(after[tick_at + 1..tick_at + 4].to_vec(), [Op::W8(reg::SYSTEM_TICK_MODE, 0x00), Op::W8(reg::SYSTEM_TICK_MODE, 0x92), Op::W8(reg::SYSTEM_TICK_CTRL, 0x01)]);
    assert_eq!((last_w8(after, reg::CLK_SEL), last_w8(after, reg::MSPI_PADS)), (Some(reg::CLK_SEL_48M_CRYSTAL), Some(0x0f)));
    assert!(after.iter().any(|o| matches!(o, Op::W16(0xc08, _))), "the radio set up again after the suspend");
    let now = hal.now_ms();
    assert!(due(now, until) && now.wrapping_sub(until) <= 1, "woken at {now} for {until}");
}

#[test]
fn the_clock_after_a_sleep_has_moved_on_by_the_32k_count() {
    let _s = sim::session();
    chip(Woken::After(32_768 * 3, ST_PAD), 0);
    let mut hal = hal();
    let start = hal.now_ms();
    press(true, false);
    assert_eq!(hal.sleep(Some(start.wrapping_add(60_000)), Depth::Light), Wake::Input(0));
    let ms = hal.now_ms().wrapping_sub(start);
    let expected = slept(0, 32_768 * 3, CAL as u32) / TICKS_PER_MS;
    assert!(ms >= expected && ms <= expected + 1, "{ms} ms after 3 s of the 32 k clock ({expected})");
}

#[test]
fn a_pad_wake_is_the_input_of_the_pin_at_its_level_and_a_held_pin_wakes_again_only_when_released() {
    let _s = sim::session();
    chip(Woken::After(1_000, ST_PAD), 0);
    let mut hal = hal();
    let until = hal.now_ms().wrapping_add(10_000);
    press(false, true);
    assert_eq!(hal.sleep(Some(until), Depth::Light), Wake::Input(1));
    let at = log().len();
    press(true, true);
    assert_eq!(hal.sleep(Some(until), Depth::Light), Wake::Input(0), "PD7 pressed beside the held PA1");
    let polarity = |at: usize| -> Vec<(u8, u8)> { analog(&log()[at..]).into_iter().filter(|(r, _)| [0x21, 0x24].contains(r)).collect() };
    assert_eq!(polarity(at), [(0x24, 0x80), (0x21, 0x00)], "the held PA1 armed for its release");
    let at = log().len();
    let slept_before = sleeps();
    press(false, false);
    let until = hal.now_ms().wrapping_add(200);
    assert_eq!(hal.sleep(Some(until), Depth::Light), Wake::Timer, "the releases woke it and it slept on");
    assert!(sleeps() - slept_before >= 2);
    let p = polarity(at);
    assert_eq!(p[..4].to_vec(), [(0x24, 0x00), (0x21, 0x00), (0x24, 0x80), (0x21, 0x02)], "both held and armed for the release, then both released and armed for a press");
}

#[test]
fn an_input_that_came_while_awake_ends_the_next_sleep_before_it_starts() {
    let _s = sim::session();
    chip(Woken::AtAlarm, ST_PAD);
    let mut hal = hal();
    press(true, false);
    let until = hal.now_ms().wrapping_add(5_000);
    assert_eq!(hal.sleep(Some(until), Depth::Deep), Wake::Input(0));
    assert_eq!(sleeps(), 0);
    let a = analog(&log());
    assert!(!a.contains(&(0x34, 0x87)), "the sleep not started");
}

#[test]
fn a_pending_wake_that_is_no_input_is_told_as_other() {
    let _s = sim::session();
    chip(Woken::AtAlarm, 0x01);
    let mut hal = hal();
    let until = hal.now_ms().wrapping_add(5_000);
    assert_eq!(hal.sleep(Some(until), Depth::Light), Wake::Other);
    assert_eq!(hal.sleep(None, Depth::Deep), Wake::Other);
    assert_eq!(sleeps(), 0);
}

#[test]
fn a_deep_sleep_keeps_32k_of_sram_and_marks_the_retention_for_the_start_up_code() {
    let _s = sim::session();
    chip(Woken::AtAlarm, 0);
    sim::with(|c| c.set_analog(0x02, 0xa2));
    let mut hal = hal();
    let until = hal.now_ms().wrapping_add(4_000);
    let at = log().len();
    hal.sleep(Some(until), Depth::Deep);
    let ops = log()[at..].to_vec();
    let stop = ops.iter().position(|o| *o == SLEEP).unwrap();
    let a = analog(&ops[..stop]);
    let entry = a.iter().position(|w| *w == (SOURCES, 0x50)).unwrap();
    assert_eq!(
        a[entry..].to_vec(),
        [(0x26, 0x50), (0x44, 0x0f), (0x02, 0xa5), (0x7e, 0x07), (0x2b, 0xde), (0x2c, 0x5e), (0x07, 0x01), (0x7f, 0x00), (0x20, 0x77), (0x1f, 0xef), (0x34, 0x87), (0x82, 0x0c)]
    );
    assert_eq!(last_w8(&ops[..stop], reg::PM_602), None);
    let ticks = 4_000 * TICKS_PER_MS - RETENTION.early_us * reg::TICKS_PER_US;
    let nominal = ((ticks as u64 * 16 + CAL as u64 / 2) / CAL as u64) as u32;
    let counts = alarms(&ops[..stop])[0].wrapping_sub(K32_START);
    assert!(counts <= nominal && nominal - counts <= 2, "{counts} counts, {nominal} for {ticks} ticks");
}

fn deep_slept(hal: &mut Tc32Hal, until: u32, ms: u32) {
    let tick = sim::with(|c| c.tick);
    MARK.set(Mark { tick, k32: K32_START, cal: CAL as u32 });
    UNTIL.set(Some(until));
    let counts = alarm(0, ms * TICKS_PER_MS - RETENTION.early_us * reg::TICKS_PER_US, CAL as u32);
    let _ = hal;
    sim::with(|c| {
        set_k32(c, K32_START + counts);
        c.set_analog(STATUS, ST_TIMER);
        c.set_analog(SLEEP_MODE, 0x07);
        c.set_analog(SLEEP_MARK, 0x00);
    });
}

#[test]
fn the_wake_from_retention_is_told_from_the_status_the_marks_cleared_and_the_clock_set_from_the_32k_count() {
    let _s = sim::session();
    chip(Woken::AtAlarm, 0);
    let mut hal = hal();
    let until = hal.now_ms().wrapping_add(4_000);
    deep_slept(&mut hal, until, 4_000);
    let mark = MARK.get();
    let k = sim::with(|c| k32_of(c));
    let at = log().len();
    restore_tick();
    let set = mark.tick.wrapping_add(slept(K32_START, k, CAL as u32)).wrapping_add(EXIT_TICKS);
    let w: Vec<Op> = log()[at..].iter().copied().filter(|o| o.is_write() && !matches!(o, Op::W8(reg::ANA_ADDR | reg::ANA_CTRL | reg::IRQ_ENABLE, _))).collect();
    assert_eq!(w, [Op::W32(reg::SYSTEM_TICK, set), Op::W8(reg::SYSTEM_TICK_MODE, 0x00), Op::W8(reg::SYSTEM_TICK_MODE, 0x92), Op::W8(reg::SYSTEM_TICK_CTRL, 0x01)]);
    assert_eq!(hal.after_retention(), Wake::Timer);
    let now = hal.now_ms();
    assert!(due(now, until) && now.wrapping_sub(until) <= 1, "{now} for {until}");
    assert_eq!(sim::with(|c| (c.analog(SLEEP_MODE), c.analog(SLEEP_MARK))), (0x00, 0x01));
    sim::with(|c| c.set_analog(STATUS, 0));
    assert_eq!(hal.after_retention(), Wake::Other);
    sim::with(|c| c.set_analog(STATUS, ST_PAD));
    press(false, true);
    assert_eq!(hal.after_retention(), Wake::Input(1));
}

#[test]
fn a_timer_wake_with_the_deadline_settle_ms_away_waits_for_it_awake_and_one_further_is_a_wake_without_a_reason() {
    let _s = sim::session();
    chip(Woken::AtAlarm, 0);
    let mut hal = hal();
    let until = hal.now_ms().wrapping_add(SETTLE_MS);
    assert_eq!(hal.woke(ST_TIMER, Some(until)), Some(Wake::Timer));
    assert!(due(hal.now_ms(), until));
    let until = hal.now_ms().wrapping_add(SETTLE_MS + 2);
    assert_eq!(hal.woke(ST_TIMER, Some(until)), None);
}

#[test]
fn a_wake_from_retention_on_the_way_to_a_far_deadline_is_a_wake_without_a_reason() {
    let _s = sim::session();
    chip(Woken::AtAlarm, 0);
    let mut hal = hal();
    let until = hal.now_ms().wrapping_add(CHUNK_MS + 60_000);
    deep_slept(&mut hal, until, CHUNK_MS);
    restore_tick();
    assert_eq!(hal.after_retention(), Wake::Other);
    let left = until.wrapping_sub(hal.now_ms());
    assert!((60_000..=60_003).contains(&left), "{left} ms left");
}

#[test]
fn a_sleep_longer_than_200_s_is_slept_in_pieces_and_ends_at_the_deadline() {
    let _s = sim::session();
    chip(Woken::AtAlarm, 0);
    let mut hal = hal();
    let start = hal.now_ms();
    let until = start.wrapping_add(2 * CHUNK_MS + 50_000);
    assert_eq!(hal.sleep(Some(until), Depth::Light), Wake::Timer);
    assert_eq!(sleeps(), 3);
    let w = alarms(&log());
    let spans: Vec<u32> = w.windows(2).map(|p| p[1].wrapping_sub(p[0])).collect();
    let counts = |ms: u64| ((ms * TICKS_PER_MS as u64 * 16) / CAL as u64) as u32;
    assert!(spans.len() == 2 && spans[0].abs_diff(counts(CHUNK_MS as u64)) <= 100 && spans[1].abs_diff(counts(50_000)) <= 100, "{spans:?}");
    let now = hal.now_ms();
    assert!(due(now, until) && now.wrapping_sub(until) <= 1, "{now} for {until}");
}

#[test]
fn a_deadline_closer_than_the_shortest_sleep_is_waited_for_awake_and_one_that_has_come_ends_it_at_once() {
    let _s = sim::session();
    chip(Woken::AtAlarm, 0);
    let mut hal = hal();
    let until = hal.now_ms().wrapping_add(2);
    assert_eq!(hal.sleep(Some(until), Depth::Light), Wake::Timer);
    assert!(due(hal.now_ms(), until));
    let until = hal.now_ms().wrapping_add(2);
    assert_eq!(hal.sleep(Some(until), Depth::Deep), Wake::Timer);
    assert!(due(hal.now_ms(), until));
    let now = hal.now_ms();
    let at = log().len();
    assert_eq!(hal.sleep(Some(now.wrapping_sub(5)), Depth::Deep), Wake::Timer);
    assert!(log()[at..].len() < 200, "no wait for a deadline gone by");
    assert_eq!(sleeps(), 0);
    let until = hal.now_ms().wrapping_add(2);
    press(true, false);
    assert_eq!(hal.sleep(Some(until), Depth::Light), Wake::Input(0));
    assert_eq!(sleeps(), 0);
}

#[test]
fn a_sleep_without_a_deadline_arms_the_pins_alone() {
    let _s = sim::session();
    chip(Woken::After(32_768, ST_PAD), 0);
    let mut hal = hal();
    let at = log().len();
    press(true, false);
    assert_eq!(hal.sleep(None, Depth::Deep), Wake::Input(0));
    let a = analog(&log()[at..]);
    assert!(a.contains(&(0x26, 0x10)) && a.contains(&(0x2c, 0x5f)), "{a:x?}");
}

#[test]
fn a_device_that_listens_waits_awake_for_a_frame_a_pin_or_its_deadline() {
    let _s = sim::session();
    chip(Woken::AtAlarm, 0);
    let mut hal = Tc32Hal::new();
    radio::receiver(true);
    let until = hal.now_ms().wrapping_add(3);
    assert_eq!(hal.sleep(Some(until), Depth::Light), Wake::Timer);
    assert!(due(hal.now_ms(), until));
    radio::tests::queue(&[0x41, 0x88, 0x01, 0x62, 0x1a, 0xff, 0xff, 0x00, 0x00], 0x40, 0);
    assert_eq!(hal.sleep(None, Depth::Deep), Wake::Radio);
    radio::tests::drain();
    press(false, true);
    assert_eq!(hal.sleep(None, Depth::Light), Wake::Input(1));
    assert_eq!(sleeps(), 0);
    let fed = log().iter().filter(|o| **o == Op::W8(reg::TIMER_STATUS, 0x08)).count();
    assert!(fed >= 6, "the watchdog fed while it waits: {fed}");
}

#[test]
fn the_32k_counter_is_read_until_two_reads_agree_within_one_count() {
    let _s = sim::session();
    let mut reads = 0u32;
    sim::with(|c| {
        set_k32(c, 0x0102_0304);
        c.on(move |c, op| {
            if let Op::W8(reg::ANA_CTRL, 0x40) = op {
                if c.peek8(reg::ANA_ADDR) == 0x40 {
                    reads += 1;
                    let step = if reads < 3 { 5 } else { 1 };
                    let v = k32_of(c).wrapping_add(step);
                    set_k32(c, v);
                    c.poke8(reg::ANA_DATA, v as u8);
                }
            }
        });
    });
    assert_eq!(k32(), 0x0102_030f);
}

static CAL_POLLS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

#[test]
fn the_cold_start_trims_the_32k_rc_and_sets_the_wake_pins_up_with_their_pull_ups() {
    let _s = sim::session();
    sim::with(|c| {
        c.set_analog(0x05, 0xfd);
        c.set_analog(0x2d, 0x95);
        c.set_analog(0xc9, 0x12);
        c.set_analog(0xca, 0x34);
        c.set_analog(0x15, 0x6a);
        c.set_analog(0x0e, 0x47);
        c.set_analog(0xcf, 0xbf);
        c.on(|c, op| {
            if let Op::W8(reg::ANA_CTRL, 0x40) = op {
                if c.peek8(reg::ANA_ADDR) == 0xcf
                    && CAL_POLLS.fetch_add(1, core::sync::atomic::Ordering::Relaxed) == 2
                {
                    c.set_analog(0xcf, 0x40);
                    c.poke8(reg::ANA_DATA, 0x40);
                }
            }
        });
    });
    CAL_POLLS.store(0, core::sync::atomic::Ordering::Relaxed);
    start();
    assert_eq!(CAL_POLLS.load(core::sync::atomic::Ordering::Relaxed), 3, "the calibration's done bit polled until it is set");
    let a = sim::with(|c| c.analog_writes());
    assert_eq!(
        a,
        [(0x2d, 0x15), (0x05, 0xfe), (0x30, 0x60), (0xc6, 0xf6), (0xc6, 0xf7), (0x32, 0x12), (0x31, 0x34), (0xc6, 0xf6), (0x30, 0x20), (0x15, 0xea), (0x0e, 0x4f)],
        "the pulls of PD7 and PA1 set to the 10 k pull-up, those of PD4 to PD6 and PA0, PA2 and PA3 beside them kept"
    );
    let gpio: Vec<(usize, u8)> = [0x59e, 0x599, 0x59a, 0x586, 0x581, 0x582].iter().map(|r| (*r, sim::with(|c| c.peek8(*r)))).collect();
    assert_eq!(gpio, [(0x59e, 0x80), (0x599, 0x80), (0x59a, 0x80), (0x586, 0x02), (0x581, 0x02), (0x582, 0x02)]);
}

#[test]
fn arming_sets_the_polarity_and_the_enable_of_the_two_wake_pads_alone() {
    let _s = sim::session();
    sim::with(|c| {
        c.set_analog(0x24, 0x01);
        c.set_analog(0x2a, 0x01);
        c.set_analog(0x21, 0x03);
        c.set_analog(0x27, 0x01);
    });
    HELD.set(0b10);
    arm();
    let pads = sim::with(|c| [0x24, 0x2a, 0x21, 0x27].map(|r| c.analog(r)));
    assert_eq!(pads, [0x81, 0x81, 0x01, 0x03], "PD7 wakes on low, the held PA1 on high, both enabled; the bits of PD0 and PA0 kept");
}

#[test]
fn the_stop_polls_the_chip_64_times_asleep_and_200_times_once_the_flash_and_the_power_are_back() {
    let _s = sim::session();
    stop();
    let ops = log();
    let at = |op: Op| ops.iter().position(|o| *o == op).unwrap();
    let polls = |ops: &[Op]| ops.iter().filter(|o| matches!(o, Op::R8(reg::PWDN_CTRL, _))).count();
    let (asleep, gates, power) = (at(SLEEP), at(Op::AnaW(0x82, AWAKE_GATES)), at(Op::AnaW(0x34, AWAKE_POWER)));
    assert!(asleep < gates && gates < power);
    assert_eq!((polls(&ops[..asleep]), polls(&ops[asleep..gates]), polls(&ops[gates..power]), polls(&ops[power..])), (0, 64, 0, 200));
}
