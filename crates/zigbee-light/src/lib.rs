#![forbid(unsafe_code)]
#![no_std]
#![doc = include_str!("../README.md")]
#[cfg(test)]
extern crate std;

mod ble_diag;
mod dump;
mod nv;
mod objects;
mod zcl;
#[cfg(test)]
mod tests;

use core::mem::size_of;

use bulb_core::colour::ColorMode;
use bulb_core::command::{Command, StateReport};
use zigbee::hal::Hal;
use zigbee::stack::memory::Part;
use zigbee::stack::{Application, Cx, NodeInfo, Stack};

pub use ble_diag::BleCounters;
pub use zigbee::stack::ble_ev;
pub use zcl::LightSettings;

pub(crate) const CMDS: usize = 8;
const CMDS_PER_POLL: usize = 5;
const READ_ROOM_SLOT: usize = 3;
const _: () = assert!(READ_ROOM_SLOT + CMDS_PER_POLL == CMDS, "a frame is read only while the commands one poll can queue still fit");

#[doc = include_str!("../docs/identity.md")]
#[derive(Clone, Copy)]
pub struct Identity {
    pub manufacturer: &'static str,
    pub model: &'static str,
    pub sw_build: &'static str,
    pub manufacturer_code: u16,
    pub app_version: u8,
    pub hw_version: u8,
    pub color_temperature: bool,
    pub ct_min: u16,
    pub ct_max: u16,
    pub color: bool,
    pub image_type: u16,
    pub file_version: u32,
    pub touchlink_master_key: Option<[u8; 16]>,
    pub install_code: Option<[u8; 16]>,
    pub role: zigbee::mac::Role,
    pub mains_powered: bool,
    pub ble: bool,
}

impl Identity {
    #[doc = include_str!("../docs/identity-node.md")]
    pub const fn node(&self) -> NodeInfo {
        NodeInfo {
            manufacturer: self.manufacturer,
            model: self.model,
            sw_build: self.sw_build,
            manufacturer_code: self.manufacturer_code,
            app_version: self.app_version,
            hw_version: self.hw_version,
            image_type: self.image_type,
            file_version: self.file_version,
            touchlink_master_key: self.touchlink_master_key,
            install_code: self.install_code,
            role: self.role,
            mains_powered: self.mains_powered,
        }
    }
}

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

pub const BLE_WINDOW_DEFAULT_MIN: u16 = 20;
pub const BLE_WINDOW_MAX_MIN: u16 = 1440;

pub(crate) const SCENES: usize = 8;

