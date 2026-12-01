#![forbid(unsafe_code)]
use memcap as _;

#[path = "../../zigbee-light/tests/sim.rs"]
mod sim;

mod airtime;
mod diagnostics;
mod endpoints;
mod nv_sense;
mod nv_snapshot;
mod objects;
mod settings;
mod zcl;

use zigbee_bulb::{ProductApp, SETTINGS};
use zigbee_light::{Identity, LightApp};
use zigbee_sense::Sensing;

type Bulb = ProductApp<Sensing<LightApp>>;
type Net = sim::NetOf<Bulb>;

impl sim::SimApp for Bulb {
    fn build(now: u32, identity: &Identity) -> Self {
        let clusters = [LightApp::clusters(identity), &[SETTINGS], &zigbee_sense::CLUSTERS].concat().leak();
        let sensing = Sensing::new(now, LightApp::new(now, identity), identity.manufacturer_code, clusters);
        ProductApp::new(sensing, identity.manufacturer_code, true, clusters)
    }

    fn polled_always(&self) -> bool {
        self.app().on()
    }
}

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
