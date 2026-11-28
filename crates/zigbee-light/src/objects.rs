use super::LightApp;
use zigbee::hal::Hal;
use zigbee::stack::Cx;

pub(crate) const ANALOG_INPUT: u16 = 0x000C;
pub(crate) const ANALOG_OUTPUT: u16 = 0x000D;
pub(crate) const BINARY_OUTPUT: u16 = 0x0010;

pub(crate) const A_DESCRIPTION: u16 = 0x001C;
pub(crate) const A_MAX_PRESENT: u16 = 0x0041;
pub(crate) const A_MIN_PRESENT: u16 = 0x0045;
pub(crate) const A_OUT_OF_SERVICE: u16 = 0x0051;
pub(crate) const A_PRESENT_VALUE: u16 = 0x0055;
pub(crate) const A_RESOLUTION: u16 = 0x006A;
pub(crate) const A_STATUS_FLAGS: u16 = 0x006F;
pub(crate) const A_ENGINEERING_UNITS: u16 = 0x0075;
pub(crate) const A_APPLICATION_TYPE: u16 = 0x0100;

pub(crate) const T_BOOL: u8 = 0x10;
pub(crate) const T_BITMAP8: u8 = 0x18;
pub(crate) const T_U32: u8 = 0x23;
pub(crate) const T_ENUM16: u8 = 0x31;
pub(crate) const T_SINGLE: u8 = 0x39;
pub(crate) const T_STRING: u8 = 0x42;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Value {
    RelaysLost,
    MacRetries,
    BleShare,
    Neighbors,
    Children,
    AllowChildren,
    BleWindow,
}

pub(crate) struct Object {
    pub ep: u8,
    pub cluster: u16,
    pub value: Value,
    pub description: &'static str,
    pub units: Option<u16>,
    pub app_type: Option<u32>,
    pub min: f32,
    pub max: f32,
    pub resolution: f32,
}

const UNIT_PERCENT: u16 = 98;
const UNIT_MINUTES: u16 = 72;
const UNIT_NONE: u16 = 95;
const APP_COUNT: u32 = 0x000C_0000;
const APP_PERCENT: u32 = 0x0004_0000;
const APP_INPUT_OTHER: u32 = 0x00FF_0000;
const APP_OUTPUT_OTHER: u32 = 0x01FF_0000;
const COUNT_MAX: f32 = 16_777_216.0;
pub(crate) const BLE_WINDOW_MAX: u16 = 1440;

pub(crate) const OBJECTS: [Object; 7] = [
    Object { ep: 2, cluster: ANALOG_INPUT, value: Value::RelaysLost, description: "Relayed frames lost", units: Some(UNIT_NONE), app_type: Some(APP_COUNT),
             min: 0.0, max: COUNT_MAX, resolution: 1.0 },
    Object { ep: 3, cluster: ANALOG_INPUT, value: Value::MacRetries, description: "MAC retries per APS message", units: Some(UNIT_NONE),
             app_type: Some(APP_INPUT_OTHER),
             min: 0.0, max: 12.0, resolution: 0.01 },
    Object { ep: 4, cluster: ANALOG_INPUT, value: Value::BleShare, description: "Radio time lent to BLE", units: Some(UNIT_PERCENT),
             app_type: Some(APP_PERCENT), min: 0.0, max: 100.0, resolution: 0.1 },
    Object { ep: 5, cluster: ANALOG_INPUT, value: Value::Neighbors, description: "Router neighbours", units: Some(UNIT_NONE), app_type: Some(APP_COUNT),
             min: 0.0, max: zigbee::stack::limits::NEIGHBORS as f32, resolution: 1.0 },
    Object { ep: 6, cluster: ANALOG_INPUT, value: Value::Children, description: "End-device children", units: Some(UNIT_NONE), app_type: Some(APP_COUNT),
             min: 0.0, max: zigbee::stack::limits::CHILDREN as f32, resolution: 1.0 },
    Object { ep: 7, cluster: BINARY_OUTPUT, value: Value::AllowChildren, description: "Allow end devices to join", units: None, app_type: None,
             min: 0.0, max: 1.0, resolution: 1.0 },
    Object { ep: 8, cluster: ANALOG_OUTPUT, value: Value::BleWindow, description: "BLE window after power-on", units: Some(UNIT_MINUTES),
             app_type: Some(APP_OUTPUT_OTHER), min: 0.0, max: BLE_WINDOW_MAX as f32, resolution: 1.0 },
];

