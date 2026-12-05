use crate::sim::sleep::slept;
use crate::sim::SimHal;
use crate::sleep_loop::{node, Rig, Sensor, MEASURED_VALUE};
use zigbee::hal::{trace, Depth, NvItem, ResetCause};
use zigbee::stack::Stack;
use zigbee::{mac, nwk};

const DEVICE_ANNCE: u16 = 0x0013;
const END_DEVICE_RECORD: u32 = 1;
const REPORT_RECORDS: u32 = 2;
const DIAGNOSTICS_RECORDS: u32 = if cfg!(feature = "diagnostics") { 2 } else { 0 };
const BINDINGS_RECORD: u32 = if zigbee::stack::limits::BINDINGS > 8 { 1 } else { 0 };
const COLD_LOADS: u32 = 3 + REPORT_RECORDS + DIAGNOSTICS_RECORDS + END_DEVICE_RECORD + BINDINGS_RECORD;
const WAKE_LOADS: u32 = 3 + REPORT_RECORDS + DIAGNOSTICS_RECORDS + END_DEVICE_RECORD + BINDINGS_RECORD;

fn port<T>(rig: &Rig, f: impl FnOnce(&crate::sim::Port) -> T) -> T {
    f(&rig.net.air.borrow().ports[rig.port])
}

fn restart(rig: &mut Rig, cause: ResetCause) {
    let (value, sample_at) = (rig.stack.app().value, rig.stack.app().sample_at);
    rig.net.air.borrow_mut().ports[rig.port].reset_cause = cause;
    let hal = SimHal { air: rig.net.air.clone(), id: rig.port, bx: Box::new(zigbee::BlackBox::EMPTY) };
    rig.stack = Stack::with(hal, node(), |now| Sensor { value, sample_at, ..Sensor::new(now, false) });
}

fn report_once(rig: &mut Rig, wake_without_memory: bool) {
    let n = rig.reports().len();
    for _ in 0..8 {
        rig.turn();
        let deep = slept(rig.port).last().is_some_and(|s| s.depth == Depth::Deep);
        if wake_without_memory && deep {
            restart(rig, ResetCause::Wake);
        }
        match rig.reports().len() - n {
            0 => continue,
            1 => return,
            more => panic!("{more} reports of one sample"),
        }
    }
    panic!("no report in eight wakes");
}

fn sleep_deep(rig: &mut Rig) {
    for _ in 0..8 {
        rig.turn();
        if slept(rig.port).last().is_some_and(|s| s.depth == Depth::Deep) {
            return;
        }
    }
    panic!("no deep sleep in eight turns");
}

pub(crate) fn nwk_counters(rig: &Rig, since: u32) -> Vec<u32> {
    let sent = rig.net.sent_by(rig.port, since);
    sent.iter()
        .filter_map(|mpdu| {
            let (mh, off) = mac::Header::parse(mpdu)?;
            let payload = &mpdu[off..];
            let (h, hl) = nwk::Header::parse(payload).filter(|_| mh.frame_type == mac::FRAME_DATA)?;
            nwk::parse_aux(payload, hl).filter(|_| h.security).map(|aux| aux.counter)
        })
        .collect()
}

fn announcements(rig: &Rig, since: u32) -> usize {
    let frames = rig.net.nwk_sent_by(rig.port, since);
    frames.iter().filter(|(_, h, p)| h.frame_type == nwk::FRAME_DATA && p.len() > 4 && p[0] & 3 == 0 && p[1] == 0 && p[2..4] == DEVICE_ANNCE.to_le_bytes()).count()
}

fn aps_commands(rig: &Rig, since: u32) -> usize {
    let frames = rig.net.nwk_sent_by(rig.port, since);
    frames.iter().filter(|(_, h, p)| h.frame_type == nwk::FRAME_DATA && p.first().is_some_and(|fc| fc & 3 == 1)).count()
}

fn assert_quiet(rig: &Rig, since: u32, written: usize) {
    let records = port(rig, |p| p.nv_written[written..].to_vec());
    assert!(rig.now() - since > 8 * 3_600_000, "over eight hours");
    assert_eq!(records, vec![], "nothing written to NV, the diagnostics' snapshot of a sleepy end device among it");
    assert_eq!(announcements(rig, since), 0, "no Device_annce");
    assert_eq!(aps_commands(rig, since), 0, "no frame of the exchange of the Trust Center link key");
    let counters = nwk_counters(rig, since);
    assert!(counters.len() >= 100, "{counters:?}");
    assert!(counters.windows(2).all(|w| w[1] == w[0] + 1), "the NWK frame counter goes on by one: {counters:?}");
}

