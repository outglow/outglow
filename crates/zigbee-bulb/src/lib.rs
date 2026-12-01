#![forbid(unsafe_code)]
#![no_std]
#![doc = include_str!("../README.md")]
#[cfg(test)]
extern crate std;

mod ble_diag;
mod nv;
mod objects;
#[cfg(test)]
mod tests;

use bulb_core::command::StateReport;
use zigbee::hal::{AppItem, Hal, Wake};
use zigbee::stack::basic::BasicInfo;
use zigbee::stack::zcl_codes::CLUSTER_REVISION;
use zigbee::stack::{Application, Attr, AttrInfo, Commissioning, CommissioningStatus, Cx, Endpoint, Event, NodeInfo, OtaStage, Peer, PowerDescriptor, ReportDefault, Request, Stack, Status, ZclCommand};
use zigbee::util::{le, Long};
use zigbee_light::{Light, LightApp};

pub use ble_diag::BleCounters;
pub use zigbee::stack::ble_ev;

pub const ENDPOINT: u8 = 1;
pub const SETTINGS: u16 = 0xFC5F;
pub const RECORD: AppItem = AppItem::new(18);
#[doc = include_str!("../docs/nv-last.md")]
pub const NV_LAST: u8 = if RECORD.get() > LightApp::NV_LAST { RECORD.get() } else { LightApp::NV_LAST };
pub const BLE_WINDOW_DEFAULT_MIN: u16 = 20;
pub const BLE_WINDOW_MAX_MIN: u16 = 1440;

const PROFILE_HA: u16 = 0x0104;
const DIAGNOSTICS: u16 = 0x0B05;
const T_BOOL: u8 = 0x10;
const T_U16: u8 = 0x21;
const T_ENUM8: u8 = 0x30;
const A_BLE_MODE: u16 = 0x0000;
const A_BLE_WINDOW: u16 = 0x0001;
const SETTINGS_ATTRS: [(u16, u8, bool); 4] = [(A_BLE_MODE, T_ENUM8, true), (A_BLE_WINDOW, T_U16, true), (0x0002, T_BOOL, false), (CLUSTER_REVISION, T_U16, false)];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BleMode {
    On,
    Window,
    Off,
}

impl BleMode {
    pub(crate) fn from_u8(v: u8) -> Option<BleMode> {
        match v {
            0 => Some(BleMode::On),
            1 => Some(BleMode::Window),
            2 => Some(BleMode::Off),
            _ => None,
        }
    }

    pub(crate) fn to_u8(self) -> u8 {
        match self {
            BleMode::On => 0,
            BleMode::Window => 1,
            BleMode::Off => 2,
        }
    }
}

#[doc = include_str!("../docs/endpoint-clusters.md")]
pub const fn endpoint_clusters_len(lamp: &[u16], ble: bool, more: &[u16]) -> usize {
    lamp.len() + ble as usize + more.len()
}

#[doc = include_str!("../docs/endpoint-clusters.md")]
pub const fn endpoint_clusters<const N: usize>(lamp: &[u16], ble: bool, more: &[u16]) -> [u16; N] {
    assert!(N == endpoint_clusters_len(lamp, ble, more), "room for the lamp's clusters, the BLE settings and the others");
    let mut all = [SETTINGS; N];
    let (head, rest) = all.split_at_mut(lamp.len());
    head.copy_from_slice(lamp);
    rest.split_at_mut(ble as usize).1.copy_from_slice(more);
    all
}

#[doc = include_str!("../docs/product-app.md")]
pub struct ProductApp<A> {
    app: A,
    clusters: &'static [u16],
    manufacturer_code: u16,
    ble: bool,
    ble_mode: BleMode,
    ble_window: u16,
    ble_active: bool,
    ble_counters: BleCounters,
}

pub type ProductStack<H, A> = Stack<H, ProductApp<A>>;

impl<A> ProductApp<A> {
    #[doc = include_str!("../docs/product-app-new.md")]
    #[inline(always)]
    pub fn new(app: A, manufacturer_code: u16, ble: bool, clusters: &'static [u16]) -> Self {
        ProductApp {
            app,
            clusters,
            manufacturer_code,
            ble,
            ble_mode: BleMode::On,
            ble_window: BLE_WINDOW_DEFAULT_MIN,
            ble_active: false,
            ble_counters: BleCounters::default(),
        }
    }