#[derive(Debug, Clone, Copy)]
pub(crate) struct LightState {
    pub on: bool,
    pub level: u8,
    pub power_on: u8,
    pub startup_level: u8,
    pub color_temp: u16,
    pub startup_color_temp: u16,
    pub color_mode: u8,
    pub hue: u8,
    pub sat: u8,
    pub x: u16,
    pub y: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SceneColour {
    pub mode: u8,
    pub hue: u8,
    pub sat: u8,
    pub x: u16,
    pub y: u16,
}

impl SceneColour {
    pub(crate) const TEMPERATURE: SceneColour = SceneColour { mode: 2, hue: 0, sat: 0, x: 0, y: 0 };
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Scene {
    pub used: bool,
    pub group: u16,
    pub id: u8,
    pub on: bool,
    pub level: u8,
    pub color_temp: u16,
    pub colour: SceneColour,
    pub transition: u16,
    pub tenths: u8,
    pub omitted: u8,
}

impl Scene {
    pub(crate) const EMPTY: Scene =
        Scene { used: false, group: 0, id: 0, on: false, level: 0, color_temp: 0, colour: SceneColour::TEMPERATURE, transition: 0, tenths: 0, omitted: 0 };
}

#[derive(Clone, Copy)]
pub(crate) struct LightConfig {
    pub color_temperature: bool,
    pub ct_min: u16,
    pub ct_max: u16,
    pub color: bool,
    pub ble: bool,
    pub manufacturer_code: u16,
}
#[doc = include_str!("../docs/light-app.md")]
pub struct LightApp {
    pub(crate) config: LightConfig,
    pub(crate) scenes: [Scene; SCENES],
    pub(crate) scene_current: (u16, u8),
    pub(crate) scene_valid: bool,
    pub(crate) level_options: u8,
    pub(crate) color_options: u8,
    pub(crate) on_level: u8,
    pub(crate) global_scene_control: bool,
    pub(crate) on_time: u16,
    pub(crate) off_wait: u16,
    pub(crate) tenths_since: u32,
    pub(crate) level_until: Option<u32>,
    pub(crate) level_off_until: Option<u32>,
    pub(crate) color_until: Option<u32>,
    pub(crate) level_from: u8,
    pub(crate) level_to: u8,
    pub(crate) stopped_level: Option<u8>,
    pub(crate) colour_target: (ColorMode, u16, u16),
    pub(crate) stopped_colour: (u16, u8, u8),
    pub(crate) level_since: u32,
    pub(crate) ct_from: u16,
    pub(crate) sat_from: u8,
    pub(crate) color_since: u32,
    pub(crate) hue_move: Option<(u8, u32, i32)>,
    pub(crate) scenes_dirty: bool,
    pub(crate) light: LightState,
    pub(crate) cmds: [Option<Command>; CMDS],
    pub(crate) ble_mode: BleMode,
    pub(crate) ble_window: u16,
    pub(crate) ble_active: bool,
    pub(crate) ble_counters: BleCounters,
    pub(crate) light_known: bool,
}

pub type LightStack<H> = Stack<H, LightApp>;

impl LightApp {
    #[doc = include_str!("../docs/light-app-memory.md")]
    pub const MEMORY: [Part; 2] = [("stack.app.scenes", size_of::<Scene>(), SCENES), ("stack.app.cmds", size_of::<Option<Command>>(), CMDS)];
}

#[doc = include_str!("../docs/new-light-stack.md")]
pub trait NewLightStack<H: Hal>: Sized {
    fn new(hal: H, identity: Identity) -> Self;

    fn new_in(slot: &mut Option<Self>, hal: H, identity: Identity) -> &mut Self;
}

impl<H: Hal> NewLightStack<H> for Stack<H, LightApp> {
    fn new(hal: H, identity: Identity) -> Self {
        Self::with(hal, identity.node(), |now| LightApp::new(now, &identity))
    }

    fn new_in(slot: &mut Option<Self>, hal: H, identity: Identity) -> &mut Self {
        Self::with_in(slot, hal, identity.node(), |now| LightApp::new(now, &identity))
    }
}
#[doc = include_str!("../docs/light.md")]
pub trait Light: Application {
    fn lamp(&self) -> &LightApp;

    fn lamp_mut(&mut self) -> &mut LightApp;

    fn shown<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _s: &StateReport) {}
}

impl Light for LightApp {
    #[inline(always)]
    fn lamp(&self) -> &LightApp {
        self
    }

    #[inline(always)]
    fn lamp_mut(&mut self) -> &mut LightApp {
        self
    }
}

#[doc = include_str!("../docs/light-stack-ext.md")]
pub trait LightStackExt {
    fn ble_mode(&self) -> BleMode;

    fn ble_window_minutes(&self) -> u16;

    fn set_ble_active(&mut self, active: bool);
    #[doc = include_str!("../docs/set-ble-counters.md")]
    fn set_ble_counters(&mut self, c: BleCounters);

    fn ble_counters(&self) -> BleCounters;

    fn set_light(&mut self, s: &StateReport);

    fn poll(&mut self) -> Option<Command>;

    fn light_settings(&mut self) -> LightSettings;

    fn set_level_options(&mut self, options: u8) -> bool;

    fn set_color_options(&mut self, options: u8) -> bool;
}

impl<H: Hal, A: Light> LightStackExt for Stack<H, A> {
    fn ble_mode(&self) -> BleMode {
        self.app().lamp().ble_mode
    }

    fn ble_window_minutes(&self) -> u16 {
        self.app().lamp().ble_window
    }

    fn set_ble_active(&mut self, active: bool) {
        self.app_mut().lamp_mut().ble_active = active;
    }

    fn set_ble_counters(&mut self, c: BleCounters) {
        self.with_cx(|app, cx| app.lamp_mut().ble_counted(cx, c));
    }

    fn ble_counters(&self) -> BleCounters {
        self.app().lamp().ble_counters
    }

