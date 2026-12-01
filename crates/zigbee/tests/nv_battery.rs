use crate::hibernation::nwk_counters;
use crate::sim::sleep::slept;
use crate::sim::{NvCounters, COORD_EXT};
use crate::sleep_loop::{node, Rig, EXT};
use zigbee::hal::{trace, NvItem};
use zigbee::stack::{counter_step, snapshot_every_ms, Holder, PollRate, LIFETIME_COLD_STARTS};

const DAY_MS: u32 = 24 * 3_600_000;
const SECTOR: usize = 4096;
const POLL_MS: u32 = 7_500;
const SAMPLES_A_DAY: usize = 288;
const BASIC: u16 = 0x0000;
const COUNTERS: u8 = NvItem::Counters as u8;
const DIAGNOSTICS: u8 = NvItem::Diagnostics as u8;
const TABLES: u8 = NvItem::Tables as u8;

fn port<T>(rig: &Rig, f: impl FnOnce(&crate::sim::Port) -> T) -> T {
    f(&rig.net.air.borrow().ports[rig.port])
}

fn on_battery(rig: &Rig) {
    rig.net.air.borrow_mut().ports[rig.port].nv_log = NvCounters::battery(SECTOR);
}

fn set_ready(rig: &Rig, ready: bool) {
    rig.net.air.borrow_mut().ports[rig.port].nv_log.ready = ready;
}

fn reservation(rig: &Rig) -> u32 {
    port(rig, |p| u32::from_le_bytes(p.nv[&COUNTERS][..4].try_into().unwrap()))
}

fn written(rig: &Rig) -> Vec<u8> {
    port(rig, |p| p.nv_written.clone())
}

fn crossings(mut reserved: u32, counters: &[u32], step: u32) -> u32 {
    let mut n = 0;
    for &c in counters {
        if c + 1 >= reserved {
            n += 1;
            reserved = c + 1 + step;
        }
    }
    n
}

fn report(rig: &mut Rig) {
    rig.stack.with_app(|_, cx| cx.aps_data(0x0000, 1, 0x0402, 0x0104, 1, &[0x18, 0x00, 0x0A, 0x00, 0x00, 0x29, 0x34, 0x08]));
}

#[test]
fn the_role_constants_of_the_nv_policy() {
    let sleepy = node().role;
    assert_eq!(counter_step(sleepy), 4096);
    assert_eq!(counter_step(zigbee::mac::Role::EndDevice { rx_on_when_idle: true }), 1024);
    assert_eq!(snapshot_every_ms(sleepy), None, "a sleepy end device stores no snapshot by the clock");
    assert_eq!(snapshot_every_ms(zigbee::mac::Role::EndDevice { rx_on_when_idle: true }), Some(3_600_000));
    if let Some(router) = zigbee::mac::Role::ROUTER {
        assert_eq!((counter_step(router), snapshot_every_ms(router)), (1024, Some(3_600_000)), "the bulb's as before");
    }
    assert!(counter_step(sleepy) as u64 * LIFETIME_COLD_STARTS as u64 <= 1 << 31);
}