#[test]
fn a_hundred_wakes_that_keep_the_memory_but_lose_the_radio_store_nothing_and_count_on_by_one() {
    let mut rig = Rig::joined();
    rig.net.air.borrow_mut().ports[rig.port].deep_loses_radio = true;
    let (since, written) = (rig.now(), port(&rig, |p| p.nv_written.len()));
    #[cfg(feature = "diagnostics")]
    let resets = rig.stack.resets();
    for _ in 0..100 {
        report_once(&mut rig, false);
    }
    assert_quiet(&rig, since, written);
    #[cfg(feature = "diagnostics")]
    assert_eq!(rig.stack.resets(), resets);
    let radio = port(&rig, |p| (p.channel, p.pan, p.short, p.rx_on));
    let listening = !cfg!(feature = "sleepy");
    assert_eq!(radio, (rig.stack.channel(), rig.stack.pan_id(), rig.stack.short_address(), listening), "the radio set again after the last wake, its receiver off until the next poll with the sleepy feature");
}

#[test]
fn a_hundred_wakes_that_lose_the_memory_go_on_from_the_hibernation_record_as_if_they_kept_it() {
    let mut rig = Rig::joined();
    let (since, written) = (rig.now(), port(&rig, |p| p.nv_written.len()));
    #[cfg(feature = "diagnostics")]
    let resets = rig.stack.resets();
    let hibernates = port(&rig, |p| p.hibernates);
    for _ in 0..100 {
        report_once(&mut rig, true);
    }
    assert_quiet(&rig, since, written);
    #[cfg(feature = "diagnostics")]
    assert_eq!(rig.stack.resets(), resets, "no start counted");
    #[cfg(feature = "diagnostics")]
    assert_eq!(rig.stack.reset_cause(), ResetCause::Wake);
    assert!(port(&rig, |p| p.hibernates) - hibernates >= 200, "a record before every deep sleep and none kept after a wake");
}

#[test]
fn a_wake_without_a_valid_record_is_a_reset_and_the_next_wake_is_quiet_again() {
    for spoil in [|r: &mut Vec<u8>| r[5] ^= 1, |r: &mut Vec<u8>| r.clear(), |r: &mut Vec<u8>| r.truncate(20)] {
        let mut rig = Rig::joined();
        report_once(&mut rig, true);
        sleep_deep(&mut rig);
        let (since, writes) = (rig.now(), port(&rig, |p| p.nv_writes));
        #[cfg(feature = "diagnostics")]
        let resets = rig.stack.resets().0;
        let last = *nwk_counters(&rig, 0).last().unwrap();
        let reserved = port(&rig, |p| u32::from_le_bytes(p.nv[&NvItem::Counters.id().get()][..4].try_into().unwrap()));
        {
            let mut air = rig.net.air.borrow_mut();
            let mut record = air.ports[rig.port].hibernated.clone().unwrap();
            spoil(&mut record);
            air.ports[rig.port].hibernated = Some(record);
        }
        restart(&mut rig, ResetCause::Wake);
        assert_eq!(port(&rig, |p| p.nv_writes), writes + if cfg!(feature = "diagnostics") { 2 } else { 1 }, "the counters with the start, and with the feature the diagnostics of a start that was no power-on");
        #[cfg(feature = "diagnostics")]
        assert_eq!(rig.stack.resets().0, resets + 1);
        rig.run(1_000);
        report_once(&mut rig, false);
        let counters = nwk_counters(&rig, since);
        assert!(reserved > last + 1, "{last} {reserved}");
        assert_eq!(counters[0], reserved, "a jump from {last} to the reservation");
        assert_eq!(announcements(&rig, since), 1, "a Device_annce");
        let (since, writes) = (rig.now(), port(&rig, |p| p.nv_writes));
        for _ in 0..3 {
            report_once(&mut rig, true);
        }
        assert_eq!(port(&rig, |p| p.nv_writes), writes);
        assert_eq!(announcements(&rig, since), 0);
    }
}