    pub fn app(&self) -> &A {
        &self.app
    }

    pub fn app_mut(&mut self) -> &mut A {
        &mut self.app
    }

    fn settings_value(&self, id: u16, out: &mut Long) {
        match id {
            A_BLE_MODE => out.u8(self.ble_mode.to_u8()),
            A_BLE_WINDOW => out.u16(self.ble_window),
            CLUSTER_REVISION => out.u16(1),
            _ => out.u8(self.ble_active as u8),
        }
    }

    fn settings_ok(id: u16, value: &[u8]) -> bool {
        let v = le(value) as u16;
        match id {
            A_BLE_MODE => BleMode::from_u8(v as u8).is_some(),
            _ => (1..=BLE_WINDOW_MAX_MIN).contains(&v),
        }
    }

    fn settings_write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, id: u16, value: &[u8]) {
        let v = le(value) as u16;
        match id {
            A_BLE_MODE => self.ble_mode = BleMode::from_u8(v as u8).unwrap_or(BleMode::On),
            _ => self.ble_window = v,
        }
        self.store_settings(cx);
    }

    fn forget(&mut self) {
        self.ble_mode = BleMode::On;
        self.ble_window = BLE_WINDOW_DEFAULT_MIN;
    }
}

impl<A: Light> Application for ProductApp<A> {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        match index.checked_sub(1) {
            None => self.app.endpoint(0).map(|e| Endpoint { in_clusters: self.clusters, ..e }),
            Some(i) => objects::OBJECTS.get(i).map(objects::endpoint),
        }
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if cluster == DIAGNOSTICS {
            if (ep, mfr) == (ENDPOINT, Some(self.manufacturer_code)) {
                ble_diag::attributes(each);
            }
            return;
        }
        if let Some(o) = objects::object(ep) {
            return objects::each_attribute(o, each);
        }
        if cluster != SETTINGS {
            return self.app.attributes(ep, cluster, mfr, each);
        }
        for &(id, ty, writable) in SETTINGS_ATTRS.iter() {
            each(id, AttrInfo { ty, writable, reportable: false });
        }
    }

    fn read<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        if at.cluster == DIAGNOSTICS {
            return out.u32(self.ble_value(at.id).unwrap_or(0));
        }
        match objects::object(at.ep) {
            Some(o) => self.object_value(cx, o, at.id, out),
            None if at.cluster == SETTINGS => self.settings_value(at.id, out),
            None => self.app.read(cx, at, out),
        }
    }

    fn check(&self, at: Attr, value: &[u8]) -> Status {
        let valid = match objects::object(at.ep) {
            Some(o) => objects::value_ok(o, value),
            None if at.cluster == SETTINGS => Self::settings_ok(at.id, value),
            None => return self.app.check(at, value),
        };
        if valid {
            Status::SUCCESS
        } else {
            Status::INVALID_VALUE
        }
    }

    fn write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, value: &[u8]) {
        let object = objects::object(at.ep);
        if object.is_none() && at.cluster != SETTINGS {
            return self.app.write(cx, at, value);
        }
        self.app.lamp_mut().settle_counts(cx.now());
        match object {
            Some(o) => self.object_write(cx, o, value),
            None => self.settings_write(cx, at.id, value),
        }
    }

    fn commands(&self, ep: u8, cluster: u16, generated: bool) -> &[u8] {
        self.app.commands(ep, cluster, generated)
    }

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, rsp: &mut Long) -> Option<Status> {
        self.app.command(cx, c, rsp)
    }

    fn manufacturer(&self, ep: u8, cluster: u16, code: u16) -> bool {
        (cluster == SETTINGS && self.ble && ep == ENDPOINT && code == self.manufacturer_code) || self.app.manufacturer(ep, cluster, code)
    }

    fn tick<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        self.app.tick(cx, now);
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, joined: bool) {
        self.load_settings(cx);
        self.app.restore(cx, joined);
    }

    fn factory_reset<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.app.factory_reset(cx);
        self.forget();
    }

    fn reset_to_defaults<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        if self.ble {
            self.forget();
            self.store_settings(cx);
        }
        self.app.reset_to_defaults(cx);
    }

    fn settled(&self) -> bool {
        self.app.settled()
    }

    fn ready(&self) -> bool {
        self.app.ready()
    }

    fn tables_bytes(&self) -> [u8; 3] {
        self.app.tables_bytes()
    }

    fn tables_bytes_loaded(&mut self, bytes: [Option<u8>; 3]) {
        self.app.tables_bytes_loaded(bytes);
    }

    fn raw_frame<H: Hal>(&mut self, cx: &mut Cx<'_, H>, mpdu: &[u8], rssi: i8) -> bool {
        self.app.raw_frame(cx, mpdu, rssi)
    }

    fn next_deadline(&self, now: u32, joined: bool) -> Option<u32> {
        self.app.next_deadline(now, joined)
    }

    fn wants_poll(&self, joined: bool) -> bool {
        self.app.wants_poll(joined)
    }

    fn announces(&self, at: Attr) -> bool {
        self.app.announces(at)
    }

    fn spreads_reports(&self) -> bool {
        self.app.spreads_reports()
    }

    fn default_reports(&self) -> &'static [ReportDefault] {
        self.app.default_reports()
    }

    fn commissioning(&self) -> Commissioning {
        self.app.commissioning()
    }

    fn commissioned<H: Hal>(&mut self, cx: &mut Cx<'_, H>, status: CommissioningStatus) {
        self.app.commissioned(cx, status);
    }

    #[inline(always)]
    fn event<H: Hal>(&mut self, cx: &mut Cx<'_, H>, event: Event<'_>) {
        self.app.event(cx, event);
    }

    fn ota_allowed(&self, stage: OtaStage) -> bool {
        self.app.ota_allowed(stage)
    }

    fn basic(&self, node: &NodeInfo) -> Option<BasicInfo> {
        self.app.basic(node)
    }

    fn power_descriptor(&self, node: &NodeInfo) -> PowerDescriptor {
        self.app.power_descriptor(node)
    }

    fn accepts(&self, ep: u8, cluster: u16, request: Request, from: Peer) -> bool {
        self.app.accepts(ep, cluster, request, from)
    }

    fn woke<H: Hal>(&mut self, cx: &mut Cx<'_, H>, why: Wake) {
        self.app.woke(cx, why);
    }

    fn dump_state(&self, w: &mut dyn core::fmt::Write) -> core::fmt::Result {
        self.app.dump_state(w)?;
        let ProductApp { app: _, clusters: _, manufacturer_code: _, ble: _, ble_mode, ble_window, ble_active, ble_counters } = self;
        writeln!(w, "ble_mode {ble_mode:?}")?;
        writeln!(w, "ble_window {ble_window:?}")?;
        writeln!(w, "ble_active {ble_active:?}")?;
        writeln!(w, "ble_counters {ble_counters:?}")
    }
}

