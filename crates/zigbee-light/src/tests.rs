extern crate std;
use std::boxed::Box;

use zigbee::mac::Role;
use zigbee::stack::Stack;
use zigbee_sim::{Air, SimHal};

use super::{Identity, LightStack, NewLightStack};

pub(crate) const IDENTITY: Identity = Identity {
    manufacturer: "t",
    model: "t",
    sw_build: "t",
    manufacturer_code: 0x1141,
    app_version: 1,
    hw_version: 1,
    color_temperature: false,
    ct_min: 153,
    ct_max: 454,
    color: false,
    image_type: 0x0390,
    file_version: 1,
    touchlink_master_key: None,
    install_code: None,
    role: match Role::ROUTER {
        Some(router) => router,
        None => Role::EndDevice { rx_on_when_idle: true },
    },
    mains_powered: true,
    ble: false,
};

pub(crate) const COLOUR: Identity = Identity { color: true, color_temperature: true, ..IDENTITY };

pub(crate) fn stack_at(now: u32, identity: Identity) -> LightStack<SimHal> {
    let air = Air::new();
    air.borrow_mut().now = now;
    let id = air.borrow_mut().add_port(0x00124B0000000042);
    Stack::new(SimHal { air, id, bx: Box::new(zigbee::BlackBox::EMPTY) }, identity)
}

pub(crate) fn set_now(s: &mut LightStack<SimHal>, now: u32) {
    s.hal.air.borrow_mut().now = now;
}