#[test]
fn a_record_is_not_taken_after_a_reset_nor_twice() {
    for cause in [ResetCause::Watchdog, ResetCause::Software, ResetCause::PowerOn] {
        let mut rig = Rig::joined();
        sleep_deep(&mut rig);
        let writes = port(&rig, |p| p.nv_writes);
        restart(&mut rig, cause);
        assert!(port(&rig, |p| p.nv_writes) > writes, "{cause:?}: a start that stores its counters");
    }
    let mut rig = Rig::joined();
    sleep_deep(&mut rig);
    restart(&mut rig, ResetCause::Wake);
    assert_eq!(port(&rig, |p| p.hibernated.clone()), None, "the record taken is given back empty");
    let writes = port(&rig, |p| p.nv_writes);
    restart(&mut rig, ResetCause::Wake);
    assert!(port(&rig, |p| p.nv_writes) > writes, "a second start from the same sleep is a reset");
}

#[test]
fn a_frame_of_the_parent_replayed_after_a_wake_without_memory_is_refused() {
    let mut rig = Rig::joined();
    report_once(&mut rig, true);
    let short = rig.stack.short_address();
    let old = {
        let air = rig.net.air.borrow();
        let to_me = |m: &&(u32, usize, Vec<u8>)| {
            let Some((mh, off)) = mac::Header::parse(&m.2) else { return false };
            let secured = nwk::Header::parse(&m.2[off..]).is_some_and(|(h, _)| h.security);
            m.1 != rig.port && mh.frame_type == mac::FRAME_DATA && mh.dst == mac::Addr::Short(short) && secured
        };
        air.log.iter().rfind(to_me).expect("a secured frame of the parent").2.clone()
    };
    sleep_deep(&mut rig);
    restart(&mut rig, ResetCause::Wake);
    let replays = |rig: &Rig| port(rig, |p| p.traces.iter().filter(|t| (t.kind, t.detail) == (trace::RX_DROP, trace::RX_REPLAY)).count());
    let before = replays(&rig);
    rig.net.air.borrow_mut().ports[rig.port].queue.push_front((old, 255));
    rig.stack.step();
    assert_eq!(replays(&rig), before + 1, "refused as a replay, before any newer frame of the parent was heard");
}

#[test]
fn a_cold_start_and_a_wake_read_a_known_number_of_records_and_the_wake_writes_none() {
    let mut rig = Rig::joined();
    sleep_deep(&mut rig);
    let (loads, writes) = port(&rig, |p| (p.nv_loads, p.nv_writes));
    restart(&mut rig, ResetCause::Wake);
    let (woken_loads, woken_writes) = port(&rig, |p| (p.nv_loads, p.nv_writes));
    assert_eq!((woken_loads - loads, woken_writes - writes), (WAKE_LOADS, 0), "a wake");
    restart(&mut rig, ResetCause::PowerOn);
    let (cold_loads, cold_writes) = port(&rig, |p| (p.nv_loads, p.nv_writes));
    assert_eq!((cold_loads - woken_loads, cold_writes - woken_writes), (COLD_LOADS, 1), "a cold start");
}

#[test]
fn a_sensor_that_wakes_without_memory_sends_what_one_that_kept_it_sends() {
    let run = |wake_without_memory: bool| {
        let mut rig = Rig::joined();
        let since = rig.now();
        let mut deadlines = vec![];
        for _ in 0..30 {
            report_once(&mut rig, wake_without_memory);
            deadlines.push(rig.stack.next_deadline(rig.now()));
        }
        let air = rig.net.air.borrow();
        (air.log.iter().filter(|e| e.1 == rig.port && e.0 >= since).cloned().collect::<Vec<_>>(), deadlines)
    };
    let (kept, lost) = (run(false), run(true));
    assert!(kept.0.len() >= 30);
    let polls = |log: &[(u32, usize, Vec<u8>)]| log.iter().filter(|e| e.2.first().is_some_and(|fc| fc & 7 == 3) && e.2.last() == Some(&0x04)).count();
    assert_eq!(polls(&kept.0), usize::from(cfg!(feature = "sleepy")), "a poll in the two and a half hours of a sensor polling every two hours");
    assert_eq!(lost.0, kept.0, "the same frames at the same times");
    assert_eq!(lost.1, kept.1, "the same deadline after every report");
}

