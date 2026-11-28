use zigbee::hal::{AppItem, Hal};
use zigbee::stack::{Cx, NvBlob as Blob};
use zigbee::util::{pack, Reader};

use super::{BleMode, LightApp, Scene, SceneColour, BLE_WINDOW_MAX_MIN};

const SCENES_VERSION: u8 = 3;
const SETTINGS_VERSION: u8 = 1;
const ITEM_MAX: usize = zigbee::stack::NV_ITEM_MAX;

impl LightApp {
    pub(crate) fn store_settings<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let mut b = Blob::new();
        b.u8(SETTINGS_VERSION);
        b.u8(self.ble_mode.to_u8());
        b.u16(self.ble_window);
        cx.nv_store_uncounted(LightApp::SETTINGS, b.slice());
    }

    pub(crate) fn load_settings<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let mut raw = [0u8; 4];
        if let Some(4) = cx.nv_load(LightApp::SETTINGS, &mut raw) {
            let mut r = Reader::new(&raw);
            let (Some(SETTINGS_VERSION), Some(mode), Some(window)) = (r.u8(), r.u8(), r.u16()) else {
                return;
            };
            if let (Some(mode), true) = (BleMode::from_u8(mode), (1..=BLE_WINDOW_MAX_MIN).contains(&window)) {
                self.ble_mode = mode;
                self.ble_window = window;
            }
        }
    }

    pub(crate) fn store_scenes<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let mut b = Blob::new();
        b.u8(SCENES_VERSION);
        for s in self.scenes.iter().filter(|s| s.used) {
            b.u16(s.group);
            b.u8(s.id);
            b.u8(pack(&[(s.on as u16, 0), (s.omitted as u16, 1)]) as u8);
            b.u8(s.level);
            b.u16(s.color_temp);
            b.u16(s.transition);
            b.u8(s.tenths);
            b.u8(s.colour.mode);
            b.u8(s.colour.hue);
            b.u8(s.colour.sat);
            b.u16(s.colour.x);
            b.u16(s.colour.y);
        }
        cx.nv_store(LightApp::SCENES, b.slice());
    }

    pub(crate) fn load_scenes<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let mut raw = [0u8; ITEM_MAX];
        let Some(len) = cx.nv_load(LightApp::SCENES, &mut raw) else {
            return;
        };
        let mut r = Reader::new(&raw[..len.min(ITEM_MAX)]);
        let version = r.u8();
        if !matches!(version, Some(2) | Some(SCENES_VERSION)) {
            return;
        }
        for slot in self.scenes.iter_mut() {
            let (Some(group), Some(id), Some(on), Some(level), Some(color_temp), Some(transition), Some(tenths)) =
                (r.u16(), r.u8(), r.u8(), r.u8(), r.u16(), r.u16(), r.u8())
            else {
                break;
            };
            let colour = if version == Some(SCENES_VERSION) {
                let (Some(mode), Some(hue), Some(sat), Some(x), Some(y)) = (r.u8(), r.u8(), r.u8(), r.u16(), r.u16()) else {
                    break;
                };
                SceneColour { mode, hue, sat, x, y }
            } else {
                SceneColour::TEMPERATURE
            };
            *slot = Scene { used: true, group, id, on: on & 1 != 0, omitted: on >> 1, level, color_temp, colour, transition, tenths };
        }
    }
}

impl LightApp {
    pub const SCENES: AppItem = AppItem::new(5);
    pub const SETTINGS: AppItem = AppItem::new(18);
    #[doc = include_str!("../docs/light-app-nv-last.md")]
    pub const NV_LAST: u8 = LightApp::SETTINGS.get();
}