    fn set_light(&mut self, s: &StateReport) {
        if self.with_cx(|app, cx| app.lamp_mut().set_light(cx, s)) {
            self.reports_take_values();
        }
        self.with_cx(|app, cx| app.shown(cx, s));
    }

    fn poll(&mut self) -> Option<Command> {
        self.step();
        self.app_mut().lamp_mut().take_command()
    }

    fn light_settings(&mut self) -> LightSettings {
        self.with_cx(|app, cx| app.lamp_mut().light_settings(cx))
    }

    fn set_level_options(&mut self, options: u8) -> bool {
        self.with_cx(|app, cx| app.lamp_mut().write_options(cx, zcl::LEVEL, options))
    }

    fn set_color_options(&mut self, options: u8) -> bool {
        self.with_cx(|app, cx| app.lamp_mut().write_options(cx, zcl::COLOR, options))
    }
}

impl LightApp {
    #[inline(always)]
    pub fn new(now: u32, identity: &Identity) -> Self {
        let config = LightConfig {
            color_temperature: identity.color_temperature,
            ct_min: identity.ct_min,
            ct_max: identity.ct_max,
            color: identity.color,
            ble: identity.ble,
            manufacturer_code: identity.manufacturer_code,
        };
        LightApp {
            config,
            scenes: [Scene::EMPTY; SCENES],
            scene_current: (0, 0),
            scene_valid: false,
            level_options: 0,
            color_options: zcl::COLOR_OPTIONS_DEFAULT,
            on_level: 0xFF,
            global_scene_control: true,
            on_time: 0,
            off_wait: 0,
            tenths_since: now,
            level_until: None,
            level_off_until: None,
            color_until: None,
            level_from: 0,
            level_to: 0,
            stopped_level: None,
            colour_target: (ColorMode::Temperature, 0, 0),
            stopped_colour: (0, 0, 0),
            level_since: now,
            ct_from: 0,
            sat_from: 0,
            color_since: now,
            hue_move: None,
            scenes_dirty: false,
            light: LightState {
                on: false,
                level: 254,
                power_on: 0xFF,
                startup_level: 0xFF,
                color_temp: bulb_core::CT_DEFAULT,
                startup_color_temp: 0xFFFF,
                color_mode: 2,
                hue: 170,
                sat: 254,
                x: 0,
                y: 0,
            },
            cmds: [None; CMDS],
            ble_mode: BleMode::On,
            ble_window: BLE_WINDOW_DEFAULT_MIN,
            ble_active: false,
            ble_counters: BleCounters::default(),
            light_known: false,
        }
    }
    pub(crate) fn set_light<H: Hal>(&mut self, cx: &mut Cx<'_, H>, s: &StateReport) -> bool {
        let before = self.reported();
        let l = LightState {
            on: s.on,
            level: s.level,
            power_on: s.power_on_behavior.to_u8(),
            startup_level: s.startup_level,
            color_temp: s.color_temp,
            startup_color_temp: s.startup_color_temp,
            color_mode: s.color_mode as u8,
            hue: s.hue,
            sat: s.sat,
            x: s.x,
            y: s.y,
        };
        let now = cx.now();
        self.settle_counts(now);
        let was_on = self.light.on;
        let queued = |f: fn(&Command) -> bool| self.cmds.iter().flatten().any(f);
        let level = s.level_fade.filter(|_| s.on);
        let settled = !queued(|c| matches!(c, Command::MoveToLevel { .. } | Command::On | Command::Off | Command::FadeOff { .. } | Command::Toggle | Command::StopTransition));
        if settled && level.map(|f| f.to) != self.level_until.map(|_| self.level_to) {
            self.level_until = level.map(|f| now.wrapping_add(f.left_ms));
            if let Some(f) = level {
                (self.level_from, self.level_to, self.level_since) = (f.at, f.to, now);
            }
        }
        if let (true, false) = (settled, s.on) {
            self.level_off_until = s.level_fade.map(|f| now.wrapping_add(f.left_ms));
            (self.level_from, self.level_since) = (s.level_fade.map_or(0, |f| f.at), now);
        }
        let hue = if s.hue_moving { self.colour_target.1 } else { s.hue as u16 };
        let aim = colour_aim(s.color_mode, s.color_temp, hue, s.sat, s.x, s.y);
        let fading = s.ct_fade_ms.is_some() || s.colour_fading;
        if !queued(|c| matches!(c, Command::MoveToColorTemperature { .. } | Command::MoveToHueSaturation { .. } | Command::MoveToXy { .. } | Command::MoveHue { .. } | Command::StopColorTransition)) && fading.then_some(aim) != self.color_until.map(|_| self.colour_target) {
            self.color_until = None;
            if let ((ColorMode::Temperature, ..), Some(left)) = (aim, s.ct_fade_ms) {
                (self.ct_from, self.sat_from, self.color_since, self.color_until, self.colour_target) = (s.shown.mireds, s.sat, now, Some(now.wrapping_add(left)), aim);
            }
        }
        self.light = l;
        for c in self.cmds.into_iter().flatten() {
            self.predict(c, self.hue_now(now), self.sat_now(now));
        }
        if was_on && !self.light.on {
            self.on_time = 0;
        }
        if !s.hue_moving && self.cmds.iter().flatten().all(|c| matches!(c, Command::Identify { .. })) {
            self.hue_move = None;
        }
        self.announce(cx, before);
        !core::mem::replace(&mut self.light_known, true)
    }

