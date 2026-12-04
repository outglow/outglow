extern crate std;
use std::boxed::Box;

use bulb_core::colour::ColorMode;
use bulb_core::command::{LevelFade, PowerOnBehavior, Shown, StateReport};
use zigbee::mac::Role;
use zigbee::stack::basic::PowerSource;
use zigbee::stack::Event;
use zigbee_light::{Light, LightStackExt};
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

#[test]
fn the_clusters_of_the_endpoint_are_the_lamp_s_then_the_settings_with_ble_then_the_others() {
    const LAMP: [u16; 2] = [0x0000, 0x0006];
    assert_eq!(endpoint_clusters_len(&LAMP, true, &[0x0406]), 4);
    assert_eq!(endpoint_clusters::<4>(&LAMP, true, &[0x0406]), [0x0000, 0x0006, SETTINGS, 0x0406]);
    assert_eq!(endpoint_clusters::<3>(&LAMP, false, &[0x0406]), [0x0000, 0x0006, 0x0406]);
}

fn fading(left_ms: u32) -> StateReport {
    StateReport {
        on: true,
        level: 200,
        power_on_behavior: PowerOnBehavior::Previous,
        startup_level: 0xFF,
        color_temp: 250,
        startup_color_temp: 0xFFFF,
        color_mode: ColorMode::Temperature,
        hue: 0,
        sat: 0,
        x: 0,
        y: 0,
        hue_moving: false,
        level_fade: Some(LevelFade { at: 100, to: 200, left_ms }),
        ct_fade_ms: None,
        colour_fading: false,
        candle: false,
        shown: Shown { level: 100, mireds: 250, hue: 0, sat: 0 },
    }
}

#[test]
fn the_product_hands_on_the_lamp_s_commands_deadline_polls_and_basic() {
    let mut s = stack_at(1_000, COLOUR);
    let on_off = s.app().commands(ENDPOINT, 0x0006, false);
    assert!(!on_off.is_empty() && on_off == s.app().app().commands(ENDPOINT, 0x0006, false), "the lamp's On/Off commands: {on_off:?}");
    s.set_light(&fading(3_000));
    assert_eq!(s.app().next_deadline(1_000, true), Some(4_000), "the end of the lamp's fade");
    assert!(!s.app().wants_poll(true));
    s.with_cx(|app, cx| app.event(cx, Event::Identify { ep: ENDPOINT, seconds: 3 }));
    assert!(s.app().wants_poll(true), "the lamp's blink waits for the light");
    assert_eq!(s.basic(), s.app().app().basic(&COLOUR.node()));
    assert_eq!(s.basic().map(|b| b.power_source), Some(PowerSource::Mains));
    assert!(core::ptr::eq(s.app().lamp(), s.app().app()));
    assert!(core::ptr::eq(s.app_mut().app_mut(), s.app().app()));
}

#[test]
fn the_state_of_the_product_follows_the_lamp_s() {
    let s = stack_at(1_000, COLOUR);
    let (mut all, mut lamp) = (std::string::String::new(), std::string::String::new());
    s.app().dump_state(&mut all).unwrap();
    s.app().app().dump_state(&mut lamp).unwrap();
    let tail = all.strip_prefix(lamp.as_str()).expect("the lamp's state first");
    assert_eq!(tail, "ble_mode On\nble_window 20\nble_active false\nble_counters BleCounters { lends: 0, ms: 0, lend_max_us: 0, connections: 0, disconnects: 0, links_lost: 0, events: 0, events_skipped: 0 }\n");
}

struct Guarded {
    lamp: LightApp,
    woken: std::vec::Vec<zigbee::hal::Wake>,
    hooks: Hooks,
}

#[derive(Default)]
struct Hooks {
    settled: bool,
    ready: bool,
    spreads: bool,
    raw: bool,
    tables: [u8; 3],
    loaded: Option<[Option<u8>; 3]>,
    commissioned: std::vec::Vec<zigbee::stack::CommissioningStatus>,
    shown: std::vec::Vec<u8>,
}

