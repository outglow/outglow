#[path = "../build/limits.rs"]
mod limits;

use limits::{generated, parse, var, MAX, NAMES};

#[test]
fn a_size_is_a_decimal_number_of_entries_up_to_what_an_octet_counts() {
    assert_eq!(parse("BTT", "9"), Ok(9));
    assert_eq!(parse("BTT", " 0\n"), Ok(0));
    assert_eq!(parse("CHILDREN", "255"), Ok(MAX));
    assert_eq!(parse("CHILDREN", "256"), Err("ZIGBEE_CHILDREN=256: more than the 255 entries a ZDO management response counts in its octet".into()));
    assert_eq!(parse("BTT", "0x10"), Err("ZIGBEE_BTT=\"0x10\": not a number of entries".into()));
    assert_eq!(parse("BTT", "-1"), Err("ZIGBEE_BTT=\"-1\": not a number of entries".into()));
    assert_eq!(var("APS_DUPS"), "ZIGBEE_APS_DUPS");
}

#[test]
fn the_generated_file_sets_only_what_the_environment_names() {
    let none = generated(|_| None).unwrap();
    assert_eq!(none.lines().count(), NAMES.len());
    assert!(none.lines().zip(NAMES).all(|(l, n)| l == format!("pub const {n}: Option<usize> = None;")), "{none}");
    let some = generated(|k| (k == "ZIGBEE_CHILDREN").then(|| "0".to_string())).unwrap();
    assert!(some.contains("pub const CHILDREN: Option<usize> = Some(0);\npub const INDIRECT: Option<usize> = None;\n"), "{some}");
    assert_eq!(generated(|k| (k == "ZIGBEE_HELD").then(|| "many".to_string())), Err("ZIGBEE_HELD=\"many\": not a number of entries".into()));
}

#[test]
fn every_configurable_size_is_a_constant_of_the_limits() {
    let source = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/stack/limits.rs")).unwrap();
    for n in NAMES {
        assert!(source.contains(&format!("pub const {n}: usize = or(set::{n}, role::{n});")), "{n}");
    }
    assert_eq!(source.matches(" = or(set::").count(), NAMES.len());
}
