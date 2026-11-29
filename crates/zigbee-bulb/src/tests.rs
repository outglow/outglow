extern crate std;
use std::boxed::Box;

use zigbee::mac::Role;
use zigbee::stack::Stack;
use zigbee_light::{Identity, LightApp};
use zigbee_sim::{Air, SimHal};

use super::{endpoint_clusters, endpoint_clusters_len, ProductApp, ProductStack, ENDPOINT, SETTINGS};
use zigbee::stack::Application;

pub(crate) const COLOUR: Identity = Identity {
    manufacturer: "t",
    model: "t",
    sw_build: "t",
    manufacturer_code: 0x1141,
    app_version: 1,
    hw_version: 1,
    color_temperature: true,
    ct_min: 153,
    ct_max: 454,
    color: true,
    image_type: 0x0390,
    file_version: 1,
    touchlink_master_key: None,
    install_code: None,
    role: Role::Router,
    mains_powered: true,
};

pub(crate) fn stack_at(now: u32, identity: Identity) -> ProductStack<SimHal, LightApp> {
    stack_with(now, identity, false, LightApp::clusters(&identity))
}

fn stack_with(now: u32, identity: Identity, ble: bool, clusters: &'static [u16]) -> ProductStack<SimHal, LightApp> {
    let air = Air::new();
    air.borrow_mut().now = now;
    let id = air.borrow_mut().add_port(0x00124B0000000042);
    Stack::with(SimHal { air, id, bx: Box::new(zigbee::BlackBox::EMPTY) }, identity.node(), |now| ProductApp::new(LightApp::new(now, &identity), identity.manufacturer_code, ble, clusters))
}

#[test]
fn the_settings_cluster_is_taken_only_with_ble_and_the_node_s_code_on_endpoint_1() {
    const LAMP: &[u16] = LightApp::clusters(&COLOUR);
    static WITH: [u16; endpoint_clusters_len(LAMP, true, &[])] = endpoint_clusters(LAMP, true, &[]);
    let without = stack_at(1_000, COLOUR);
    assert_eq!(without.app().endpoint(0).unwrap().in_clusters, LAMP, "the lamp's list alone");
    assert!(!without.app().manufacturer(ENDPOINT, SETTINGS, 0x1141), "no BLE, no settings");
    let with = stack_with(1_000, COLOUR, true, &WITH);
    assert_eq!(with.app().endpoint(0).unwrap().in_clusters, [LAMP, &[SETTINGS]].concat());
    assert!(with.app().manufacturer(ENDPOINT, SETTINGS, 0x1141));
    assert!(!with.app().manufacturer(ENDPOINT, SETTINGS, 0x1234), "another code");
    assert!(!with.app().manufacturer(2, SETTINGS, 0x1141), "another endpoint");
    assert!(!with.app().manufacturer(ENDPOINT, 0xFC5E, 0x1141), "another cluster: the lamp's, which has none");
}

#[test]
fn the_ble_counters_are_attributes_of_diagnostics_only_under_the_node_s_code_on_endpoint_1() {
    let s = stack_at(1_000, COLOUR);
    let listed = |ep: u8, mfr: Option<u16>| {
        let mut ids = std::vec::Vec::new();
        s.app().attributes(ep, 0x0B05, mfr, &mut |id, _| ids.push(id));
        ids
    };
    let ours = listed(ENDPOINT, Some(0x1141));
    assert!(ours.contains(&0x5048) && ours.iter().all(|id| (0x5040..0x5060).contains(id)), "the BLE counters of the product: {ours:x?}");
    assert_eq!(listed(ENDPOINT, None), [], "ZCL8 2.3.3: an attribute of a manufacturer is none of the standard ones");
    assert_eq!(listed(ENDPOINT, Some(0x1234)), [], "nor of another manufacturer");
    assert_eq!(listed(2, Some(0x1141)), [], "nor on another endpoint");
}
