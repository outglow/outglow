use std::collections::BTreeMap;

use power::budget::{Budget, Times};
use power::Part;
use tc32emu::{Sleep, WakeSource};
use zbnode::NodeActivity;

use super::{SimCtx, SimDef};
use crate::air::NodeId;
use crate::coord::{HA, POLL_CONTROL};
use crate::frames::{APS_ACK, NWK_DATA};
use crate::session::{is_mac_cmd, is_zcl, CapFrame, Session, SessionOpts, R};

pub fn defs() -> Vec<SimDef> {
    vec![
        SimDef {
            name: "sensor_day",
            doc: "the energy budget of the sensor image (PWR-12): an hour of its steady state in each of three settings, as built (a poll every 5 s, a report every 30 s), a report every 5 minutes with a poll every 7.5 s, and the same with a poll every hour; the times of each state from the emulator's activity counters, the frames it sends by kind, its wakes and its flash writes, each held to a limit, and the charge of the sourced currents of emulator/rs/power/currents.toml as an interval, with the states no source gives named",
            run: run_hour,
        },
        SimDef {
            name: "sensor_day_full",
            doc: "sensor_day over a whole day of each setting (cargo sims-weekly)",
            run: run_day,
        },
    ]
}

const TEMPERATURE: u16 = 0x0402;
const CONFIGURE_REPORTING: u8 = 0x06;
const CONFIGURE_REPORTING_RSP: u8 = 0x07;
const REPORT: u8 = 0x0A;
const DEFAULT_RSP: u8 = 0x0B;
const SET_LONG_POLL_INTERVAL: u8 = 0x02;
const CHECK_IN: u8 = 0x00;
const T_S16: u8 = 0x29;
const DATA_REQUEST: u8 = 0x04;
const MAC_ACK: u8 = 2;
const SETTLE_MS: f64 = 190_000.0;
const ANSWER_MS: f64 = 10_000.0;
const HOUR_MS: f64 = 3_600_000.0;
const DAY_HOURS: f64 = 24.0;
const CHECK_IN_EVERY_MS: f64 = HOUR_MS;
const CHECK_IN_POLLS: usize = 16;
const PHASE: usize = 2;
const SLEEP_SHARE_MIN: f64 = 0.998;
const TX_LEVEL: u8 = 0x3F;
const BATTERY_MAH: f64 = 100.0;
const UNSOURCED: [&str; 3] = ["tx", "deep_32k_k32_timer", "board"];

#[derive(Clone, Copy, Debug)]
struct Limits {
    wakes: f64,
    awake_ms: f64,
    rx_on_ms: f64,
    tx_mode_ms: f64,
    tx_ms: f64,
    chip_low_ua: f64,
    chip_high_ua: f64,
}

#[derive(Clone, Copy, Debug)]
struct Plan {
    name: &'static str,
    long_qs: Option<u32>,
    report_s: Option<u16>,
    poll_ms: f64,
    report_ms: f64,
    per_hour: Limits,
}

const PLANS: [Plan; 3] = [
    Plan {
        name: "as built",
        long_qs: None,
        report_s: None,
        poll_ms: 5_000.0,
        report_ms: 30_000.0,
        per_hour: Limits { wakes: 1_030.0, awake_ms: 5_700.0, rx_on_ms: 2_050.0, tx_mode_ms: 840.0, tx_ms: 700.0, chip_low_ua: 5.4, chip_high_ua: 14.0 },
    },
    Plan {
        name: "report every 5 min, poll every 7.5 s",
        long_qs: Some(30),
        report_s: Some(300),
        poll_ms: 7_500.0,
        report_ms: 300_000.0,
        per_hour: Limits { wakes: 790.0, awake_ms: 3_600.0, rx_on_ms: 1_270.0, tx_mode_ms: 410.0, tx_ms: 340.0, chip_low_ua: 3.5, chip_high_ua: 8.9 },
    },
    Plan {
        name: "report every 5 min, poll every hour",
        long_qs: Some(14_400),
        report_s: Some(300),
        poll_ms: HOUR_MS,
        report_ms: 300_000.0,
        per_hour: Limits { wakes: 300.0, awake_ms: 940.0, rx_on_ms: 75.0, tx_mode_ms: 44.0, tx_ms: 39.0, chip_low_ua: 0.82, chip_high_ua: 1.98 },
    },
];

