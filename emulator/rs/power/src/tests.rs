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