const HOOKED_COMMISSIONING: zigbee::stack::Commissioning = zigbee::stack::Commissioning { tclk_attempts_max: 9, rejoin_interval_ms: 1_234, ..zigbee::stack::Commissioning::AUTO };

impl Application for Guarded {
    fn endpoint(&self, index: usize) -> Option<zigbee::stack::Endpoint> {
        self.lamp.endpoint(index)
    }
    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, zigbee::stack::AttrInfo)) {
        self.lamp.attributes(ep, cluster, mfr, each)
    }
    fn read<H: zigbee::hal::Hal>(&mut self, cx: &mut zigbee::stack::Cx<'_, H>, at: zigbee::stack::Attr, out: &mut zigbee::util::Long) {
        self.lamp.read(cx, at, out)
    }
    fn write<H: zigbee::hal::Hal>(&mut self, cx: &mut zigbee::stack::Cx<'_, H>, at: zigbee::stack::Attr, value: &[u8]) {
        self.lamp.write(cx, at, value)
    }
    fn command<H: zigbee::hal::Hal>(&mut self, cx: &mut zigbee::stack::Cx<'_, H>, c: &zigbee::stack::ZclCommand<'_>, rsp: &mut zigbee::util::Long) -> Option<zigbee::stack::Status> {
        self.lamp.command(cx, c, rsp)
    }
    fn ota_allowed(&self, stage: zigbee::stack::OtaStage) -> bool {
        stage == zigbee::stack::OtaStage::Continue
    }
    fn power_descriptor(&self, _node: &zigbee::stack::NodeInfo) -> zigbee::stack::PowerDescriptor {
        zigbee::stack::PowerDescriptor::battery(zigbee::stack::PowerDescriptor::RECHARGEABLE, 100)
    }
    fn accepts(&self, _ep: u8, cluster: u16, _request: zigbee::stack::Request, _from: zigbee::stack::Peer) -> bool {
        cluster != 0x0006
    }
    fn woke<H: zigbee::hal::Hal>(&mut self, _cx: &mut zigbee::stack::Cx<'_, H>, why: zigbee::hal::Wake) {
        self.woken.push(why);
    }
    fn settled(&self) -> bool {
        self.hooks.settled
    }
    fn ready(&self) -> bool {
        self.hooks.ready
    }
    fn tables_bytes(&self) -> [u8; 3] {
        self.hooks.tables
    }
    fn tables_bytes_loaded(&mut self, bytes: [Option<u8>; 3]) {
        self.hooks.loaded = Some(bytes);
    }
    fn raw_frame<H: zigbee::hal::Hal>(&mut self, _cx: &mut zigbee::stack::Cx<'_, H>, _mpdu: &[u8], _rssi: i8) -> bool {
        self.hooks.raw
    }
    fn announces(&self, at: zigbee::stack::Attr) -> bool {
        at.cluster == 0x0006
    }
    fn spreads_reports(&self) -> bool {
        self.hooks.spreads
    }
    fn commissioning(&self) -> zigbee::stack::Commissioning {
        HOOKED_COMMISSIONING
    }
    fn commissioned<H: zigbee::hal::Hal>(&mut self, _cx: &mut zigbee::stack::Cx<'_, H>, status: zigbee::stack::CommissioningStatus) {
        self.hooks.commissioned.push(status);
    }
}

impl Light for Guarded {
    fn lamp(&self) -> &LightApp {
        &self.lamp
    }
    fn lamp_mut(&mut self) -> &mut LightApp {
        &mut self.lamp
    }
    fn shown<H: zigbee::hal::Hal>(&mut self, _cx: &mut zigbee::stack::Cx<'_, H>, s: &StateReport) {
        self.hooks.shown.push(s.level);
    }
}

