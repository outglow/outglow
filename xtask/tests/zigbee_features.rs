use memcap as _;

use std::collections::{BTreeMap, BTreeSet};

#[path = "../src/profiles.rs"]
mod profiles;

#[path = "../../crates/zigbee/build/limits.rs"]
mod limits;

use profiles::{CHECKED_LIMITS, FEATURES, IMAGES, LIMITS, NONE, PROFILES, SLEEPS_DEEP};

type Features = BTreeMap<String, Vec<String>>;

const OUTSIDE_PROFILES: [&str; 6] = ["eui64", "extra-default-reports", "finding-binding", "fwlog", "sender-check", "touchlink-initiator"];

const ROUTER_LIGHT: [&str; 10] =
    ["blackbox", "diagnostics", "fragmentation", "green-power-proxy", "groups", "ota-client", "parent", "profile-router", "router", "touchlink-target"];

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

fn read(manifest: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(manifest)).unwrap()
}

fn declared() -> Features {
    parse(&read("crates/zigbee/Cargo.toml"))
}

fn expand(all: &Features, name: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut todo: Vec<&str> = all[name].iter().map(String::as_str).collect();
    while let Some(f) = todo.pop() {
        if out.insert(f.to_string()) {
            todo.extend(all.get(f).into_iter().flatten().map(String::as_str));
        }
    }
    out
}

fn profiles(all: &Features) -> Vec<&str> {
    all.keys().map(String::as_str).filter(|n| n.starts_with("profile-")).collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| n.to_string()).collect()
}

#[test]
fn the_parser_reads_one_section_and_skips_comments() {
    let all = parse("[package]\nname = \"x\"\n\n[features]\n# a = [\"no\"]\ndefault = []\nb = [\"c\", \"dep:d\"] # why\n\n[dependencies]\ne = []\n");
    assert_eq!(all, Features::from([("default".to_string(), vec![]), ("b".to_string(), vec!["c".to_string(), "dep:d".to_string()])]));
}

#[test]
fn nothing_is_on_by_default() {
    assert_eq!(declared()["default"], Vec::<String>::new());
}

#[test]
fn the_features_and_profiles_of_the_design_are_declared() {
    let all = declared();
    let names: Vec<&str> = all.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "blackbox",
            "default",
            "diagnostics",
            "eui64",
            "extra-default-reports",
            "finding-binding",
            "fragmentation",
            "fwlog",
            "green-power-proxy",
            "groups",
            "ota-client",
            "parent",
            "poll-control",
            "power-config",
            "profile-end-device",
            "profile-router",
            "profile-router-light",
            "profile-sleepy-sensor",
            "router",
            "sender-check",
            "sleepy",
            "touchlink-initiator",
            "touchlink-target",
            "zcl-client",
        ]
    );
}

#[test]
fn a_feature_brings_what_it_cannot_do_without() {
    let all = declared();
    assert_eq!(expand(&all, "router"), set(&["green-power-proxy"]));
    assert_eq!(expand(&all, "parent"), set(&["router", "green-power-proxy"]));
    assert_eq!(expand(&all, "blackbox"), set(&["diagnostics"]));
    assert_eq!(expand(&all, "poll-control"), set(&["sleepy", "zcl-client"]));
    let leaves = ["green-power-proxy", "touchlink-target", "touchlink-initiator", "ota-client", "fragmentation", "groups", "diagnostics", "sleepy", "power-config", "fwlog", "zcl-client", "finding-binding", "eui64", "sender-check", "extra-default-reports"];
    for leaf in leaves {
        assert_eq!(all[leaf], Vec::<String>::new(), "{leaf}");
    }
}

#[test]
fn the_profiles_expand_to_the_sets_of_the_design() {
    let all = declared();
    assert_eq!(expand(&all, "profile-end-device"), set(&["groups", "zcl-client"]));
    assert_eq!(expand(&all, "profile-sleepy-sensor"), set(&["sleepy", "power-config", "poll-control", "zcl-client"]));
    assert_eq!(expand(&all, "profile-router"), set(&["router", "parent", "green-power-proxy", "groups", "fragmentation"]));
    assert_eq!(expand(&all, "profile-router-light"), set(&ROUTER_LIGHT));
}