pub fn tx_level(regs: &[u8]) -> u8 {
    let vant = (regs[0x1225] & 0x40) << 1;
    vant | (regs[0x1227] & 0x1F) << 1 | regs[0x1226] >> 7
}

pub fn times(a: &NodeActivity, ms: f64, tx_level: u8) -> Times {
    let mut slept = [[0.0; 2]; 5];
    for (s, kind) in slept.iter_mut().zip(Sleep::ALL) {
        let k = a.chip.slept_in(kind);
        *s = [k.pad_ms, k.k32_ms];
    }
    Times {
        ms,
        awake_ms: a.chip.awake_ms,
        stall_ms: a.chip.stall_ms,
        slept,
        rx_on_ms: a.radio.rx_on_ms,
        tx_mode_ms: a.radio.tx_mode_ms,
        tx_ms: a.radio.tx_ms,
        tx_level,
        flash_program_ms: a.chip.flash.program_us as f64 / 1000.0,
        flash_erase_ms: a.chip.flash.erase_us as f64 / 1000.0,
    }
}

fn kind(f: &CapFrame) -> String {
    if let Some(c) = f.mac_cmd() {
        return format!("MAC command 0x{c:02x}");
    }
    if f.mac.as_ref().is_some_and(|m| m.ty == MAC_ACK) {
        return "MAC acknowledgement".into();
    }
    if let Some(c) = f.nwk_cmd() {
        return format!("NWK command 0x{c:02x}");
    }
    if let Some(c) = f.aps_cmd() {
        return format!("APS command 0x{c:02x}");
    }
    if f.aps.as_ref().is_some_and(|a| a.ty == APS_ACK) {
        return "APS acknowledgement".into();
    }
    if let Some(z) = f.zdo() {
        return format!("ZDO 0x{:04x}", z.cluster);
    }
    if let (Some(z), Some(c)) = (f.zcl(), f.aps.as_ref().and_then(|a| a.cluster)) {
        return format!("ZCL 0x{c:04x} command 0x{:02x}{}", z.cmd, if z.specific { "" } else { " (global)" });
    }
    if f.nwk.as_ref().is_some_and(|n| n.ty == NWK_DATA) {
        return "NWK data".into();
    }
    "other".into()
}

fn coordinator(c: &mut crate::coord::Coord) {
    super::sleepy_sensor::coordinator(c);
}

fn configure(s: &mut Session, plan: &Plan) -> R<(bool, bool)> {
    let dst = s.dut_short;
    let reporting = match plan.report_s {
        None => true,
        Some(every) => {
            let mark = s.mark();
            let w = &mut s.w;
            let mut p = vec![0x00, 0x00, 0x00, T_S16];
            p.extend_from_slice(&every.to_le_bytes());
            p.extend_from_slice(&every.to_le_bytes());
            p.extend_from_slice(&1i16.to_le_bytes());
            let seq = w.coord.zcl_send_with(&mut w.air, dst, 1, TEMPERATURE, CONFIGURE_REPORTING, &p, HA, false, false, None, false);
            let f = s.wait(is_zcl(Some(TEMPERATURE), Some(CONFIGURE_REPORTING_RSP), Some(seq), Some(false), Some(true)), ANSWER_MS, Some(mark), Some(NodeId::Dut), 5.0)?;
            f.and_then(|f| f.zcl()).is_some_and(|z| z.payload == [0x00])
        }
    };
    let polling = match plan.long_qs {
        None => true,
        Some(qs) => {
            let mark = s.mark();
            let w = &mut s.w;
            let seq = w.coord.zcl_send_with(&mut w.air, dst, 1, POLL_CONTROL, SET_LONG_POLL_INTERVAL, &qs.to_le_bytes(), HA, true, false, None, false);
            let f = s.wait(is_zcl(Some(POLL_CONTROL), Some(DEFAULT_RSP), Some(seq), Some(false), Some(true)), ANSWER_MS, Some(mark), Some(NodeId::Dut), 5.0)?;
            f.and_then(|f| f.zcl()).is_some_and(|z| z.payload == [SET_LONG_POLL_INTERVAL, 0x00])
        }
    };
    Ok((reporting, polling))
}

