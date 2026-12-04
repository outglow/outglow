use super::{BleMode, ProductApp, PROFILE_HA};
use zigbee::hal::Hal;
use zigbee::stack::zcl_codes::CLUSTER_REVISION;
use zigbee::stack::{AttrInfo, Cx, Endpoint};
use zigbee::util::Long;

pub(crate) const ANALOG_INPUT: u16 = 0x000C;
pub(crate) const ANALOG_VALUE: u16 = 0x000E;
pub(crate) const BINARY_INPUT: u16 = 0x000F;
pub(crate) const BINARY_VALUE: u16 = 0x0011;
pub(crate) const MULTISTATE_VALUE: u16 = 0x0014;

pub(crate) const A_ACTIVE_TEXT: u16 = 0x0004;
pub(crate) const A_STATE_TEXT: u16 = 0x000E;
pub(crate) const A_DESCRIPTION: u16 = 0x001C;
pub(crate) const A_INACTIVE_TEXT: u16 = 0x002E;
pub(crate) const A_MAX_PRESENT: u16 = 0x0041;
pub(crate) const A_MIN_PRESENT: u16 = 0x0045;
pub(crate) const A_NUMBER_OF_STATES: u16 = 0x004A;
pub(crate) const A_OUT_OF_SERVICE: u16 = 0x0051;
pub(crate) const A_PRESENT_VALUE: u16 = 0x0055;
pub(crate) const A_RESOLUTION: u16 = 0x006A;
pub(crate) const A_STATUS_FLAGS: u16 = 0x006F;
pub(crate) const A_ENGINEERING_UNITS: u16 = 0x0075;
pub(crate) const A_APPLICATION_TYPE: u16 = 0x0100;

pub(crate) const T_BOOL: u8 = 0x10;
pub(crate) const T_BITMAP8: u8 = 0x18;
pub(crate) const T_U16: u8 = 0x21;
pub(crate) const T_U32: u8 = 0x23;
pub(crate) const T_ENUM16: u8 = 0x31;
pub(crate) const T_SINGLE: u8 = 0x39;
pub(crate) const T_STRING: u8 = 0x42;
pub(crate) const T_ARRAY: u8 = 0x48;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Value {
    RelaysLost,
    MacRetries,
    BleShare,
    Neighbors,
    Children,
    AllowChildren,
    BleWindow,
    BleMode,
    BleRunning,
}

pub(crate) struct Object {
    pub ep: u8,
    pub cluster: u16,
    pub value: Value,
    pub ble: bool,
    pub description: &'static str,
    pub units: Option<u16>,
    pub app_type: u32,
    pub range: (f32, f32, f32),
    pub texts: &'static [&'static str],
}

const UNIT_PERCENT: u16 = 98;
const UNIT_MINUTES: u16 = 72;
const UNIT_NONE: u16 = 95;
const APP_COUNT: u32 = 0x000C_0000;
const APP_PERCENT_OTHER: u32 = 0x0004_FFFF;
const APP_INPUT_OTHER: u32 = 0x00FF_FFFF;
const APP_ANALOG_VALUE_OTHER: u32 = 0x02FF_FFFF;
const APP_BINARY_INPUT_OTHER: u32 = 0x03FF_FFFF;
const APP_BINARY_VALUE_OTHER: u32 = 0x05FF_FFFF;
const APP_MULTISTATE_VALUE_OTHER: u32 = 0x13FF_FFFF;
const COUNT_MAX: f32 = 16_777_216.0;
const NO_RANGE: (f32, f32, f32) = (0.0, 0.0, 0.0);
pub(crate) const BLE_MODES: [&str; 3] = ["Always on", "Power-on window", "Off"];