#[test]
fn a_day_of_a_sensor_writes_its_nv_only_for_the_bounds_of_its_frame_counters() {
    let mut rig = Rig::joined();
    on_battery(&rig);
    rig.stack.set_poll(PollRate { long_ms: POLL_MS, short_ms: 500 });
    let (since, before, reserved) = (rig.now(), written(&rig), reservation(&rig));
    let reports = rig.reports().len();
    let mut turns = 0;
    while rig.now() - since < DAY_MS {
        rig.turn();
        turns += 1;
    }
    let records = written(&rig)[before.len()..].to_vec();
    let counters = nwk_counters(&rig, since);
    let step = counter_step(node().role);
    let model = crossings(reserved, &counters, step);
    let log = port(&rig, |p| p.nv_log.clone());
    let sent = rig.reports().len() - reports;
    eprintln!(
        "a sensor's day: {turns} wakes, {sent} reports, {} secured frames, {} NV writes ({:?}), {} octets written, {} erases, {} in a store",
        counters.len(),
        records.len() / 2,
        records,
        log.bytes,
        log.erases,
        log.erases_in_store
    );
    assert!((SAMPLES_A_DAY..=SAMPLES_A_DAY + 1).contains(&sent), "a report every 5 minutes: {sent}");
    let polls = if cfg!(feature = "sleepy") { DAY_MS / POLL_MS } else { 0 };
    assert!(turns as u32 >= polls + SAMPLES_A_DAY as u32, "a wake for every poll (with the feature sleepy) and every sample at least: {turns}");
    assert!(counters.windows(2).all(|w| w[1] == w[0] + 1), "polls take no NWK frame counter");
    assert_eq!(records.len() as u32, 2 * model, "a write per bound of the counters reached, {model} in the day, and no other: {records:?}");
    assert!(records.chunks(2).all(|r| r == [COUNTERS, DIAGNOSTICS]), "each with the diagnostics' snapshot: {records:?}");
    assert!(model <= (counters.len() as u32).div_ceil(step), "ceil({} / {step})", counters.len());
    assert_eq!(log.erases_in_store, 0, "no erase inside a store");
}

#[test]
fn a_bound_reached_on_a_battery_stores_the_counters_with_the_snapshot_in_one_write() {
    let mut rig = Rig::joined();
    on_battery(&rig);
    let (before, reserved, writes) = (written(&rig).len(), reservation(&rig), port(&rig, |p| p.nv_writes));
    let since = rig.now();
    while reservation(&rig) == reserved {
        report(&mut rig);
        rig.net.run(1);
    }
    let pair: &[_] = if cfg!(feature = "diagnostics") { &[COUNTERS, DIAGNOSTICS] } else { &[COUNTERS] };
    assert_eq!(written(&rig)[before..], *pair, "one write, with the snapshot of the diagnostics when there are any");
    assert_eq!(port(&rig, |p| p.nv_writes), writes + 1);
    let counters = nwk_counters(&rig, since);
    let last = *counters.last().unwrap();
    assert_eq!(last + 1, reserved, "the last counter sent before the new bound is the old bound's last");
    assert_eq!(reservation(&rig), reserved + counter_step(node().role), "4096 ahead");
}

#[test]
fn a_table_changed_while_the_supply_is_low_waits_without_waking_the_device_and_is_stored_at_the_next_wake() {
    let mut rig = Rig::joined();
    on_battery(&rig);
    set_ready(&rig, false);
    let before = written(&rig).len();
    let short = rig.stack.short_address();
    let mut p = EXT.to_le_bytes().to_vec();
    p.push(1);
    p.extend_from_slice(&BASIC.to_le_bytes());
    p.push(3);
    p.extend_from_slice(&COORD_EXT.to_le_bytes());
    p.push(1);
    rig.stack.stay_awake(Holder::Transaction, 10_000);
    rig.net.coord.zdo(short, 0x0021, &p);
    for _ in 0..10_000 {
        if rig.net.coord.last_zdo(short, 0x8021).is_some() {
            break;
        }
        rig.run(1);
    }
    assert_eq!(rig.net.coord.last_zdo(short, 0x8021).map(|r| r[1]), Some(0x00), "bound");
    assert!(!rig.stack.wants_poll(), "the unsaved table asks for no step while the supply is low");
    while rig.stack.fast_poll_until(rig.now()).is_some() {
        rig.run(1);
    }
    slept(rig.port);
    for wake in 0..10 {
        rig.turn();
        assert!(!rig.stack.wants_poll(), "wake {wake}");
        assert_eq!(written(&rig).len(), before, "wake {wake}: nothing written");
    }
    let woken = slept(rig.port);
    assert_eq!(woken.len(), 10);
    assert!(woken.iter().all(|s| s.until.is_some_and(|u| u.wrapping_sub(s.at) > 1_000)), "slept to deadlines of their own: {:?}", woken.iter().map(|s| (s.at, s.until)).collect::<Vec<_>>());
    set_ready(&rig, true);
    rig.turn();
    assert_eq!(written(&rig)[before..], [TABLES], "one write of Tables at the next wake");
    rig.turn();
    assert_eq!(written(&rig)[before..], [TABLES], "and no other");
}