fn ua(ma: f64) -> f64 {
    ma * 1000.0
}

fn one(cx: &mut SimCtx, plan: &Plan, hours: f64) -> R<(f64, f64)> {
    let img = cx.image("sensor", super::sleepy_sensor::IMAGE);
    let mut s = Session::new(&img, SessionOpts { cpi: cx.cpi, tc: Some(coordinator), ..Default::default() })?;
    s.run(SETTLE_MS)?;
    let (reporting, polling) = configure(&mut s, plan)?;
    cx.check(s.now(), &format!("{}: the coordinator configures the sensor's report and its long poll", plan.name), reporting && polling,
             &format!("Configure Reporting {:?} s {reporting}, Set Long Poll Interval {:?} qs {polling}", plan.report_s, plan.long_qs));
    s.run(plan.report_ms.max(plan.poll_ms.min(HOUR_MS / 4.0)) + ANSWER_MS)?;

    let t0 = s.now();
    let mark = s.mark();
    let woke_before = s.w.wakes(NodeId::Dut).len();
    s.w.node_mut(NodeId::Dut).reset_activity();
    let run_ms = hours * HOUR_MS;
    s.run(run_ms)?;
    let t1 = s.now();
    let a = s.w.activity(NodeId::Dut);
    let level = tx_level(&s.w.node(NodeId::Dut).m.regs);
    let t = times(&a, t1 - t0, level);
    let wakes = s.w.wakes(NodeId::Dut)[woke_before..].to_vec();
    let mine = s.frames(mark, Some(NodeId::Dut), |_| true);
    let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
    for f in &mine {
        *by_kind.entry(kind(f)).or_default() += 1;
    }
    let polls = mine.iter().filter(|f| is_mac_cmd(DATA_REQUEST)(f)).count();
    let reports = mine.iter().filter(|f| is_zcl(Some(TEMPERATURE), Some(REPORT), None, Some(false), None)(f)).count();
    let check_ins = mine.iter().filter(|f| is_zcl(Some(POLL_CONTROL), Some(CHECK_IN), None, Some(true), Some(true))(f)).count();
    let timer = wakes.iter().filter(|w| w.1 == WakeSource::Timer.status()).count();
    cx.say(&format!("{}: {:.0} s, frames by kind {by_kind:?}, {} wakes ({timer} by the timer)", plan.name, t.ms / 1000.0, wakes.len()));
    cx.say(&format!("{}: times {t:?}", plan.name));

    let want_reports = (run_ms / plan.report_ms).round() as usize;
    let want_check_ins = (run_ms / CHECK_IN_EVERY_MS).round() as usize;
    let periodic = (run_ms / plan.poll_ms).round() as usize;
    let ok = reports.abs_diff(want_reports) <= 1 && check_ins.abs_diff(want_check_ins) <= 1 && polls + PHASE >= periodic && polls <= periodic + check_ins * CHECK_IN_POLLS + PHASE;
    cx.check(t1, &format!("{}: the frames of its steady state, a report every {:.0} s, a Check-in every hour and its polls", plan.name, plan.report_ms / 1000.0), ok,
             &format!("{reports} reports (want {want_reports}), {check_ins} Check-ins (want {want_check_ins}), {polls} polls ({periodic} periodic)"));

    let flash = a.chip.flash;
    let share = a.chip.sleep_ms() / t.ms;
    cx.check(t1, &format!("{}: asleep {SLEEP_SHARE_MIN} of the time or more, no flash written or erased, transmitting at level 0x{TX_LEVEL:02x}", plan.name),
             share >= SLEEP_SHARE_MIN && flash.programs == 0 && flash.erases == 0 && level == TX_LEVEL,
             &format!("asleep {share:.5}, {} programs, {} erases, level 0x{level:02x}", flash.programs, flash.erases));

    let per_hour = t.scaled(1.0 / hours);
    let l = plan.per_hour;
    let wakes_per_hour = wakes.len() as f64 / hours;
    let ok = wakes_per_hour <= l.wakes && wakes.iter().all(|w| w.1 == WakeSource::Timer.status()) && per_hour.awake_ms <= l.awake_ms && per_hour.rx_on_ms <= l.rx_on_ms && per_hour.tx_mode_ms <= l.tx_mode_ms && per_hour.tx_ms <= l.tx_ms;
    cx.check(t1, &format!("{}: per hour its wakes, all by the timer, the CPU awake, the receiver on, TX mode and air time within their limits", plan.name), ok,
             &format!("{wakes_per_hour:.0} wakes (at most {}), awake {:.1} ms (at most {}), RX {:.1} ms ({}), TX mode {:.1} ms ({}), air {:.1} ms ({})", l.wakes, per_hour.awake_ms, l.awake_ms, per_hour.rx_on_ms, l.rx_on_ms,
                      per_hour.tx_mode_ms, l.tx_mode_ms, per_hour.tx_ms, l.tx_ms));

    let b = Budget::of(&t, &power::currents());
    cx.say(&format!("{} per day, from {:.0} s:\n{}{}", plan.name, t.ms / 1000.0, b.table(), b.summary()));
    let (lo, hi) = b.mean_ma(Some(Part::Chip));
    let missing: Vec<&str> = b.missing(None).iter().map(|r| r.id.as_str()).collect();
    let ok = ua(lo) <= l.chip_low_ua && ua(hi) <= l.chip_high_ua && missing == UNSOURCED;
    cx.check(t1, &format!("{}: the chip's mean current from the sourced figures within its limits, and the states no source gives the expected ones", plan.name), ok,
             &format!("{:.2} to {:.2} uA (at most {} and {}), without {missing:?}", ua(lo), ua(hi), l.chip_low_ua, l.chip_high_ua));
    let life = b.life(BATTERY_MAH, false);
    let floor = b.life(BATTERY_MAH, true);
    let days = |h: Option<f64>| h.map_or("none".to_string(), |h| format!("{:.0} days", h / 24.0));
    let shortest = life.shortest_h.map_or("no shortest life while a state has no source".to_string(), |h| format!("at least {}", days(Some(h))));
    cx.say(&format!("{}: from {BATTERY_MAH} mAh of usable capacity the board runs at most {} by the sourced figures, at most {} with the floor [I], {shortest}",
                    plan.name, days(life.longest_h), days(floor.longest_h)));
    Ok((t1, per_hour.rx_on_ms))
}

fn run(cx: &mut SimCtx, hours: f64) -> R<()> {
    let mut rx = Vec::new();
    for plan in &PLANS {
        rx.push(one(cx, plan, hours)?);
    }
    if let [_, (_, often), (t, hourly)] = rx[..] {
        cx.check(t, "the receiver is on at least ten times less with a poll every hour than with a poll every 7.5 s", hourly * 10.0 <= often,
                 &format!("{often:.1} ms and {hourly:.1} ms per hour"));
    }
    Ok(())
}

fn run_hour(cx: &mut SimCtx) -> R<()> {
    run(cx, 1.0)
}

fn run_day(cx: &mut SimCtx) -> R<()> {
    run(cx, DAY_HOURS)
}