#[test]
fn the_bulb_profile_is_every_feature_but_the_sleepy_ones_and_those_outside_profiles() {
    let all = declared();
    let mut left: BTreeSet<String> = all.keys().filter(|n| !n.starts_with("profile-") && *n != "default").cloned().collect();
    left.retain(|n| !expand(&all, "profile-router-light").contains(n));
    assert_eq!(left, set(&["sleepy", "power-config", "poll-control", "fwlog", "touchlink-initiator", "zcl-client", "finding-binding", "eui64", "sender-check", "extra-default-reports"]));
}

#[test]
fn every_feature_is_in_a_profile_or_on_the_list_of_those_outside() {
    let all = declared();
    let in_profiles: BTreeSet<String> = profiles(&all).into_iter().flat_map(|p| expand(&all, p)).collect();
    let features: BTreeSet<String> = all.keys().filter(|n| !n.starts_with("profile-") && *n != "default").cloned().collect();
    let outside: BTreeSet<String> = features.difference(&in_profiles).cloned().collect();
    assert_eq!(outside, set(&OUTSIDE_PROFILES));
}

#[test]
fn the_crates_on_the_stack_name_its_features_and_none_takes_its_defaults() {
    for (manifest, features) in [
        ("crates/bulb-tc32/Cargo.toml", None),
        ("crates/bulb-sim/Cargo.toml", Some("\"profile-router-light\"")),
        ("crates/zigbee-sense/Cargo.toml", None),
        ("crates/zigbee-bulb/Cargo.toml", None),
        ("crates/zigbee-sensors/Cargo.toml", None),
        ("crates/outglow/Cargo.toml", Some("\"blackbox\", \"profile-router-light\"")),
    ] {
        let text = read(manifest);
        let line = text.lines().find(|l| l.starts_with("zigbee = {")).unwrap();
        let tail = features.map_or(String::new(), |f| format!(", features = [{f}]"));
        assert_eq!(line, format!("zigbee = {{ path = \"../zigbee\", default-features = false{tail} }}"), "{manifest}");
    }
}

#[test]
fn the_ble_stack_does_not_depend_on_the_zigbee_stack() {
    assert!(!read("crates/ble/Cargo.toml").lines().any(|l| l.starts_with("zigbee")));
}

#[test]
fn the_stack_does_not_depend_on_itself_so_its_tests_take_the_features_of_the_command() {
    assert!(!read("crates/zigbee/Cargo.toml").lines().any(|l| l.starts_with("zigbee = ")));
}

#[test]
fn the_table_of_xtask_names_every_profile_and_every_feature() {
    let all = declared();
    let names: Vec<String> = PROFILES.iter().map(|p| format!("profile-{}", p.name)).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(sorted, profiles(&all));
    assert!(PROFILES.iter().zip(&names).all(|(p, n)| p.zigbee[0] == *n), "the first feature of a row is its profile");
    assert!(PROFILES.iter().flat_map(|p| &p.zigbee[1..]).all(|f| OUTSIDE_PROFILES.contains(f)), "a row adds only features outside the profiles");
    let features: BTreeSet<&str> = all.keys().map(String::as_str).filter(|n| !n.starts_with("profile-") && *n != "default").collect();
    assert_eq!(FEATURES.iter().copied().collect::<BTreeSet<_>>(), features);
    assert_eq!(FEATURES.len(), features.len());
    assert!(!all.contains_key(NONE));
}

#[test]
fn the_profiles_with_an_image_are_the_bulb_s_and_the_sensor_s() {
    let tc32 = parse(&read("crates/bulb-tc32/Cargo.toml"));
    let with: Vec<&str> = PROFILES.iter().filter(|p| p.tc32).map(|p| p.name).collect();
    assert_eq!(with, ["router-light", "sleepy-sensor"]);
    assert_eq!(tc32["sensor"], ["dep:zigbee-sensors"]);
    let bulb = &PROFILES[0];
    assert!(bulb.tc32, "the bulb's profile comes first: it has the most tests");
    let mut default = bulb.firmware.to_vec();
    default.push("zigbee/profile-router-light");
    assert_eq!(default, tc32["default"]);
    assert_eq!(tc32["sense"], ["dep:zigbee-sense"]);
    assert_eq!(bulb.zigbee, ["profile-router-light"]);
    assert!(PROFILES.iter().filter(|p| !p.tc32).all(|p| p.firmware.is_empty()));
}