#[doc = include_str!("../docs/objects.md")]
pub(crate) const OBJECTS: [Object; 9] = [
    Object { ep: 2, cluster: ANALOG_INPUT, value: Value::RelaysLost, ble: false, description: "Relayed frames lost", units: Some(UNIT_NONE), app_type: APP_COUNT,
             range: (0.0, COUNT_MAX, 1.0), texts: &[] },
    Object { ep: 3, cluster: ANALOG_INPUT, value: Value::MacRetries, ble: false, description: "MAC retries per APS message", units: Some(UNIT_NONE),
             app_type: APP_INPUT_OTHER, range: (0.0, 12.0, 0.01), texts: &[] },
    Object { ep: 4, cluster: ANALOG_INPUT, value: Value::BleShare, ble: true, description: "Radio time lent to BLE", units: Some(UNIT_PERCENT),
             app_type: APP_PERCENT_OTHER, range: (0.0, 100.0, 0.1), texts: &[] },
    Object { ep: 5, cluster: ANALOG_INPUT, value: Value::Neighbors, ble: false, description: "Router neighbours", units: Some(UNIT_NONE), app_type: APP_COUNT,
             range: (0.0, zigbee::stack::limits::NEIGHBORS as f32, 1.0), texts: &[] },
    Object { ep: 6, cluster: ANALOG_INPUT, value: Value::Children, ble: false, description: "End-device children", units: Some(UNIT_NONE), app_type: APP_COUNT,
             range: (0.0, zigbee::stack::limits::CHILDREN as f32, 1.0), texts: &[] },
    Object { ep: 7, cluster: BINARY_VALUE, value: Value::AllowChildren, ble: false, description: "Allow end devices to join", units: None,
             app_type: APP_BINARY_VALUE_OTHER, range: NO_RANGE, texts: &["Not allowed", "Allowed"] },
    Object { ep: 8, cluster: ANALOG_VALUE, value: Value::BleWindow, ble: true, description: "BLE window after power-on", units: Some(UNIT_MINUTES),
             app_type: APP_ANALOG_VALUE_OTHER, range: (1.0, super::BLE_WINDOW_MAX_MIN as f32, 1.0), texts: &[] },
    Object { ep: 9, cluster: MULTISTATE_VALUE, value: Value::BleMode, ble: true, description: "BLE mode", units: None,
             app_type: APP_MULTISTATE_VALUE_OTHER, range: NO_RANGE, texts: &BLE_MODES },
    Object { ep: 10, cluster: BINARY_INPUT, value: Value::BleRunning, ble: true, description: "BLE running", units: None,
             app_type: APP_BINARY_INPUT_OTHER, range: NO_RANGE, texts: &["Stopped", "Running"] },
];

const DEVICE_SIMPLE_SENSOR: u16 = 0x000C;
const DEVICE_CONFIGURATION_TOOL: u16 = 0x0005;

pub(crate) fn objects(ble: bool) -> impl Iterator<Item = &'static Object> {
    OBJECTS.iter().filter(move |o| ble || !o.ble)
}

pub(crate) fn object(ble: bool, ep: u8) -> Option<&'static Object> {
    objects(ble).find(|o| o.ep == ep)
}

fn device_id(o: &Object) -> u16 {
    match o.cluster {
        ANALOG_INPUT | BINARY_INPUT => DEVICE_SIMPLE_SENSOR,
        _ => DEVICE_CONFIGURATION_TOOL,
    }
}

pub(crate) fn endpoint(o: &'static Object) -> Endpoint {
    Endpoint { id: o.ep, profile: PROFILE_HA, device_id: device_id(o), device_version: 1, in_clusters: core::slice::from_ref(&o.cluster), out_clusters: &[] }
}

fn present_type(cluster: u16) -> u8 {
    match cluster {
        BINARY_INPUT | BINARY_VALUE => T_BOOL,
        MULTISTATE_VALUE => T_U16,
        _ => T_SINGLE,
    }
}

fn attributes(o: &Object, out: &mut [(u16, u8); 12]) -> usize {
    let mut n = 0;
    let mut add = |id: u16, ty: u8| {
        out[n] = (id, ty);
        n += 1;
    };
    let binary = matches!(o.cluster, BINARY_INPUT | BINARY_VALUE);
    if binary {
        add(A_ACTIVE_TEXT, T_STRING);
    }
    if o.cluster == MULTISTATE_VALUE {
        add(A_STATE_TEXT, T_ARRAY);
    }
    add(A_DESCRIPTION, T_STRING);
    if binary {
        add(A_INACTIVE_TEXT, T_STRING);
    }
    if o.cluster == ANALOG_INPUT {
        add(A_MAX_PRESENT, T_SINGLE);
        add(A_MIN_PRESENT, T_SINGLE);
    }
    if o.cluster == MULTISTATE_VALUE {
        add(A_NUMBER_OF_STATES, T_U16);
    }
    add(A_OUT_OF_SERVICE, T_BOOL);
    add(A_PRESENT_VALUE, present_type(o.cluster));
    if o.cluster == ANALOG_INPUT {
        add(A_RESOLUTION, T_SINGLE);
    }
    add(A_STATUS_FLAGS, T_BITMAP8);
    if o.units.is_some() {
        add(A_ENGINEERING_UNITS, T_ENUM16);
    }
    add(A_APPLICATION_TYPE, T_U32);
    add(CLUSTER_REVISION, T_U16);
    n
}

