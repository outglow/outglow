#![forbid(unsafe_code)]
use memcap as _;

#[path = "../../../zigbee-light/tests/sim.rs"]
mod sim;

#[path = "../nv_snapshot.rs"]
mod nv_snapshot;

use zigbee_bulb::{ProductApp, SETTINGS};
use zigbee_light::{Identity, LightApp};

type Bulb = ProductApp<LightApp>;

impl sim::SimApp for Bulb {
    fn build(now: u32, identity: &Identity) -> Self {
        let clusters = [LightApp::clusters(identity), &[SETTINGS]].concat().leak();
        ProductApp::new(LightApp::new(now, identity), identity.manufacturer_code, true, clusters)
    }
}

impl nv_snapshot::Product for Bulb {
    const NV_LAST: u8 = zigbee_bulb::NV_LAST;
}
