use std::path::PathBuf;

use super::*;

fn entry(state: &str, min: Option<f64>, typ: Option<f64>, max: Option<f64>, unit: Unit) -> Entry {
    let source = [min, typ, max].iter().any(Option::is_some).then(|| "test".to_string());
    Entry { part: Part::Chip, state: state.into(), level: None, min, typ, max, unit, condition: "test".into(), source }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9 * b.abs().max(1.0)
}

#[test]
fn the_file_parses_and_every_number_in_it_has_its_source() {
    let all = parse(CURRENTS).unwrap();
    assert_eq!(currents(), all);
    let states: Vec<&str> = all.iter().map(|e| e.state.as_str()).collect();
    for want in ["rx", "tx", "mcu", "stall", "suspend", "deep", "deep_8k", "deep_16k", "deep_32k", "flash_program", "flash_erase", "led", "ldo", "board"] {
        assert!(states.contains(&want), "{want} in {states:?}");
    }
    for e in &all {
        assert_eq!(e.known(), e.source.is_some(), "{}: a number with its source, or neither", e.state);
        assert!(!e.condition.is_empty(), "{}", e.state);
    }
    let rx = all.iter().find(|e| e.state == "rx").unwrap();
    assert_eq!((rx.typ, rx.unit, rx.source.as_deref()), (Some(5.3), Unit::MilliAmp, Some("DS Table 15-3")));
    let tx: Vec<(Option<u8>, bool)> = all.iter().filter(|e| e.state == "tx").map(|e| (e.level, e.known())).collect();
    assert_eq!(tx, [(Some(0xA9), true), (Some(0x3F), false)]);
    let suspend = all.iter().find(|e| e.state == "suspend").unwrap();
    assert_eq!((suspend.low(), suspend.high()), (Some(0.03), Some(0.07)));
    for k32 in ["deep_k32", "deep_8k_k32", "deep_16k_k32", "deep_32k_k32"] {
        assert!(!all.iter().find(|e| e.state == k32).unwrap().known(), "{k32}: no source gives it");
    }
    let board = all.iter().find(|e| e.state == "board").unwrap();
    assert_eq!((board.part, board.known()), (Part::Board, false));
    let ldo = all.iter().find(|e| e.state == "ldo").unwrap();
    assert_eq!((ldo.part, ldo.low(), ldo.high()), (Part::Board, Some(0.002), Some(0.002)));
}

#[test]
fn a_value_without_a_source_is_refused_and_so_is_a_source_without_a_value() {
    let head = "[[chip]]\nstate = \"rx\"\nunit = \"mA\"\ncondition = \"c\"\n";
    assert!(parse(&format!("{head}typ = 5.3\nsource = \"DS\"\n")).is_ok());
    assert!(parse(head).is_ok());
    assert_eq!(parse(&format!("{head}typ = 5.3\n")).unwrap_err(), "rx: a value without a source");
    assert_eq!(parse(&format!("{head}max = 1\n")).unwrap_err(), "rx: a value without a source");
    assert_eq!(parse(&format!("{head}source = \"DS\"\n")).unwrap_err(), "rx: a source without a value");
}