pub(crate) fn writable(o: &Object, id: u16) -> bool {
    id == A_PRESENT_VALUE && matches!(o.cluster, ANALOG_VALUE | BINARY_VALUE | MULTISTATE_VALUE)
}

pub(crate) fn each_attribute(o: &Object, each: &mut dyn FnMut(u16, AttrInfo)) {
    let mut a = [(0u16, 0u8); 12];
    let n = attributes(o, &mut a);
    for &(id, ty) in a[..n].iter() {
        each(id, AttrInfo { ty, writable: writable(o, id), reportable: matches!(id, A_PRESENT_VALUE | A_STATUS_FLAGS) });
    }
}

fn string(out: &mut Long, s: &str) {
    out.u8(s.len() as u8);
    out.bytes(s.as_bytes());
}

impl<A> ProductApp<A> {
    pub(crate) fn object_present<H: Hal>(&mut self, cx: &mut Cx<'_, H>, o: &Object) -> u32 {
        let v: f32 = match o.value {
            Value::RelaysLost => cx.relays_lost() as f32,
            Value::MacRetries => cx.mac_retries_x100() as f32 / 100.0,
            Value::BleShare => self.ble_share_x10(cx) as f32 / 10.0,
            Value::Neighbors => cx.neighbors() as f32,
            Value::Children => cx.children() as f32,
            Value::AllowChildren => return cx.allows_children() as u32,
            Value::BleWindow => self.ble_window as f32,
            Value::BleMode => return self.ble_mode.to_u8() as u32 + 1,
            Value::BleRunning => return self.ble_active as u32,
        };
        v.to_bits()
    }

    pub(crate) fn object_write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, o: &Object, value: &[u8]) {
        match o.value {
            Value::AllowChildren => cx.allow_children(value.first().is_some_and(|b| *b != 0)),
            Value::BleMode => {
                self.ble_mode = BleMode::from_u8((super::le(value) as u8).wrapping_sub(1)).unwrap_or(BleMode::On);
                self.store_settings(cx);
            }
            _ => {
                self.ble_window = single(value) as u16;
                self.store_settings(cx);
            }
        }
    }

    pub(crate) fn object_value<H: Hal>(&mut self, cx: &mut Cx<'_, H>, o: &Object, id: u16, out: &mut Long) {
        let (min, max, resolution) = o.range;
        match id {
            A_DESCRIPTION => string(out, o.description),
            A_ACTIVE_TEXT => string(out, o.texts[1]),
            A_INACTIVE_TEXT => string(out, o.texts[0]),
            A_STATE_TEXT => {
                out.u8(T_STRING);
                out.u16(o.texts.len() as u16);
                for t in o.texts {
                    string(out, t);
                }
            }
            A_NUMBER_OF_STATES => out.u16(o.texts.len() as u16),
            A_MAX_PRESENT => out.u32(max.to_bits()),
            A_MIN_PRESENT => out.u32(min.to_bits()),
            A_RESOLUTION => out.u32(resolution.to_bits()),
            A_OUT_OF_SERVICE => out.u8(0),
            A_STATUS_FLAGS => out.u8(0),
            A_PRESENT_VALUE => {
                let v = self.object_present(cx, o);
                match present_type(o.cluster) {
                    T_BOOL => out.u8(v as u8),
                    T_U16 => out.u16(v as u16),
                    _ => out.u32(v),
                }
            }
            A_ENGINEERING_UNITS => out.u16(o.units.unwrap_or(0)),
            A_APPLICATION_TYPE => out.u32(o.app_type),
            _ => out.u16(1),
        }
    }
}

fn single(value: &[u8]) -> f32 {
    let mut v = [0u8; 4];
    v.copy_from_slice(value.get(..4).unwrap_or(&[0; 4]));
    f32::from_le_bytes(v)
}

pub(crate) fn value_ok(o: &Object, value: &[u8]) -> bool {
    match o.cluster {
        BINARY_VALUE => value.first().is_some_and(|b| *b <= 1),
        MULTISTATE_VALUE => (1..=o.texts.len() as u32).contains(&super::le(value)),
        _ => {
            let (min, max, _) = o.range;
            let f = single(value);
            f >= min && f <= max && f == (f as u16) as f32
        }
    }
}

#[cfg(test)]
mod tests;