    pub(crate) fn push_command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: Command) {
        let now = cx.now();
        let (level, ct, hue, sat) = (self.level_now(now), self.ct_now(now), self.hue_now(now), self.sat_now(now));
        match c {
            Command::MoveToLevel { level: to, transition_ms } => {
                self.level_from = match (self.light.on, self.level_off_until.take()) {
                    (true, _) => level,
                    (false, until) => fade(self.level_from as u16, 0, self.level_since, until, now) as u8,
                };
                self.level_since = now;
                self.level_until = (transition_ms != 0 && (self.light.on || to != 0)).then(|| now.wrapping_add(transition_ms));
                self.level_to = to;
            }
            Command::MoveToColorTemperature { transition_ms, .. } | Command::MoveToHueSaturation { transition_ms, .. } => self.colour_fade(now, ct, sat, transition_ms),
            Command::MoveToXy { x: 0, y: 0, .. } => {}
            Command::MoveToXy { transition_ms, .. } => self.colour_fade(now, ct, sat, transition_ms),
            Command::MoveHue { up, rate } => self.hue_move = Some((hue, now, if up { rate as i32 } else { -(rate as i32) })),
            Command::StopTransition => {
                self.level_until = None;
                self.stopped_level = match (level, self.level_to) {
                    (0, 0) => None,
                    (reached, _) => Some(reached.max(1)),
                };
            }
            Command::FadeOff { transition_ms } => (self.level_until, self.level_from, self.level_since, self.level_off_until) = (None, level, now, Some(now.wrapping_add(transition_ms))),
            Command::Off | Command::On => (self.level_until, self.level_off_until) = (None, None),
            Command::StopColorTransition => (self.color_until, self.hue_move, self.stopped_colour) = (None, None, (ct, hue, sat)),
            _ => {}
        }
        let before = self.reported();
        self.predict(c, hue, sat);
        self.announce(cx, before);
        match c {
            Command::MoveToColorTemperature { .. } | Command::MoveToHueSaturation { .. } | Command::MoveToXy { .. } | Command::MoveHue { .. } => {
                let l = &self.light;
                self.colour_target = colour_aim(ColorMode::from_u8(l.color_mode), l.color_temp, l.hue as u16, l.sat, l.x, l.y);
            }
            _ => {}
        }
        if matches!(c, Command::SetPowerOnBehavior(_) | Command::SetStartupLevel(_) | Command::SetStartupColorTemperature(_) | Command::Identify { .. }) {
            let same = core::mem::discriminant(&c);
            if let Some(i) = self.cmds.iter().position(|q| q.is_some_and(|q| core::mem::discriminant(&q) == same)) {
                self.cmds[i] = None;
                self.cmds[i..].rotate_left(1);
            }
        }
        if let Some(slot) = self.cmds.iter_mut().find(|s| s.is_none()) {
            *slot = Some(c);
        }
    }

