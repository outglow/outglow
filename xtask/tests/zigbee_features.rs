use memcap as _;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[path = "../src/profiles.rs"]
mod profiles;

use profiles::{IMAGES, LIMITS, PROFILES, SLEEPS_DEEP};

type Features = BTreeMap<String, Vec<String>>;

const STACK: &str = "https://github.com/outglow/zigbee";

fn parse(manifest: &str) -> Features {
    manifest
        .lines()
        .map(|l| l.split('#').next().unwrap().trim())
        .skip_while(|l| *l != "[features]")
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .filter_map(|l| l.split_once('='))
        .map(|(name, list)| (name.trim().to_string(), serde_json::from_str(list).unwrap()))
        .collect()
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read(manifest: &str) -> String {
    std::fs::read_to_string(root().join(manifest)).unwrap()
}

fn stack_dir() -> PathBuf {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = std::process::Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--manifest-path"])
        .arg(root().join("Cargo.toml"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let zigbee = meta["packages"].as_array().unwrap().iter().find(|p| p["name"] == "zigbee").unwrap();
    assert!(zigbee["source"].as_str().unwrap().starts_with(&format!("git+{STACK}?rev=")), "{}", zigbee["source"]);
    Path::new(zigbee["manifest_path"].as_str().unwrap()).parent().unwrap().to_path_buf()
}

fn declared() -> Features {
    parse(&std::fs::read_to_string(stack_dir().join("Cargo.toml")).unwrap())
}

fn revs(manifest: &str) -> Vec<String> {
    read(manifest).lines().filter_map(|l| l.split_once(&format!("git = \"{STACK}\", rev = \"")).map(|(_, r)| r.split('"').next().unwrap().to_string())).collect()
}

#[test]
fn the_parser_reads_one_section_and_skips_comments() {
    let all = parse("[package]\nname = \"x\"\n\n[features]\n# a = [\"no\"]\ndefault = []\nb = [\"c\", \"dep:d\"] # why\n\n[dependencies]\ne = []\n");
    assert_eq!(all, Features::from([("default".to_string(), vec![]), ("b".to_string(), vec!["c".to_string(), "dep:d".to_string()])]));
}

#[test]
fn every_workspace_takes_the_stack_at_one_revision() {
    let root_revs = revs("Cargo.toml");
    assert_eq!(root_revs.len(), 6, "zigbee, zigbee-light, zigbee-sim, zb-crypto, bulb-core and memcap");
    let rev = &root_revs[0];
    assert_eq!(rev.len(), 40, "a full commit, not a branch or a short name");
    for (manifest, n) in [("Cargo.toml", 6), ("crates/bulb-tc32/Cargo.toml", 4), ("emulator/rs/scenarios/Cargo.toml", 1), ("emulator/rs/web/Cargo.toml", 2)] {
        let found = revs(manifest);
        assert_eq!(found.len(), n, "{manifest}");
        assert!(found.iter().all(|r| r == rev), "{manifest}: {found:?}, not {rev}");
        assert!(!read(manifest).contains("[patch"), "{manifest}");
    }
    for lock in ["Cargo.lock", "crates/bulb-tc32/Cargo.lock", "emulator/rs/Cargo.lock", "emulator/rs/web/Cargo.lock"] {
        let sources: BTreeSet<&str> = read(lock).leak().lines().filter_map(|l| l.strip_prefix("source = \"git+")).collect();
        assert_eq!(sources, BTreeSet::from([format!("{STACK}?rev={rev}#{rev}\"").leak() as &str]), "{lock}");
    }
}

#[test]
fn the_crates_on_the_stack_name_its_features_and_none_takes_its_defaults() {
    let root = read("Cargo.toml");
    assert!(root.lines().any(|l| l.starts_with(&format!("zigbee = {{ git = \"{STACK}\", rev = \"")) && l.ends_with("\", default-features = false }")));
    for (manifest, features) in [
        ("crates/bulb-sim/Cargo.toml", Some("\"profile-router-light\"")),
        ("crates/zigbee-sense/Cargo.toml", None),
        ("crates/zigbee-bulb/Cargo.toml", None),
        ("crates/outglow/Cargo.toml", Some("\"blackbox\"")),
    ] {
        let text = read(manifest);
        let line = text.lines().find(|l| l.starts_with("zigbee = {")).unwrap();
        let tail = features.map_or(String::new(), |f| format!(", features = [{f}]"));
        assert_eq!(line, format!("zigbee = {{ workspace = true{tail} }}"), "{manifest}");
    }
    let tc32 = read("crates/bulb-tc32/Cargo.toml");
    let line = tc32.lines().find(|l| l.starts_with("zigbee = {")).unwrap();
    assert!(line.ends_with("\", default-features = false }"), "{line}");
}

#[test]
fn the_ble_stack_does_not_depend_on_the_zigbee_stack() {
    assert!(!read("crates/ble/Cargo.toml").lines().any(|l| l.starts_with("zigbee")));
}

#[test]
fn every_profile_of_the_table_is_a_profile_of_the_stack() {
    let all = declared();
    assert_eq!(all["default"], Vec::<String>::new());
    for p in PROFILES {
        assert!(p.zigbee[0].starts_with("profile-"));
        assert!(p.zigbee.iter().all(|f| all.contains_key(*f)), "{}", p.zigbee[0]);
    }
}

#[test]
fn every_image_is_built_from_features_of_the_firmware_and_a_profile_of_the_stack() {
    let tc32 = parse(&read("crates/bulb-tc32/Cargo.toml"));
    assert_eq!(IMAGES[0].name, "bulb", "the default image comes first");
    let mut default = IMAGES[0].firmware.to_vec();
    let bulb = format!("zigbee/{}", IMAGES[0].stack);
    default.push(&bulb);
    assert_eq!(default, tc32["default"]);
    assert_eq!(tc32["sensor"], ["dep:zigbee-sensors"]);
    assert_eq!(tc32["sense"], ["dep:zigbee-sense"]);
    for i in IMAGES {
        assert!(i.firmware.iter().all(|f| tc32.contains_key(*f) && *f != "default"), "{}", i.name);
        assert!(PROFILES.iter().any(|p| p.zigbee[0] == i.stack), "{}: no profile {}", i.name, i.stack);
        assert_eq!(i.lamp, i.name != "sensor", "{}: every image a lamp's but the sensor's", i.name);
        assert_eq!(i.firmware.contains(&SLEEPS_DEEP), i.name == "sensor", "{}: only the sensor's image sleeps deep", i.name);
    }
    let names: Vec<&str> = IMAGES.iter().map(|i| i.name).collect();
    assert_eq!(names, ["bulb", "bulb-noble", "bulb-nosense", "bulb-trace", "sensor"]);
    let with: BTreeSet<&str> = IMAGES.iter().map(|i| i.stack).collect();
    let profiles: BTreeSet<&str> = PROFILES.iter().map(|p| p.zigbee[0]).collect();
    assert_eq!(with, profiles, "a profile of the table is one of an image");
}

#[test]
fn the_nightly_build_builds_every_image_profile() {
    let ci = read(".github/workflows/ci.yml");
    let job = ci.split("\n  nightly-build:\n").nth(1).unwrap().split("\n\n").next().unwrap();
    let built: Vec<&str> = job.lines().filter_map(|l| l.trim().strip_prefix("cargo xtask build --profile ")).collect();
    let want: Vec<&str> = IMAGES[1..].iter().map(|i| i.name).collect();
    assert_eq!(built, want);
}

#[test]
fn the_limits_xtask_sets_are_those_the_stack_s_build_script_reads() {
    let script = std::fs::read_to_string(stack_dir().join("build/limits.rs")).unwrap();
    let names = script.lines().find_map(|l| l.strip_prefix("pub const NAMES: [&str; 16] = [")).unwrap().trim_end_matches("];");
    let names: Vec<&str> = names.split(", ").map(|n| n.trim_matches('"')).collect();
    assert_eq!(LIMITS.to_vec(), names);
    for set in PROFILES.iter().flat_map(|p| [p.limits, p.image_limits]) {
        assert!(set.iter().all(|(n, v)| LIMITS.contains(n) && *v <= 255), "{set:?}");
    }
    assert!(PROFILES.iter().all(|p| p.limits.is_empty()), "no profile of today sets a size: the bulb's NV records are pinned to its own");
    let images: Vec<_> = PROFILES.iter().map(|p| (p.zigbee[0], p.image_limits)).filter(|(_, l)| !l.is_empty()).collect();
    assert_eq!(images, [("profile-router-light", &[("HEARD", 0)][..])], "only the bulb's images drop a table, one no NV record holds");
}