#[test]
fn the_parser_refuses_what_it_does_not_read() {
    let ok = "[[chip]]\nstate = \"s\"\nunit = \"uA\"\ncondition = \"a \\\"quoted\\\" \\\\ text\"\nlevel = 0x3f\nmin = 1\ntyp = 2.5\nmax = 2.5\nsource = \"x\"\n";
    let e = &parse(ok).unwrap()[0];
    assert_eq!((e.level, e.min, e.typ, e.max, e.unit), (Some(0x3F), Some(1.0), Some(2.5), Some(2.5), Unit::MicroAmp));
    assert_eq!(e.condition, "a \"quoted\" \\ text");
    assert_eq!(parse(&format!("# c\n\n{ok}[[board]]\nstate = \"s\"\nunit = \"V\"\ncondition = \"c\"\n")).unwrap()[1].part, Part::Board);
    let bad = [
        ("state = \"s\"\n", "keys before the first [[chip]] or [[board]] table"),
        ("[[chip]]\nstate = \"s\"\nfoo = 1\n", "line 3: unknown key foo"),
        ("[[chip]]\nstate = s\n", "line 2: state: not a quoted text or a plain number: s"),
        ("[[chip]]\nstate = \"s\"\nstate = \"t\"\n", "line 3: state twice"),
        ("[[chip]]\nstate\n", "line 2: not key = value: state"),
        ("[[chip]]\nunit = \"mA\"\ncondition = \"c\"\n", "no state"),
        ("[[chip]]\nstate = \"s\"\ncondition = \"c\"\n", "s: no unit"),
        ("[[chip]]\nstate = \"s\"\nunit = \"A\"\ncondition = \"c\"\n", "s: unit A: mA, uA or V"),
        ("[[chip]]\nstate = \"s\"\nunit = \"mA\"\n", "s: no condition"),
        ("[[chip]]\nstate = \"s\"\nunit = 1\ncondition = \"c\"\n", "s: unit: a number where text belongs"),
        ("[[chip]]\nstate = \"s\"\nunit = \"mA\"\ncondition = \"c\"\nmin = \"1\"\n", "s: min: text where a number belongs"),
        ("[[chip]]\nstate = \"s\"\nunit = \"mA\"\ncondition = \"c\"\nlevel = 256\n", "s: level 256: 0..255"),
        ("[[chip]]\nstate = \"s\"\nunit = \"mA\"\ncondition = \"c\"\nlevel = 1.5\n", "s: level 1.5: 0..255"),
        ("[[chip]]\nstate = \"s\"\nunit = \"mA\"\ncondition = \"c\"\nmin = 2\nmax = 1\nsource = \"x\"\n", "s: min, typ and max out of order: [2.0, 1.0]"),
        ("[[chip]]\nstate = \"s\"\nunit = \"mA\"\ncondition = \"c\"\nmin = -1\n", "line 5: min: not a quoted text or a plain number: -1"),
        ("[[chip]]\nstate = \"s\"\nunit = \"mA\"\ncondition = \"a\"b\"\n", "line 4: condition: not a quoted text or a plain number: \"a\"b\""),
        ("[[chip]]\nstate = \"s\"\nunit = \"mA\"\ncondition = \"a\\n\"\n", "line 4: condition: not a quoted text or a plain number: \"a\\n\""),
        ("[[chip]]\nstate = \"s\"\nunit = \"mA\"\ncondition = \"c\"\n[[chip]]\nstate = \"s\"\nunit = \"uA\"\ncondition = \"d\"\n", "s twice"),
    ];
    for (file, want) in bad {
        assert_eq!(parse(file).unwrap_err(), want, "{file:?}");
    }
    let two_levels = "[[chip]]\nstate = \"tx\"\nlevel = 1\nunit = \"mA\"\ncondition = \"c\"\n[[chip]]\nstate = \"tx\"\nlevel = 2\nunit = \"mA\"\ncondition = \"c\"\n";
    assert_eq!(parse(two_levels).unwrap().len(), 2);
    let both_parts = "[[chip]]\nstate = \"s\"\nunit = \"mA\"\ncondition = \"c\"\n[[board]]\nstate = \"s\"\nunit = \"mA\"\ncondition = \"c\"\n";
    assert_eq!(parse(both_parts).unwrap().len(), 2);
}

