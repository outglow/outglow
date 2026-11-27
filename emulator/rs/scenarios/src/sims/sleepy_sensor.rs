use std::cell::{Cell, RefCell};
use std::rc::Rc;

use tc32emu::{Machine, Sleep, WakeSource};
use zbnode::{Pin, Port};

use super::{SimCtx, SimDef};
use crate::air::NodeId;
use crate::coord::{HA, POLL_CONTROL};
use crate::frames::{read_attr_records, ZclValue};
use crate::image::Image;
use crate::session::{is_mac_cmd, is_nwk_cmd, is_zcl, is_zdo, CapFrame, Session, SessionOpts, R};

pub fn def() -> SimDef {
    SimDef {
        name: "sleepy_sensor",
        doc: "the Rust firmware as a sleepy end device on the TLSR8258 (the sensor image): suspend and deep sleep with retention between the deadlines of its stack, a pin that wakes it, the network kept through the deep sleeps, its temperature reported by the stack to the bindings the coordinator makes, its battery, the chip's supply read by its ADC from PB6 driven high, through Power Configuration, also as the supply falls, and Poll Control: a Check-in at the interval the coordinator writes, fast polling for the time its Check-in Response names, and a Fast Poll Stop that ends it",
        run,
    }
}

pub const IMAGE: &str = "target/tc32-lilygo_t_zigbee-1.00-sensor/bulb-tc32.bin";
const BUTTON: Pin = Pin { port: Port::D, bit: 7 };
const BASIC: u16 = 0x0000;
const POWER: u16 = 0x0001;
const TEMPERATURE: u16 = 0x0402;
const BINDS: [(u8, u16); 3] = [(1, TEMPERATURE), (1, POWER), (1, POLL_CONTROL)];
const READ_RSP: u8 = 0x01;
const WRITE: u8 = 0x02;
const WRITE_RSP: u8 = 0x04;
const DEFAULT_RSP: u8 = 0x0B;
const CHECK_IN: u8 = 0x00;
const FAST_POLL_STOP: u8 = 0x01;
const T_U32: u8 = 0x23;
const CHECK_IN_QS: u32 = 240;
const CHECK_IN_MS: f64 = 60_000.0;
const HOUR_QS: u32 = 0x3840;
const FAST_QS: u16 = 40;
const FAST_MS: f64 = 10_000.0;
const SHORT_MS: f64 = 500.0;
const REPORT: u8 = 0x0A;
const REGULATED_DV: i64 = 33;
const FULL_X2: i64 = 200;
const OTHER: i64 = 0x02;
const LOW_MV: u32 = 3_100;
const LOW_DV: i64 = 31;
const LOW_X2: i64 = 66;
const MEASURE: &str = "9bulb_tc323adc10millivolts";
const MEASURE_MAX_MS: f64 = 0.5;
const ON_BATTERY: i64 = 0x03;
const SAMPLE_MS: f64 = 30_000.0;
const CONVERSION_MS: f64 = 20.0;
const PRESS_STEP: i16 = 100;
const SETTLE_MS: f64 = 190_000.0;
const POLL_MS: f64 = 5_000.0;
const POLL_LATE_MS: f64 = 10.0;
const PRESS_AFTER_MS: f64 = 47_000.0;
const PRESS_MS: f64 = 20.0;
const RUN_MS: f64 = 100_000.0;
const CLOCK_ERROR_PPM: f64 = 128.0;
const SLEEP_SHARE_MIN: f64 = 0.998;
const BLACK_BOX_ROW_MS: f64 = 120_000.0;
const K32_TICK_MS: f64 = 1.0 / 32.768;
const PARENT_RETRIES: usize = 3;
const GONE_MS: f64 = 25_000.0;
const REJOIN_INTERVAL_MS: f64 = 30_000.0;
const BACK_MS: f64 = 40_000.0;
const QUIET_MS: f64 = 3_600_000.0;

fn value(f: &CapFrame) -> Option<i16> {
    let z = f.zcl()?;
    (z.payload.len() >= 5 && z.payload[..3] == [0x00, 0x00, 0x29]).then(|| i16::from_le_bytes([z.payload[3], z.payload[4]]))
}

pub(super) fn coordinator(c: &mut crate::coord::Coord) {
    c.holds_for_sleepy = true;
    c.binds = BINDS.to_vec();
}

