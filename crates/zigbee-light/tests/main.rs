#![forbid(unsafe_code)]
use memcap as _;

mod sim;

#[cfg(all(feature = "parent", feature = "diagnostics"))]
type Bulb = zigbee_light::LightApp;

mod application;
#[cfg(feature = "zcl-client")]
mod aps_acked;
mod client;
mod clusters;
mod colour;
mod deadlines;
#[cfg(feature = "diagnostics")]
mod diagnostics;
mod end_device;
mod end_device_sleepy;
#[cfg(feature = "finding-binding")]
#[cfg_attr(not(all(feature = "router", feature = "sleepy", feature = "groups", feature = "zcl-client")), allow(unused))]
mod finding_binding;
mod hal_defaults;
mod light_aps;
mod light_basic;
mod light_bursts;
mod light_model;
mod memory;
mod minimal;
mod network;
mod nv;
#[cfg(all(feature = "parent", feature = "diagnostics"))]
mod nv_snapshot;
mod objects;
#[cfg(all(feature = "parent", feature = "sleepy"))]
mod pairs;
#[cfg(feature = "parent")]
mod parent;
mod persistence;
mod settings;
mod sim_radio;
#[cfg(feature = "touchlink-target")]
mod touchlink;
mod zcl;
mod zdo;

#[test]
fn every_file_of_tests_is_a_module_of_this_binary() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let main = std::fs::read_to_string(dir.join("main.rs")).unwrap();
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.unwrap().file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".rs").map(str::to_string))
        .filter(|n| n != "main")
        .collect();
    files.sort();
    let missing: Vec<&String> = files.iter().filter(|n| !main.lines().any(|l| l == format!("mod {n};"))).collect();
    assert!(missing.is_empty(), "tests/main.rs does not declare {missing:?}: autotests is off, so they would not be built");
}