const DEVICE_SIMPLE_SENSOR: u16 = 0x000C;
const DEVICE_CONFIGURATION_TOOL: u16 = 0x0005;

pub(crate) fn object(ep: u8) -> Option<&'static Object> {
    OBJECTS.iter().find(|o| o.ep == ep)
}

pub(crate) fn device_id(o: &Object) -> u16 {
    if o.cluster == ANALOG_INPUT {
        DEVICE_SIMPLE_SENSOR
    } else {
        DEVICE_CONFIGURATION_TOOL
    }
}

pub(crate) fn attributes(o: &Object, out: &mut [(u16, u8); 10]) -> usize {
    let pv = if o.cluster == BINARY_OUTPUT { T_BOOL } else { T_SINGLE };
    let mut n = 0;
    let mut add = |id: u16, ty: u8| {
        out[n] = (id, ty);
        n += 1;
    };
    add(A_DESCRIPTION, T_STRING);
    if o.cluster != BINARY_OUTPUT {
        add(A_MAX_PRESENT, T_SINGLE);
        add(A_MIN_PRESENT, T_SINGLE);
    }
    add(A_OUT_OF_SERVICE, T_BOOL);
    add(A_PRESENT_VALUE, pv);
    if o.cluster != BINARY_OUTPUT {
        add(A_RESOLUTION, T_SINGLE);
    }
    add(A_STATUS_FLAGS, T_BITMAP8);
    if o.units.is_some() {
        add(A_ENGINEERING_UNITS, T_ENUM16);
    }
    if o.app_type.is_some() {
        add(A_APPLICATION_TYPE, T_U32);
    }
    add(super::zcl::CLUSTER_REVISION, 0x21);
    n
}

impl LightApp {
    pub(crate) fn object_present<H: Hal>(&mut self, cx: &mut Cx<'_, H>, o: &Object) -> u32 {
        let v: f32 = match o.value {
            Value::RelaysLost => cx.relays_lost() as f32,
            Value::MacRetries => cx.mac_retries_x100() as f32 / 100.0,
            Value::BleShare => self.ble_share_x10(cx) as f32 / 10.0,
            Value::Neighbors => cx.neighbors() as f32,
            Value::Children => cx.children() as f32,
            Value::AllowChildren => return cx.allows_children() as u32,
            Value::BleWindow => match self.ble_mode {
                super::BleMode::Window => self.ble_window as f32,
                super::BleMode::On | super::BleMode::Off => 0.0,
            },
        };
        v.to_bits()
    }

    pub(crate) fn object_write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, o: &Object, value: &[u8]) {
        if o.value == Value::AllowChildren {
            cx.allow_children(value.first().is_some_and(|b| *b != 0));
            return;
        }
        let mut v = [0u8; 4];
        v.copy_from_slice(value.get(..4).unwrap_or(&[0; 4]));
        let minutes = (f32::from_le_bytes(v) + 0.5) as u16;
        if minutes == 0 {
            self.ble_mode = super::BleMode::On;
        } else {
            self.ble_mode = super::BleMode::Window;
            self.ble_window = minutes;
        }
        self.store_settings(cx);
    }
}

pub(crate) fn value_ok(o: &Object, value: &[u8]) -> bool {
    if o.value == Value::AllowChildren {
        return value.first().is_some_and(|b| *b <= 1);
    }
    let mut v = [0u8; 4];
    v.copy_from_slice(value.get(..4).unwrap_or(&[0; 4]));
    let f = f32::from_le_bytes(v);
    f >= o.min && f <= o.max && f == (f as u16) as f32
}

#[cfg(test)]
mod tests;