#[test]
fn the_product_hands_on_what_an_application_that_overrides_them_answers() {
    use zigbee::stack::{OtaStage, Peer, PowerDescriptor, Request};
    let air = Air::new();
    let id = air.borrow_mut().add_port(0x00124B0000000043);
    let mut s = Stack::with(SimHal { air, id, bx: Box::new(zigbee::BlackBox::EMPTY) }, COLOUR.node(), |now| {
        ProductApp::new(Guarded { lamp: LightApp::new(now, &COLOUR), woken: std::vec::Vec::new(), hooks: Hooks::default() }, COLOUR.manufacturer_code, false, LightApp::clusters(&COLOUR))
    });
    let p = s.app();
    assert_eq!((p.ota_allowed(OtaStage::Start), p.ota_allowed(OtaStage::Continue)), (false, true), "the application's OTA gate");
    assert_eq!(p.power_descriptor(&COLOUR.node()), PowerDescriptor::battery(PowerDescriptor::RECHARGEABLE, 100));
    let from = Peer { short: 0x1234, ep: 1, ext: None };
    assert_eq!((p.accepts(ENDPOINT, 0x0006, Request::Bind, from), p.accepts(ENDPOINT, 0x0008, Request::Command(0), from)), (false, true), "the application's sender check");
    s.with_cx(|app, cx| app.woke(cx, zigbee::hal::Wake::Input(1)));
    assert_eq!(s.app().app().woken, [zigbee::hal::Wake::Input(1)]);
}

#[test]
fn the_product_hands_on_the_hooks_of_the_stack_that_the_application_overrides() {
    use zigbee::stack::{Attr, CommissioningStatus};
    let air = Air::new();
    let id = air.borrow_mut().add_port(0x00124B0000000044);
    let mut s = Stack::with(SimHal { air, id, bx: Box::new(zigbee::BlackBox::EMPTY) }, COLOUR.node(), |now| {
        ProductApp::new(Guarded { lamp: LightApp::new(now, &COLOUR), woken: std::vec::Vec::new(), hooks: Hooks::default() }, COLOUR.manufacturer_code, false, LightApp::clusters(&COLOUR))
    });
    for (settled, ready, spreads, raw) in [(false, true, false, true), (true, false, true, false)] {
        let h = &mut s.app_mut().app_mut().hooks;
        (h.settled, h.ready, h.spreads, h.raw) = (settled, ready, spreads, raw);
        let p = s.app();
        assert_eq!((p.settled(), p.ready(), p.spreads_reports()), (settled, ready, spreads));
        assert_eq!(s.with_cx(|app, cx| app.raw_frame(cx, &[0x00], -40)), raw);
    }
    for tables in [[1, 2, 3], [0, 0, 7]] {
        s.app_mut().app_mut().hooks.tables = tables;
        assert_eq!(s.app().tables_bytes(), tables);
    }
    s.app_mut().tables_bytes_loaded([Some(4), None, Some(6)]);
    assert_eq!(s.app().app().hooks.loaded, Some([Some(4), None, Some(6)]));
    let at = |cluster: u16| Attr { ep: ENDPOINT, cluster, id: 0, mfr: None };
    assert_eq!((s.app().announces(at(0x0006)), s.app().announces(at(0x0008))), (true, false));
    assert_eq!(s.app().commissioning(), HOOKED_COMMISSIONING);
    s.with_cx(|app, cx| app.commissioned(cx, CommissioningStatus::NoNetwork));
    assert_eq!(s.app().app().hooks.commissioned, [CommissioningStatus::NoNetwork]);
    let report = fading(3_000);
    s.with_cx(|app, cx| app.shown(cx, &report));
    assert_eq!(s.app().app().hooks.shown, [report.level], "the light shown, handed to the application");
}

#[test]
fn the_record_bound_covers_the_lamp_s_records_and_the_product_s() {
    assert_eq!((super::RECORD.get(), super::NV_LAST, LightApp::NV_LAST), (18, 23, 23));
}