#[test]
fn with_the_supply_low_and_the_bound_reached_no_secured_frame_goes_out_until_the_bound_is_stored() {
    let mut rig = Rig::joined();
    on_battery(&rig);
    set_ready(&rig, false);
    let (since, reserved, writes) = (rig.now(), reservation(&rig), port(&rig, |p| p.nv_writes));
    while !rig.stack.counters_held() {
        report(&mut rig);
        rig.net.run(1);
    }
    let sent = nwk_counters(&rig, since);
    assert_eq!(*sent.last().unwrap() + 1, reserved, "every counter below the bound in NV used, none beyond");
    let frames = port(&rig, |p| p.traces.len());
    let log = rig.net.air.borrow().log.len();
    for _ in 0..5 {
        report(&mut rig);
    }
    assert_eq!(rig.net.air.borrow().log.len(), log, "aps_data puts no frame on the air");
    assert!(rig.stack.counters_held(), "the application is told");
    let held = port(&rig, |p| p.traces[frames..].iter().filter(|t| (t.kind, t.detail) == (trace::TX, trace::TX_COUNTER_HELD)).count());
    assert_eq!(held, 5, "traced");
    assert_eq!((reservation(&rig), port(&rig, |p| p.nv_writes)), (reserved, writes), "nothing stored");
    set_ready(&rig, true);
    report(&mut rig);
    assert!(!rig.stack.counters_held());
    assert_eq!(reservation(&rig), reserved + counter_step(node().role), "the bound stored first");
    assert_eq!(nwk_counters(&rig, since).last(), Some(&reserved), "then the frame sent with the counter that was next when the frames were held: none taken for them");
}

#[test]
fn a_log_three_quarters_full_is_compacted_before_a_deep_sleep_and_not_inside_a_store() {
    use zigbee::hal::Depth;
    let mut rig = Rig::joined();
    on_battery(&rig);
    rig.net.air.borrow_mut().ports[rig.port].nv_log.used = SECTOR * 3 / 4;
    set_ready(&rig, false);
    slept(rig.port);
    while !slept(rig.port).last().is_some_and(|s| s.depth == Depth::Deep) {
        rig.turn();
    }
    assert_eq!(port(&rig, |p| p.nv_log.erases), 0, "no compaction while the supply is low");
    set_ready(&rig, true);
    while !slept(rig.port).last().is_some_and(|s| s.depth == Depth::Deep) {
        rig.turn();
    }
    let log = port(&rig, |p| p.nv_log.clone());
    assert_eq!((log.erases, log.erases_in_store), (1, 0), "one compaction, in the housekeeping before the deep sleep");
    assert!(log.used < SECTOR / 4, "the live records only: {} octets", log.used);
    for _ in 0..5 {
        rig.turn();
    }
    assert_eq!(port(&rig, |p| p.nv_log.erases), 1, "none again");
}

#[test]
fn a_start_whose_new_bound_the_nv_refuses_sends_no_secured_frame_until_it_is_stored() {
    let mut rig = Rig::joined();
    on_battery(&rig);
    set_ready(&rig, false);
    rig.net.air.borrow_mut().ports[rig.port].reset_cause = zigbee::hal::ResetCause::PowerOn;
    let hal = crate::sim::SimHal { air: rig.net.air.clone(), id: rig.port, bx: Box::new(zigbee::BlackBox::EMPTY) };
    rig.stack = zigbee::stack::Stack::with(hal, node(), |now| crate::sleep_loop::Sensor::new(now, false));
    assert!(rig.stack.counters_held(), "the reservation of the start is not in NV, so nothing goes out under it");
}