    fn predict(&mut self, c: Command, hue: u8, sat: u8) {
        match c {
            Command::MoveToLevel { level: 0, transition_ms } => self.light.on &= transition_ms != 0,
            Command::MoveToLevel { level: to, .. } => (self.light.on, self.light.level) = (true, to),
            Command::MoveToColorTemperature { mireds, .. } => {
                if self.light.color_mode == 1 {
                    (self.light.x, self.light.y) = (0, 0);
                }
                (self.light.color_temp, self.light.hue, self.light.color_mode) = (mireds, hue, 2);
            }
            Command::MoveToHueSaturation { hue, sat, .. } => (self.light.hue, self.light.sat, self.light.color_mode) = (hue, sat, 0),
            Command::MoveToXy { x: 0, y: 0, .. } => {}
            Command::MoveToXy { x, y, .. } => {
                (self.light.hue, self.light.sat) = bulb_core::colour::xy_hue_sat(x, y);
                (self.light.x, self.light.y, self.light.color_mode) = (x, y, 1);
            }
            Command::MoveHue { .. } => (self.light.color_mode, self.light.sat, self.sat_from) = (0, sat, sat),
            Command::SetLevelWhileOff(to) => self.light.level = to,
            Command::StopTransition => match self.stopped_level {
                None => self.light.on = false,
                Some(reached) => self.light.level = reached,
            },
            Command::StopColorTransition => (self.light.color_temp, self.light.hue, self.light.sat) = self.stopped_colour,
            Command::FadeOff { .. } | Command::Off => self.light.on = false,
            Command::On => self.light.on = true,
            Command::SetPowerOnBehavior(b) => self.light.power_on = b.to_u8(),
            Command::SetStartupLevel(v) => self.light.startup_level = v,
            Command::SetStartupColorTemperature(v) => self.light.startup_color_temp = v,
            _ => {}
        }
    }

    fn colour_fade(&mut self, now: u32, ct: u16, sat: u8, transition_ms: u32) {
        self.ct_from = ct;
        self.sat_from = sat;
        self.color_since = now;
        self.color_until = Some(now.wrapping_add(transition_ms));
        self.hue_move = None;
    }

    pub(crate) fn level_now(&self, now: u32) -> u8 {
        match self.level_until {
            None => self.light.level,
            until => fade(self.level_from as u16, self.level_to as u16, self.level_since, until, now) as u8,
        }
    }

    pub(crate) fn ct_now(&self, now: u32) -> u16 {
        fade(self.ct_from, self.light.color_temp, self.color_since, self.color_until, now)
    }

    pub(crate) fn sat_now(&self, now: u32) -> u8 {
        fade(self.sat_from as u16, self.light.sat as u16, self.color_since, self.color_until, now) as u8
    }

    pub(crate) fn hue_now(&self, now: u32) -> u8 {
        match self.hue_move {
            None => self.light.hue,
            Some((from, since, rate)) => {
                let enhanced = ((from as i64) << 8) + rate as i64 * now.wrapping_sub(since) as i64 / 1000;
                (enhanced.rem_euclid(1 << 16) >> 8).min(254) as u8
            }
        }
    }

    pub(crate) fn take_command(&mut self) -> Option<Command> {
        let c = self.cmds[0].take();
        if c.is_some() {
            self.cmds.rotate_left(1);
        }
        c
    }

    pub(crate) fn forget(&mut self) {
        self.ble_mode = BleMode::On;
        self.ble_window = BLE_WINDOW_DEFAULT_MIN;
        self.scenes = [Scene::EMPTY; SCENES];
        self.scene_valid = false;
    }
}

fn colour_aim(mode: ColorMode, ct: u16, hue: u16, sat: u8, x: u16, y: u16) -> (ColorMode, u16, u16) {
    match mode {
        ColorMode::HueSaturation => (mode, hue, sat as u16),
        ColorMode::Xy => (mode, x, y),
        ColorMode::Temperature => (mode, ct, 0),
    }
}

fn fade(from: u16, to: u16, since: u32, until: Option<u32>, now: u32) -> u16 {
    let span = until.map_or(0, |at| at.wrapping_sub(since));
    match now.wrapping_sub(since) {
        gone if gone >= span => to,
        gone => (from as i64 + (to as i64 - from as i64) * gone as i64 / span as i64) as u16,
    }
}
