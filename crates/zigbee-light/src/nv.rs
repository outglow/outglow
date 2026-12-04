use zigbee::hal::{AppItem, Hal, NvItem};
use zigbee::stack::{Cx, NvBlob as Blob};
use zigbee::util::{pack, Reader};

use super::{LightApp, Scene, SceneColour, Transitions};

const SCENES_VERSION: u8 = 3;
const TRANSITIONS_VERSION: u8 = 1;
const TRANSITIONS_LEN: usize = 8;
const ITEM_MAX: usize = zigbee::stack::NV_ITEM_MAX;

impl LightApp {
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
    pub(crate) fn store_transitions<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let t = self.transitions;
        let mut b = Blob::new();
        b.u8(TRANSITIONS_VERSION);
        b.u16(t.on_off);
        b.u16(t.on);
        b.u16(t.off);
        b.u8(t.move_rate);
        cx.nv_store_uncounted(LightApp::TRANSITIONS, b.slice());
    }

    pub(crate) fn load_transitions<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let mut raw = [0u8; TRANSITIONS_LEN];
        if cx.nv_load(LightApp::TRANSITIONS, &mut raw) != Some(TRANSITIONS_LEN) {
            return;
        }
        let mut r = Reader::new(&raw);
        if let (Some(TRANSITIONS_VERSION), Some(on_off), Some(on), Some(off), Some(move_rate @ 1..)) = (r.u8(), r.u16(), r.u16(), r.u16(), r.u8()) {
            self.transitions = Transitions { on_off, on, off, move_rate };
        }
    }
}

impl LightApp {
    pub const SCENES: AppItem = AppItem::new(5);
    #[doc = include_str!("../docs/light-app-transitions.md")]
    pub const TRANSITIONS: AppItem = AppItem::new(24);
    #[doc = include_str!("../docs/light-app-nv-last.md")]
    pub const NV_LAST: u8 = if LightApp::TRANSITIONS.get() > NvItem::Reports1 as u8 { LightApp::TRANSITIONS.get() } else { NvItem::Reports1 as u8 };
}