#[test]
fn the_charge_sums_time_by_current_as_an_interval_in_ma_ms_and_mah() {
    let rx = entry("rx", None, Some(5.3), None, Unit::MilliAmp);
    let mcu = entry("mcu", Some(3.0), None, Some(7.0), Unit::MilliAmp);
    let deep = entry("deep_8k", None, Some(1.0), Some(3.1), Unit::MicroAmp);
    let q = charge(&[(&rx, 1000.0), (&mcu, 2000.0), (&deep, 3_600_000.0)]);
    assert!(near(q.low_ma_ms, 5300.0 + 6000.0 + 3600.0), "{q:?}");
    assert!(near(q.high_ma_ms, 5300.0 + 14000.0 + 11160.0), "{q:?}");
    assert!(near(q.low_mah(), 14900.0 / MS_PER_HOUR) && near(q.high_mah(), 30460.0 / MS_PER_HOUR));
    let (lo, hi) = q.mean_ma(1000.0);
    assert!(near(lo, 14.9) && near(hi, 30.46));
    assert!(q.complete());
    let hour = charge(&[(&entry("u", None, Some(1000.0), None, Unit::MicroAmp), MS_PER_HOUR)]);
    assert!(near(hour.low_mah(), 1.0) && near(hour.high_mah(), 1.0), "1000 uA for an hour is 1 mAh: {hour:?}");
}

#[test]
fn a_state_with_no_current_is_left_out_of_the_sum_and_named_but_only_when_time_was_spent_in_it() {
    let rx = entry("rx", None, Some(5.3), None, Unit::MilliAmp);
    let tx = entry("tx", None, None, None, Unit::MilliAmp);
    let stall = entry("stall", None, None, None, Unit::MilliAmp);
    let q = charge(&[(&rx, 10.0), (&tx, 2.0), (&stall, 0.0)]);
    assert!(near(q.low_ma_ms, 53.0) && near(q.high_ma_ms, 53.0), "{q:?}");
    assert_eq!(q.missing, ["tx"]);
    assert!(!q.complete());
    assert_eq!(charge(&[(&tx, 0.0)]), Charge::default());
}

#[test]
fn an_interval_takes_the_lowest_and_the_highest_figure_given() {
    let only_typ = entry("a", None, Some(2.0), None, Unit::MilliAmp);
    let typ_max = entry("b", None, Some(1.0), Some(3.0), Unit::MicroAmp);
    let min_typ = entry("c", Some(1.0), Some(2.0), None, Unit::MilliAmp);
    assert_eq!((only_typ.low(), only_typ.high()), (Some(2.0), Some(2.0)));
    assert_eq!((typ_max.low(), typ_max.high()), (Some(0.001), Some(0.003)));
    assert_eq!((min_typ.low(), min_typ.high()), (Some(1.0), Some(2.0)));
    assert_eq!(entry("d", None, None, None, Unit::MilliAmp).low(), None);
    assert_eq!([Unit::MilliAmp, Unit::MicroAmp, Unit::Volt].map(Unit::name), ["mA", "uA", "V"]);
    assert_eq!([Unit::MilliAmp, Unit::MicroAmp, Unit::Volt].map(Unit::scale), [1.0, 0.001, 1.0]);
}

fn gen_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../site/src/emulator/power/currents.gen.ts")
}

