use memcap as _;

#[path = "../../zigbee-light/tests/sim.rs"]
mod sim;

#[path = "../../zigbee-light/tests/nv_snapshot.rs"]
mod nv_snapshot;

mod clusters;
mod nv;
mod polling;
mod sense;

use zigbee_light::{Identity, LightApp};
use zigbee_sense::{Sensing, CLUSTERS};

type Bulb = Sensing<LightApp>;
type Net = sim::NetOf<Bulb>;

impl sim::SimApp for Bulb {
    fn build(now: u32, identity: &Identity) -> Self {
        let clusters = [LightApp::clusters(identity), &CLUSTERS].concat().leak();
        Sensing::new(now, LightApp::new(now, identity), identity.manufacturer_code, clusters)
    }

    fn polled_always(&self) -> bool {
        self.on()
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