#[test]
fn ci_tests_every_other_profile_and_none_side_by_side() {
    let ci = read(".github/workflows/ci.yml");
    let line = ci.lines().find_map(|l| l.trim().strip_prefix("profile: [")).unwrap();
    let matrix: Vec<&str> = line.trim_end_matches(']').split(", ").collect();
    let want: Vec<&str> = PROFILES[1..].iter().map(|p| p.name).chain([NONE]).collect();
    assert_eq!(matrix, want);
}

#[test]
fn every_image_is_built_from_features_of_the_firmware_and_a_profile_of_the_stack_with_an_image() {
    let tc32 = parse(&read("crates/bulb-tc32/Cargo.toml"));
    assert_eq!(IMAGES[0].name, "bulb", "the default image comes first");
    for i in IMAGES {
        assert!(i.firmware.iter().all(|f| tc32.contains_key(*f) && *f != "default"), "{}", i.name);
        let stack = PROFILES.iter().find(|p| p.zigbee[0] == i.stack).unwrap_or_else(|| panic!("{}: no profile {}", i.name, i.stack));
        assert!(stack.tc32, "{}", i.name);
        assert_eq!(i.lamp, i.name != "sensor", "{}: every image a lamp's but the sensor's", i.name);
        assert_eq!(i.firmware.contains(&SLEEPS_DEEP), i.name == "sensor", "{}: only the sensor's image sleeps deep", i.name);
    }
    let names: Vec<&str> = IMAGES.iter().map(|i| i.name).collect();
    assert_eq!(names, ["bulb", "bulb-noble", "bulb-nosense", "bulb-trace", "sensor"]);
    let with: BTreeSet<&str> = IMAGES.iter().map(|i| i.stack).collect();
    let tc32_profiles: BTreeSet<&str> = PROFILES.iter().filter(|p| p.tc32).map(|p| p.zigbee[0]).collect();
    assert_eq!(with, tc32_profiles);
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
    assert_eq!(LIMITS, limits::NAMES);
    let all = declared();
    let sets = PROFILES.iter().flat_map(|p| [p.limits, p.image_limits]).chain(CHECKED_LIMITS.iter().map(|c| c.2));
    for set in sets {
        let env = |k: &str| set.iter().find(|(n, _)| limits::var(n) == k).map(|(_, v)| v.to_string());
        assert!(limits::generated(env).is_ok(), "{set:?}");
        assert!(set.iter().all(|(n, v)| LIMITS.contains(n) && limits::parse(n, &v.to_string()) == Ok(*v) && *v <= limits::MAX), "{set:?}");
    }
    assert!(CHECKED_LIMITS.iter().all(|c| c.1.iter().all(|f| all.contains_key(*f))));
    assert!(PROFILES.iter().all(|p| p.limits.is_empty()), "no profile of today sets a size: the bulb's NV records are pinned to its own");
    let images: Vec<_> = PROFILES.iter().map(|p| (p.name, p.image_limits)).filter(|(_, l)| !l.is_empty()).collect();
    assert_eq!(images, [("router-light", &[("HEARD", 0)][..])], "only the bulb's images drop a table, one no NV record holds");
}

#[test]
fn the_lamp_has_the_features_of_the_stack_under_the_same_names_each_turning_on_its_namesake() {
    let stack = declared();
    let lamp = parse(&read("crates/zigbee-light/Cargo.toml"));
    assert_eq!(lamp.keys().collect::<Vec<_>>(), stack.keys().collect::<Vec<_>>());
    for (name, list) in &stack {
        let own = format!("zigbee/{name}");
        let want: Vec<String> = match name.starts_with("profile-") || name == "default" {
            true => list.clone(),
            false => std::iter::once(own).chain(list.iter().cloned()).collect(),
        };
        assert_eq!(lamp[name], want, "{name}");
    }
}