fn read(s: &mut Session, cluster: u16, attrs: &[u16]) -> R<Vec<(u16, u8, Option<i64>)>> {
    let mark = s.mark();
    let dst = s.dut_short;
    let w = &mut s.w;
    let seq = w.coord.read_attrs(&mut w.air, dst, 1, cluster, attrs);
    let f = s.wait(is_zcl(Some(cluster), Some(READ_RSP), Some(seq), Some(false), Some(true)), POLL_MS + 2_000.0, Some(mark), Some(NodeId::Dut), 5.0)?;
    let records = f.and_then(|f| read_attr_records(&f.zcl()?.payload).ok()).unwrap_or_default();
    Ok(records.into_iter().map(|(id, status, _, v)| (id, status, match v { Some(ZclValue::Int(i)) => Some(i), _ => None })).collect())
}

fn write_check_in(s: &mut Session, qs: u32) -> R<Option<(f64, Vec<u8>)>> {
    let mark = s.mark();
    let dst = s.dut_short;
    let w = &mut s.w;
    let mut p = vec![0x00, 0x00, T_U32];
    p.extend_from_slice(&qs.to_le_bytes());
    let seq = w.coord.zcl_send_with(&mut w.air, dst, 1, POLL_CONTROL, WRITE, &p, HA, false, false, None, false);
    let f = s.wait(is_zcl(Some(POLL_CONTROL), Some(WRITE_RSP), Some(seq), Some(false), Some(true)), POLL_MS + 2_000.0, Some(mark), Some(NodeId::Dut), 5.0)?;
    Ok(f.and_then(|f| Some((f.t0, f.zcl()?.payload))))
}

fn check_in(s: &mut Session, mark: usize) -> R<Option<f64>> {
    Ok(s.wait(is_zcl(Some(POLL_CONTROL), Some(CHECK_IN), None, Some(true), Some(true)), CHECK_IN_MS + 2_000.0, Some(mark), Some(NodeId::Dut), 5.0)?.map(|f| f.t0))
}

type Readings = Rc<RefCell<Vec<(f64, f64)>>>;

fn timed(s: &mut Session, img: &Image) -> Readings {
    let log: Readings = Default::default();
    let Some(at) = img.symbol_ending(MEASURE) else { return log };
    let entered: Rc<Cell<Option<f64>>> = Default::default();
    let (l, e) = (log.clone(), entered.clone());
    s.w.node_mut(NodeId::Dut).m.hooks.insert(at & !1, Rc::new(move |m: &mut Machine| {
        e.set(Some(m.ms()));
        let back = m.r[14] & !1;
        let (l, e) = (l.clone(), e.clone());
        m.hooks.entry(back).or_insert_with(|| Rc::new(move |m: &mut Machine| {
            if let Some(t0) = e.take() {
                l.borrow_mut().push((t0, m.ms() - t0));
            }
            Ok(())
        }));
        Ok(())
    }));
    log
}

