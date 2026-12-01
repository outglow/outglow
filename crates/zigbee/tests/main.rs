#![forbid(unsafe_code)]
use memcap as _;

mod sim;

mod build_limits;
mod app_events;
mod application;
mod aps;
mod basic;
mod battery;
mod client_side;
mod commissioning;
mod conflicts;
mod end_device_keys;
mod factory_reset;
#[cfg(feature = "fragmentation")]
mod fragments;
mod frame_counters;
mod fuzz;
mod frames;
#[cfg(feature = "groups")]
mod groups;
#[cfg(feature = "green-power-proxy")]
mod green_power;
mod hibernation;
mod identify;
mod joining;
mod keys;
mod mac_rx;
mod neighbors;
mod nv_battery;
#[cfg(feature = "router")]
mod nwk_commands;
#[cfg(feature = "ota-client")]
mod ota;
mod ota_sleepy;
mod poll_control;
mod receive;
mod relay;
mod reporting;
#[cfg(feature = "sleepy")]
mod sim_activity;
mod sleep_loop;
mod sleepy_commissioning;
mod sleepy_radio;
mod start_up;
mod steering;
#[cfg(feature = "router")]
mod traces;
mod util;
mod zcl;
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