#[test]
fn currents_gen_ts_is_current() {
    let want = currents_ts(&currents());
    let path = gen_path();
    if std::env::var_os("POWER_WRITE_TS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &want).unwrap();
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(have == want, "{} is stale: POWER_WRITE_TS=1 cargo test --manifest-path emulator/rs/Cargo.toml -p power", path.display());
    assert!(want.contains("{ part: \"chip\", state: \"tx\", level: 0xa9, min: null, typ: 4.8, max: null, unit: \"mA\""), "{want}");
    assert!(want.contains("state: \"board\", level: null, min: null, typ: null, max: null, unit: \"mA\""));
}

fn synthetic() -> Vec<Entry> {
    let mut all = vec![
        entry("rx", None, Some(5.0), None, Unit::MilliAmp),
        entry("mcu", Some(3.0), None, Some(7.0), Unit::MilliAmp),
        entry("stall", None, None, None, Unit::MilliAmp),
        entry("suspend", Some(30.0), None, Some(70.0), Unit::MicroAmp),
        entry("deep_32k", None, Some(1.4), Some(3.5), Unit::MicroAmp),
        entry("deep_32k_k32", None, None, None, Unit::MicroAmp),
        entry("flash_program", None, Some(10.0), None, Unit::MilliAmp),
    ];
    all.push(Entry { level: Some(0xA9), ..entry("tx", None, Some(4.0), None, Unit::MilliAmp) });
    all.push(Entry { part: Part::Board, ..entry("ldo", None, Some(2.0), None, Unit::MicroAmp) });
    all.push(Entry { part: Part::Board, ..entry("board", None, None, None, Unit::MilliAmp) });
    all
}

fn hour() -> budget::Times {
    let mut slept = [[0.0; 2]; 5];
    slept[0][1] = 60.0;
    slept[4][1] = MS_PER_HOUR - 1000.0 - 60.0 - 40.0;
    budget::Times {
        ms: MS_PER_HOUR,
        awake_ms: 1000.0,
        stall_ms: 40.0,
        slept,
        rx_on_ms: 600.0,
        tx_mode_ms: 100.0,
        tx_ms: 80.0,
        tx_level: 0xA9,
        flash_program_ms: 2.0,
        flash_erase_ms: 0.0,
    }
}

#[test]
fn a_budget_splits_the_cpu_beside_the_radio_and_sums_time_by_current_per_part() {
    let b = budget::Budget::of(&hour(), &synthetic());
    let ms = |id: &str| b.row(id).unwrap().ms;
    assert_eq!((ms("rx"), ms("tx"), ms("mcu_radio"), ms("mcu"), ms("stall")), (600.0, 100.0, 700.0, 300.0, 40.0));
    assert_eq!((ms("ldo_u4"), ms("ldo_u6"), ms("board")), (MS_PER_HOUR, MS_PER_HOUR, MS_PER_HOUR));
    let mcu_radio = b.row("mcu_radio").unwrap();
    assert_eq!((mcu_radio.low_ma, mcu_radio.high_ma), (Some(0.0), Some(7.0)));
    let chip_lo = 600.0 * 5.0 + 100.0 * 4.0 + 300.0 * 3.0 + 60.0 * 0.03 + 2.0 * 10.0;
    let chip_hi = 600.0 * 5.0 + 100.0 * 4.0 + 700.0 * 7.0 + 300.0 * 7.0 + 60.0 * 0.07 + 2.0 * 10.0;
    assert!(near(b.low_ma_ms(Some(Part::Chip)), chip_lo) && near(b.high_ma_ms(Some(Part::Chip)), chip_hi), "{b:?}");
    assert!(near(b.low_ma_ms(Some(Part::Board)), 2.0 * 0.002 * MS_PER_HOUR));
    assert!(near(b.low_ma_ms(None), chip_lo + 2.0 * 0.002 * MS_PER_HOUR));
    let (lo, hi) = b.mean_ma(Some(Part::Chip));
    assert!(near(lo, chip_lo / MS_PER_HOUR) && near(hi, chip_hi / MS_PER_HOUR));
    let (dlo, dhi) = b.per_day_mah(Some(Part::Chip));
    assert!(near(dlo, 24.0 * chip_lo / MS_PER_HOUR) && near(dhi, 24.0 * chip_hi / MS_PER_HOUR), "an hour's mA·ms is its mean mA, a day's mAh 24 times that");
}

#[test]
fn a_budget_names_what_took_time_without_a_current_and_floors_a_timer_sleep_by_its_pads_alone_figure() {
    let b = budget::Budget::of(&hour(), &synthetic());
    let missing: Vec<&str> = b.missing(None).iter().map(|r| r.id.as_str()).collect();
    assert_eq!(missing, ["stall", "deep_32k_k32_timer", "board"]);
    assert_eq!(b.missing(Some(Part::Board)).len(), 1);
    let deep = b.row("deep_32k_k32_timer").unwrap();
    assert_eq!((deep.low_ma, deep.floor_ma), (None, Some(0.0014)));
    assert!(near(b.floor_ma_ms(None) - b.low_ma_ms(None), 0.0014 * deep.ms), "the floor adds the pads-alone figure for the timer sleep alone");
    assert_eq!(b.row("deep_k32_timer").unwrap().floor_ma, None, "no deep entry: no floor");
    let mut t = hour();
    t.tx_level = 0x3F;
    let b = budget::Budget::of(&t, &synthetic());
    assert_eq!(b.row("tx").unwrap().note, "no entry for TX level 0x3f in currents.toml");
    assert!(b.missing(None).iter().any(|r| r.id == "tx"));
}

#[test]
fn a_battery_life_has_its_shortest_end_only_when_nothing_is_missing() {
    let b = budget::Budget::of(&hour(), &synthetic());
    let (lo, _) = b.mean_ma(None);
    let life = b.life(100.0, false);
    assert!(near(life.longest_h.unwrap(), 100.0 / lo) && life.shortest_h.is_none(), "{life:?}");
    assert!(b.life(100.0, true).longest_h.unwrap() < life.longest_h.unwrap(), "the floor shortens the longest life");
    let known: Vec<Entry> = synthetic().into_iter().filter(Entry::known).collect();
    let mut t = hour();
    t.stall_ms = 0.0;
    t.slept[4] = [t.slept[4][1], 0.0];
    let b = budget::Budget::of(&t, &known);
    let complete: Vec<Entry> = known.iter().cloned().chain([Entry { part: Part::Board, ..entry("board", None, Some(1.0), None, Unit::MicroAmp) }]).collect();
    assert_eq!(b.missing(None).len(), 1, "the board has no entry at all: {:?}", b.missing(None));
    let b = budget::Budget::of(&t, &complete);
    assert!(b.missing(None).is_empty());
    let (lo, hi) = b.mean_ma(None);
    let life = b.life(100.0, false);
    assert!(near(life.longest_h.unwrap(), 100.0 / lo) && near(life.shortest_h.unwrap(), 100.0 / hi), "{life:?}");
    assert_eq!(b.life(0.0, false), budget::Life { longest_h: None, shortest_h: None });
    assert_eq!(budget::Budget::of(&budget::Times::default(), &complete).life(100.0, false).longest_h, None);
}

#[test]
fn the_times_scale_to_a_day_and_the_table_rounds_each_unit() {
    let day = hour().scaled(24.0);
    assert_eq!((day.ms, day.awake_ms, day.slept[0][1], day.tx_level), (budget::MS_PER_DAY, 24_000.0, 1440.0, 0xA9));
    assert_eq!([0.0, 0.0004, 0.0123456, 1.234].map(budget::fmt_current), ["0", "0.40 µA", "12.35 µA", "1.23 mA"]);
    assert_eq!([0.0, 0.00004, 0.0123, 2.0].map(budget::fmt_charge), ["0", "40.0 nAh", "12.3 µAh", "2.000 mAh"]);
    assert_eq!([0.5, 1234.0, 5_400_000.0].map(budget::fmt_ms), ["0.50 ms", "1.23 s", "1.50 h"]);
    assert_eq!([0.5, 0.000123].map(budget::fmt_share), ["50.00 %", "0.0123 %"]);
    let b = budget::Budget::of(&hour(), &synthetic());
    let table = b.table();
    assert!(table.contains("| Receiving | 14.40 s | 0.0167 % | 5.00 mA | 20.0 µAh |"), "{table}");
    assert!(table.contains("| CPU running beside the radio | 16.80 s | 0.0194 % | 0 – 7.00 mA | 0 – 32.7 µAh |"), "{table}");
    assert!(table.contains("| Deep sleep, 32 kB kept, 32 k clock running | 23.99 h | 99.97 % | **no source** (at least 1.40 µA [I]) | **?** | – |"), "{table}");
    assert!(table.contains("| The rest of the board | 24.00 h | 100.00 % | **no source** | **?** | – |"), "{table}");
    assert!(table.contains("| Suspend, 32 k clock running | 1.44 s | 0.0017 % | 30.00 µA – 70.00 µA | 12.0 nAh – 28.0 nAh |"), "{table}");
    assert!(!table.contains("Flash erasing"), "a state that took no time has no row: {table}");
    let summary = b.summary();
    assert!(summary.contains("at the battery: mean ") && summary.contains("without stall, deep_32k_k32_timer, board (no source)"), "{summary}");
}