impl<A: Light> Light for ProductApp<A> {
    #[inline(always)]
    fn lamp(&self) -> &LightApp {
        self.app.lamp()
    }

    #[inline(always)]
    fn lamp_mut(&mut self) -> &mut LightApp {
        self.app.lamp_mut()
    }

    fn shown<H: Hal>(&mut self, cx: &mut Cx<'_, H>, s: &StateReport) {
        self.app.shown(cx, s);
    }
}

#[doc = include_str!("../docs/product-stack-ext.md")]
pub trait ProductStackExt {
    fn ble_mode(&self) -> BleMode;

    fn ble_window_minutes(&self) -> u16;

    fn set_ble_active(&mut self, active: bool);
    #[doc = include_str!("../docs/set-ble-counters.md")]
    fn set_ble_counters(&mut self, c: BleCounters);

    fn ble_counters(&self) -> BleCounters;
}

impl<H: Hal, A: Light> ProductStackExt for Stack<H, ProductApp<A>> {
    fn ble_mode(&self) -> BleMode {
        self.app().ble_mode
    }

    fn ble_window_minutes(&self) -> u16 {
        self.app().ble_window
    }

    fn set_ble_active(&mut self, active: bool) {
        self.app_mut().ble_active = active;
    }

    fn set_ble_counters(&mut self, c: BleCounters) {
        self.with_cx(|app, cx| app.ble_counted(cx, c));
    }

    fn ble_counters(&self) -> BleCounters {
        self.app().ble_counters
    }
}
