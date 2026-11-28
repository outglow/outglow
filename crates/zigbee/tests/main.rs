#![forbid(unsafe_code)]
use memcap as _;

mod sim;

#[cfg(all(feature = "parent", feature = "diagnostics"))]
type Bulb = zigbee::stack::LightApp;

mod app_events;
mod application;
mod aps;
#[cfg(feature = "zcl-client")]
mod aps_acked;
mod basic;
mod battery;
mod build_limits;
mod client;
mod clusters;
mod colour;
mod commissioning;
mod conflicts;
mod deadlines;
#[cfg(feature = "diagnostics")]
mod diagnostics;
mod end_device;
mod end_device_keys;
mod end_device_sleepy;
mod factory_reset;
#[cfg(feature = "finding-binding")]
#[cfg_attr(not(all(feature = "router", feature = "sleepy", feature = "groups", feature = "zcl-client")), allow(unused))]
mod finding_binding;
#[cfg(feature = "fragmentation")]
mod fragments;
mod frame_counters;
mod fuzz;
mod frames;
#[cfg(feature = "green-power-proxy")]
mod green_power;
mod hal_defaults;
mod hibernation;
mod identify;
mod joining;
mod keys;
mod light_bursts;
mod light_model;
mod mac_rx;
mod memory;
mod minimal;
mod neighbors;
mod network;
mod nv;
mod nv_battery;
#[cfg(all(feature = "parent", feature = "diagnostics"))]
mod nv_snapshot;
#[cfg(feature = "router")]
mod nwk_commands;
mod objects;
#[cfg(feature = "ota-client")]
mod ota;
mod ota_sleepy;
#[cfg(all(feature = "parent", feature = "sleepy"))]
mod pairs;
#[cfg(feature = "parent")]
mod parent;
mod persistence;
mod poll_control;
mod receive;
mod relay;
mod reporting;
mod settings;
#[cfg(feature = "sleepy")]
mod sim_activity;
mod sim_radio;
mod sleep_loop;
mod sleepy_commissioning;
mod sleepy_radio;
mod start_up;
mod steering;
#[cfg(feature = "touchlink-target")]
mod touchlink;
#[cfg(feature = "router")]
mod traces;
mod util;
mod zcl;
mod zdo;
mod zdo_end_device;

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