fn near(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

fn run(cx: &mut SimCtx) -> R<()> {
    let img = cx.image("sensor", IMAGE);
    let mut s = Session::new(&img, SessionOpts { cpi: cx.cpi, tc: Some(coordinator), ..Default::default() })?;
    let joined = s.now();
    let announced = s.frames(0, Some(NodeId::Dut), is_zdo(0x0013, None)).len();
    let verified = s.w.coord.has_event("verify-key");
    cx.check(joined, "the sensor joins as a sleepy end device, announces itself once and verifies its Trust Center link key", announced == 1 && verified,
             &format!("Device_annce {announced}, verify-key {verified}"));

    let readings = timed(&mut s, &img);
    s.run(SETTLE_MS)?;
    let bound: Vec<u8> = s.frames(0, Some(NodeId::Dut), is_zdo(0x8021, None)).iter().filter_map(|f| f.zdo()?.payload.first().copied()).collect();
    let asked = s.w.coord.events.iter().filter(|e| e.kind == "bind-request").count();
    cx.check(s.now(), "on its Device_annce the coordinator binds Temperature Measurement, Power Configuration and Poll Control of endpoint 1 to itself, and the sensor takes the three bindings",
             asked == BINDS.len() && bound == [0x00; BINDS.len()], &format!("Bind_req {asked}, Bind_rsp statuses {bound:?}"));

    let t0 = s.now();
    let mark = s.mark();
    let woke_before = s.w.wakes(NodeId::Dut).len();
    let resets = s.w.node(NodeId::Dut).m.reset_count;
    s.w.node_mut(NodeId::Dut).reset_activity();
    let press = t0 + PRESS_AFTER_MS;
    s.w.press(NodeId::Dut, BUTTON, false, press, PRESS_MS);
    let read_before = readings.borrow().len();
    s.run(RUN_MS)?;
    let t1 = s.now();
    let took: Vec<f64> = readings.borrow()[read_before..].iter().map(|r| r.1).collect();

    let wakes: Vec<(f64, u8)> = s.w.wakes(NodeId::Dut)[woke_before..].to_vec();
    let by_timer = WakeSource::Timer.status();
    let by_pin = WakeSource::Pin.status();
    let mine = s.frames(mark, Some(NodeId::Dut), |_| true);
    let reports: Vec<(f64, i16)> = mine.iter().filter(|f| is_zcl(Some(TEMPERATURE), Some(REPORT), None, Some(false), None)(f)).filter_map(|f| value(f).map(|v| (f.t0, v))).collect();
    let pressed: Vec<&(f64, u8)> = wakes.iter().filter(|w| w.1 == by_pin).collect();
    let sampled: Vec<(f64, i16)> = reports.iter().copied().filter(|r| !near(r.0, press, 10.0)).collect();
    cx.say(&format!("wakes {wakes:?}"));
    cx.say(&format!("reports {reports:?}"));

    let gaps: Vec<f64> = sampled.windows(2).map(|w| w[1].0 - w[0].0).collect();
    let tolerance = SAMPLE_MS * CLOCK_ERROR_PPM / 1e6 + 1.0;
    let ok = sampled.len() == 3 && gaps.iter().all(|g| near(*g, SAMPLE_MS, tolerance));
    cx.check(t1, "a report of the sampled value every 30 s, made by the stack from the change the application announces at the end of each conversion and sent to the binding, within the calibration's error of the 32 k clock",
             ok, &format!("{} sample reports, gaps {gaps:.3?} ms (30000 +- {tolerance:.2})", sampled.len()));

    let longest = took.iter().copied().fold(0.0, f64::max);
    cx.say(&format!("supply readings took {took:.4?} ms"));
    cx.check(t1, "the supply is read once at the end of each conversion, and a reading (the ADC set up, eight results 25 us apart, all off again) keeps the chip awake less than half a millisecond",
             took.len() == sampled.len() && longest > 0.2 && longest < MEASURE_MAX_MS, &format!("{} readings for {} samples, the longest {longest:.4} ms", took.len(), sampled.len()));

    let timer: Vec<f64> = wakes.iter().filter(|w| w.1 == by_timer).map(|w| w.0).collect();
    let polls: Vec<f64> = mine.iter().filter(|f| is_mac_cmd(0x04)(f)).map(|f| f.t0).collect();
    let paired = sampled.iter().all(|r| {
        let conv: Vec<f64> = timer.iter().copied().filter(|t| *t < r.0 && r.0 - *t < 10.0).collect();
        let sample = conv.first().map_or(0, |c| timer.iter().filter(|t| near(c - **t, CONVERSION_MS, 2.0)).count());
        conv.len() == 1 && sample == 1
    });
    let for_a_poll = |t: &f64| polls.iter().any(|p| *p >= *t && *p - *t < 10.0);
    let poll_wakes = timer.iter().filter(|t| for_a_poll(t) && !sampled.iter().any(|r| r.0 > **t && r.0 - **t < CONVERSION_MS + 10.0)).count();
    let gaps: Vec<f64> = polls.windows(2).map(|w| w[1] - w[0]).collect();
    let other: Vec<&f64> = timer.iter().filter(|t| !for_a_poll(t) && !sampled.iter().any(|r| r.0 > **t && r.0 - **t < CONVERSION_MS + 10.0)).collect();
    let polled = polls.len() as f64 >= RUN_MS / POLL_MS - 1.0 && gaps.iter().all(|g| near(*g, POLL_MS, POLL_LATE_MS));
    let rows = (RUN_MS / BLACK_BOX_ROW_MS).ceil() as usize;
    let only = wakes.iter().all(|w| w.1 == by_timer || w.1 == by_pin) && timer.len() == 2 * sampled.len() + poll_wakes + other.len() && other.len() <= rows && poll_wakes + 1 >= polls.len();
    cx.check(t1, "woken only by its 32 k timer, at the start of each sample, 20 ms later when the conversion is ready, for each poll of its parent every 5 s and for the black box's row every 2 minutes, and by the pin",
             paired && only && polled, &format!("{} timer wakes for {} samples, {} polls ({poll_wakes} wakes of their own, gaps {gaps:.1?} ms) and {} others at {other:.1?}, pin wakes {}", timer.len(), sampled.len(), polls.len(), other.len(), pressed.len()));

    let a = s.w.activity(NodeId::Dut).chip;
    let suspend = a.slept_in(Sleep::Suspend).k32_ms;
    let retained = a.slept_in(Sleep::Deep32k).k32_ms;
    let share = a.sleep_ms() / (a.sleep_ms() + a.awake_ms);
    let ok = suspend > 0.0 && near(suspend, 3.0 * CONVERSION_MS, 3.0 * 3.0) && retained > 0.0 && near(a.sleep_ms() + a.awake_ms, t1 - t0, 0.01) && share > SLEEP_SHARE_MIN;
    cx.check(t1, "asleep but for a few milliseconds per wake: suspend through each conversion, deep sleep with 32 KB retention the rest",
             ok, &format!("suspend {suspend:.2} ms, deep with retention {retained:.1} ms, awake {:.2} ms, asleep {share:.5} of the time", a.awake_ms));

    let first = pressed.first().map(|w| w.0);
    let next = first.and_then(|p| wakes.iter().find(|w| w.0 > p).map(|w| w.0)).unwrap_or(t1);
    let sent = first.and_then(|p| reports.iter().find(|r| r.0 > p && r.0 < next).copied());
    let before = sampled.iter().rfind(|r| first.is_some_and(|p| r.0 < p)).map(|r| r.1);
    let ok = first.is_some_and(|p| p >= press && p < press + K32_TICK_MS) && sent.is_some_and(|r| before.is_some_and(|b| r.1 == b + PRESS_STEP));
    cx.check(t1, "a press of PD7 wakes it at once and the raised value is reported in the same wake", ok,
             &format!("pressed at {press:.3} ms, pin wake {first:?}, report {sent:?} before the next wake at {next:.3}, value before {before:?}"));

    let deep_wakes = s.w.node(NodeId::Dut).m.reset_count - resets;
    let rejoined = mine.iter().filter(|f| is_mac_cmd(0x01)(f) || is_mac_cmd(0x07)(f) || is_zdo(0x0013, None)(f)).count();
    let counters: Vec<u32> = mine.iter().filter_map(|f| f.nwk.as_ref().and_then(|n| n.fc)).collect();
    let mut unique = counters.clone();
    unique.dedup();
    let steps = unique.windows(2).all(|w| w[1] == w[0] + 1);
    let ok = deep_wakes as usize >= timer.len() / 2 && rejoined == 0 && steps && unique.len() >= reports.len();
    cx.check(t1, "after each deep sleep with retention it goes on from the reset vector with its stack in SRAM: no new association or Device_annce, its NWK frame counter one apart",
             ok, &format!("{deep_wakes} deep wakes, {rejoined} association, beacon request or Device_annce, frame counters {unique:?}"));

    let power = read(&mut s, POWER, &[0x0020, 0x0021, 0x0031, 0x0033])?;
    let basic = read(&mut s, BASIC, &[0x0007])?;
    let temperature = read(&mut s, TEMPERATURE, &[0x0000])?;
    let last = reports.last().map(|r| r.1 as i64);
    let ok = power == [(0x0020, 0, Some(REGULATED_DV)), (0x0021, 0, Some(FULL_X2)), (0x0031, 0, Some(OTHER)), (0x0033, 0, Some(1))]
        && basic == [(0x0007, 0, Some(ON_BATTERY))]
        && temperature.len() == 1 && temperature[0].2.is_some() && temperature[0].2 >= last;
    cx.check(s.now(), "Read Attributes, held by the coordinator until the sensor polls, gives its battery: the supply its ADC reads, the T-Zigbee's regulated 3.3 V and so 100 %, one cell of size other, Basic's power source battery, and the temperature last reported or later",
             ok, &format!("Power Configuration {power:?}, Basic {basic:?}, Temperature Measurement {temperature:?}, last report {last:?}"));

    s.w.node_mut(NodeId::Dut).m.vdd_mv = LOW_MV;
    let fell = s.now();
    s.run(SAMPLE_MS + 2.0 * CONVERSION_MS)?;
    let low = read(&mut s, POWER, &[0x0020, 0x0021])?;
    cx.check(s.now(), "with the supply down to 3.1 V (the cell below the regulator's dropout) the next sample's reading gives 3.1 V and 66 %",
             low == [(0x0020, 0, Some(LOW_DV)), (0x0021, 0, Some(LOW_X2))], &format!("supply {LOW_MV} mV from {fell:.1}: Power Configuration {low:?}"));

    s.w.coord.check_in_rsp = Some((true, FAST_QS));
    let written = write_check_in(&mut s, CHECK_IN_QS)?;
    let mark = s.mark();
    let first = check_in(&mut s, mark)?;
    s.run(FAST_MS + 3.0 * POLL_MS)?;
    let answered = s.frames(mark, Some(NodeId::Coord), is_zcl(Some(POLL_CONTROL), Some(CHECK_IN), None, Some(true), Some(false))).first().map(|f| f.t0);
    let polls: Vec<f64> = s.frames(mark, Some(NodeId::Dut), is_mac_cmd(0x04)).iter().map(|f| f.t0).filter(|t| first.is_some_and(|c| *t > c)).collect();
    let gaps: Vec<f64> = polls.windows(2).map(|w| w[1] - w[0]).collect();
    let fast = gaps.iter().take_while(|g| near(**g, SHORT_MS, POLL_LATE_MS)).count();
    let last_fast = polls.get(fast).copied();
    let tolerance = CHECK_IN_MS * CLOCK_ERROR_PPM / 1e6 + POLL_LATE_MS;
    let on_time = written.as_ref().zip(first).is_some_and(|(w, c)| w.1 == [0x00] && near(c - w.0, CHECK_IN_MS, tolerance));
    let ended = answered.zip(last_fast).is_some_and(|(a, l)| l - a <= FAST_MS + POLL_LATE_MS && l - a > FAST_MS - SHORT_MS - POLL_LATE_MS);
    let slow = gaps[fast..].iter().all(|g| near(*g, POLL_MS, POLL_LATE_MS)) && gaps.len() > fast + 1;
    cx.check(s.now(), "Poll Control: written a Check-inInterval of a minute, the sensor checks in to its binding a minute later, polls every 0.5 s while it waits and for the 10 s its Check-in Response names, then every 5 s again",
             on_time && ended && slow, &format!("written {written:?}, check-in at {first:?} ({tolerance:.1} ms of tolerance), the response fetched at {answered:?}, {fast} short gaps to {last_fast:?}, gaps {gaps:.1?}"));

    let mark = s.mark();
    let second = check_in(&mut s, mark)?;
    s.run(1_500.0)?;
    let dst = s.dut_short;
    let w = &mut s.w;
    let seq = w.coord.fast_poll_stop(&mut w.air, dst, 1);
    let stopped = s.wait(is_zcl(Some(POLL_CONTROL), Some(DEFAULT_RSP), Some(seq), Some(false), Some(true)), 2_000.0, Some(mark), Some(NodeId::Dut), 5.0)?;
    let stop = stopped.as_ref().map(|f| (f.t0, f.zcl().map(|z| z.payload).unwrap_or_default()));
    s.run(2.0 * POLL_MS + 100.0)?;
    let after: Vec<f64> = s.frames(mark, Some(NodeId::Dut), is_mac_cmd(0x04)).iter().map(|f| f.t0).filter(|t| stop.as_ref().is_some_and(|s| *t > s.0)).collect();
    let gaps: Vec<f64> = after.windows(2).map(|w| w[1] - w[0]).collect();
    let interval = first.zip(second).map(|(a, b)| b - a);
    let ok = interval.is_some_and(|i| near(i, CHECK_IN_MS, tolerance)) && stop.as_ref().is_some_and(|s| s.1 == [FAST_POLL_STOP, 0x00])
        && after.len() >= 2 && gaps.iter().all(|g| near(*g, POLL_MS, POLL_LATE_MS));
    cx.check(s.now(), "the next Check-in one interval after the first, and a Fast Poll Stop of the coordinator, fetched by a fast poll, is answered SUCCESS and ends the fast polling at once",
             ok, &format!("check-ins at {first:?} and {second:?}, {interval:?} apart, stop answered {stop:?}, polls after it {after:.1?}"));
    s.w.coord.check_in_rsp = None;
    let back = write_check_in(&mut s, HOUR_QS)?;
    cx.check(s.now(), "Check-inInterval written back to an hour", back.as_ref().is_some_and(|b| b.1 == [0x00]), &format!("{back:?}"));

    s.w.coord.answers_rejoin = true;
    s.w.air.block(NodeId::Dut, NodeId::Coord, true);
    let gone = s.now();
    let mark = s.mark();
    s.run(GONE_MS)?;
    let scan: Vec<f64> = s.frames(mark, Some(NodeId::Dut), is_mac_cmd(0x07)).iter().map(|f| f.t0).collect();
    let asked_early = s.frames(mark, Some(NodeId::Dut), is_nwk_cmd(0x06)).len();
    let first_scan = scan.first().copied();
    let mut failed: Vec<(u8, f64, bool)> = vec![];
    for f in s.frames(mark, Some(NodeId::Dut), |f| f.mac.as_ref().is_some_and(|m| m.ar)) {
        let m = f.mac.as_ref().unwrap();
        if first_scan.is_some_and(|b| f.t0 < b) && failed.last().is_none_or(|l| l.0 != m.seq) {
            failed.push((m.seq, f.t0, is_mac_cmd(0x04)(&f)));
        }
    }
    let polls = failed.iter().filter(|f| f.2).count();
    let ok = failed.len() == PARENT_RETRIES && polls >= 1 && first_scan.is_some_and(|b| b - failed[PARENT_RETRIES - 1].1 < POLL_MS) && asked_early == 0 && scan.len() >= 11;
    cx.check(s.now(), "when its parent is gone (the coordinator out of reach), the third frame in a row that is not acknowledged, polls and reports alike, makes it look for a parent: a scan of the channels, no Rejoin Request to the parent that failed it",
             ok, &format!("frames not acknowledged (MAC sequence, time, poll) {failed:.1?} from {gone:.1}, beacon requests {} from {first_scan:?}, Rejoin Requests {asked_early}", scan.len()));

    s.w.air.block(NodeId::Dut, NodeId::Coord, false);
    let back = s.now();
    let mark = s.mark();
    s.run(BACK_MS)?;
    let asked: Vec<CapFrame> = s.frames(mark, Some(NodeId::Dut), is_nwk_cmd(0x06));
    let answered = s.frames(mark, Some(NodeId::Coord), is_nwk_cmd(0x07)).len();
    let announce = s.frames(mark, Some(NodeId::Dut), is_zdo(0x0013, None)).first().map(|f| f.t0);
    let after: Vec<f64> = s.frames(mark, Some(NodeId::Dut), is_mac_cmd(0x04)).iter().map(|f| f.t0).filter(|t| announce.is_some_and(|a| *t > a + 1_000.0)).collect();
    let secured = asked.first().and_then(|f| f.nwk.as_ref()).is_some_and(|n| n.fc.is_some());
    let next = first_scan.map_or(0.0, |b| b + REJOIN_INTERVAL_MS);
    let ok = asked.len() == 1 && secured && asked[0].t0 >= next && answered == 1 && announce.is_some_and(|a| a > asked[0].t0) && after.len() >= 3;
    cx.check(s.now(), "with the coordinator in reach again, its next session after the back-off (30 s) rejoins it: one secured Rejoin Request, polled for, a Device_annce, and its polls go on",
             ok, &format!("back at {back:.1}, Rejoin Requests at {:?} (not before {next:.1}), answers {answered}, Device_annce {announce:?}, polls after it {}", asked.iter().map(|f| f.t0).collect::<Vec<_>>(), after.len()));

    let from = s.now();
    let mark = s.mark();
    s.w.node_mut(NodeId::Dut).reset_activity();
    s.run(QUIET_MS)?;
    let flash = s.w.activity(NodeId::Dut).chip.flash;
    let sent = s.frames(mark, Some(NodeId::Dut), |f| f.nwk.as_ref().is_some_and(|n| n.fc.is_some())).len();
    let polls = s.frames(mark, Some(NodeId::Dut), is_mac_cmd(0x04)).len();
    let ok = flash.programs == 0 && flash.erases == 0 && polls as f64 >= QUIET_MS / POLL_MS - 1.0 && sent >= (QUIET_MS / SAMPLE_MS) as usize;
    cx.check(s.now(), "an hour in its steady state, which takes it past the half hour after its start at which a device that listens stores its first diagnostics snapshot, writes and erases nothing in its flash: NV writes on events and the bounds of its frame counters only (PWR-08)",
             ok, &format!("from {from:.1}: {} programs ({} octets) and {} erases of the flash in {:.0} s, {sent} secured frames, {polls} polls", flash.programs, flash.program_bytes, flash.erases, QUIET_MS / 1_000.0));
    Ok(())
}