#[test]
fn a_change_announced_before_a_sleep_that_loses_the_memory_is_reported_after_it() {
    let mut rig = Rig::joined();
    let short = rig.stack.short_address();
    rig.stack.stay_awake(zigbee::stack::Holder::Transaction, 1_000);
    rig.net.coord.zcl(short, MEASURED_VALUE.cluster, 0x00, 0x06, &[0x00, 0x00, 0x00, 0x29, 60, 0, 0, 0, 1, 0]);
    rig.run(1_000);
    assert_eq!(rig.net.coord.last_zcl(short, MEASURED_VALUE.cluster, 0x07).map(|f| f[2..].to_vec()), Some(vec![0x07, 0x00]), "a minimum interval of a minute");
    report_once(&mut rig, false);
    let value = rig.stack.with_app(|app, cx| {
        app.value += 7;
        cx.changed(MEASURED_VALUE);
        app.value
    });
    let before = rig.reports().len();
    let mut woken_from_the_record = 0;
    while rig.reports().len() == before && woken_from_the_record < 8 {
        rig.turn();
        if slept(rig.port).last().is_some_and(|s| s.depth == Depth::Deep) {
            restart(&mut rig, ResetCause::Wake);
            woken_from_the_record += 1;
        }
    }
    assert!(woken_from_the_record > 0, "through a deep sleep that lost the memory");
    assert_eq!(rig.reports()[before..], [value], "reported after the wake, from the record");
}

#[test]
fn a_record_whose_counters_reach_the_reservation_in_nv_is_a_reset() {
    for (ahead, quiet) in [(0, false), (1, true)] {
        let mut rig = Rig::joined();
        sleep_deep(&mut rig);
        let next = nwk_counters(&rig, 0).last().unwrap() + 1;
        {
            let mut air = rig.net.air.borrow_mut();
            let counters = air.ports[rig.port].nv.get_mut(&NvItem::Counters.id().get()).unwrap();
            counters[..4].copy_from_slice(&(next + ahead).to_le_bytes());
        }
        let writes = port(&rig, |p| p.nv_writes);
        restart(&mut rig, ResetCause::Wake);
        assert_eq!(port(&rig, |p| p.nv_writes) == writes, quiet, "the next NWK counter {next}, the reservation {}", next + ahead);
    }
    for (aps, quiet) in [(0, false), (u32::MAX, true)] {
        let mut rig = Rig::joined();
        sleep_deep(&mut rig);
        {
            let mut air = rig.net.air.borrow_mut();
            let counters = air.ports[rig.port].nv.get_mut(&NvItem::Counters.id().get()).unwrap();
            counters[4..].copy_from_slice(&aps.to_le_bytes());
        }
        let writes = port(&rig, |p| p.nv_writes);
        restart(&mut rig, ResetCause::Wake);
        assert_eq!(port(&rig, |p| p.nv_writes) == writes, quiet, "the APS reservation {aps}");
    }
}

#[test]
fn a_reservation_in_nv_cut_short_or_missing_is_a_reset() {
    let id = NvItem::Counters.id().get();
    for cut in [Some(7), Some(4), Some(0), None] {
        let mut rig = Rig::joined();
        sleep_deep(&mut rig);
        {
            let mut air = rig.net.air.borrow_mut();
            let nv = &mut air.ports[rig.port].nv;
            match cut {
                Some(n) => {
                    let counters = nv.get_mut(&id).unwrap();
                    counters[4..].copy_from_slice(&u32::MAX.to_le_bytes());
                    counters.truncate(n);
                }
                None => {
                    nv.remove(&id);
                }
            }
        }
        let writes = port(&rig, |p| p.nv_writes);
        restart(&mut rig, ResetCause::Wake);
        assert_ne!(port(&rig, |p| p.nv_writes), writes, "a record of {cut:?} octets for the reservation is none: the wake is a start that writes a new one");
    }
}

fn rejoin_requests(rig: &Rig, since: u32) -> usize {
    let frames = rig.net.nwk_sent_by(rig.port, since);
    frames.iter().filter(|(_, h, p)| h.frame_type == nwk::FRAME_CMD && p.first() == Some(&nwk::CMD_REJOIN_REQUEST)).count()
}

#[test]
fn a_wake_from_sleep_sends_neither_a_rejoin_nor_an_announce() {
    for wake_without_memory in [false, true] {
        let mut rig = Rig::joined();
        let since = rig.now();
        for _ in 0..100 {
            report_once(&mut rig, wake_without_memory);
        }
        assert_eq!((rejoin_requests(&rig, since), announcements(&rig, since)), (0, 0), "BDB 7.1 is for a start, not a wake (memory lost: {wake_without_memory})");
    }
    let mut rig = Rig::joined();
    let since = rig.now();
    restart(&mut rig, ResetCause::PowerOn);
    rig.run(1_000);
    report_once(&mut rig, false);
    assert_eq!((rejoin_requests(&rig, since), announcements(&rig, since)), (1, 1), "a cold start of the same sensor does both");
}
