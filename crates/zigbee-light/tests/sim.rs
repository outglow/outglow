#![allow(dead_code, unused_imports)]

use bulb_core::command::{Command, PowerOnBehavior, StateReport};
use zigbee::mac::Role;
use zigbee::stack::NodeInfo;
use zigbee_light::{Identity, Light, LightApp};

pub use zigbee_light::{LightStackExt, NewLightStack};
pub use zigbee_sim::*;

pub const IDENTITY: Identity = Identity {
    manufacturer: "AwoX",
    model: "ESMLFzm_w6_Dimm",
    sw_build: "test",
    manufacturer_code: 0x1141,
    app_version: 1,
    hw_version: 1,
    color_temperature: false,
    ct_min: bulb_core::CT_MIN,
    ct_max: bulb_core::CT_MAX,
    color: false,
    image_type: 0x0390,
    file_version: 0x0001_0000,
    touchlink_master_key: None,
    install_code: None,
    role: match zigbee::mac::Role::ROUTER {
        Some(router) => router,
        None => zigbee::mac::Role::EndDevice { rx_on_when_idle: true },
    },
    mains_powered: true,
    ble: false,
};

pub const IDENTITY_TW: Identity = Identity { model: "ESMLFzm_w6_TW", color_temperature: true, ..IDENTITY };

pub const IDENTITY_COLOR: Identity =
    Identity { model: "outglow-rgbtw", color_temperature: true, color: true, ct_min: 153, ct_max: 370, image_type: 0x0399, ..IDENTITY };

pub const IDENTITY_BLE: Identity = Identity { ble: true, ..IDENTITY };

pub trait SimApp: Light + Sized {
    fn build(now: u32, identity: &Identity) -> Self;

    fn polled_always(&self) -> bool {
        false
    }
}

impl SimApp for LightApp {
    fn build(now: u32, identity: &Identity) -> Self {
        LightApp::new(now, identity)
    }
}

pub struct Lamp<A> {
    pub on: bool,
    pub level: u8,
    pub color_temp: u16,
    pub color_mode: bulb_core::colour::ColorMode,
    pub hue: u8,
    pub sat: u8,
    pub x: u16,
    pub y: u16,
    pub hue_moving: bool,
    pub off_at: Option<u32>,
    pub level_fade: Option<(u8, u8, u32, u32)>,
    pub ct_fade: Option<u32>,
    pub colour_fade: Option<u32>,
    pub commands: Vec<Command>,
    pub command_frames: Vec<usize>,
    app: core::marker::PhantomData<A>,
}

pub type Net = zigbee_sim::Net<Lamp<LightApp>>;
pub type NetOf<A> = zigbee_sim::Net<Lamp<A>>;
pub type Node<A = LightApp> = zigbee_sim::Node<Lamp<A>>;

impl<A: SimApp> Model for Lamp<A> {
    type App = A;
    type Identity = Identity;

    const IDENTITY: Identity = IDENTITY;

    fn node(identity: &Identity) -> NodeInfo {
        identity.node()
    }

    fn app(now: u32, identity: &Identity) -> A {
        A::build(now, identity)
    }

    fn as_end_device(identity: Identity, role: Role, mains_powered: bool) -> Identity {
        Identity { role, mains_powered, ..identity }
    }

    fn new() -> Self {
        Lamp {
            on: true,
            level: 254,
            color_temp: bulb_core::CT_DEFAULT,
            color_mode: bulb_core::colour::ColorMode::Temperature,
            hue: 170,
            sat: 254,
            x: 0,
            y: 0,
            hue_moving: false,
            off_at: None,
            level_fade: None,
            ct_fade: None,
            colour_fade: None,
            commands: vec![],
            command_frames: vec![],
            app: core::marker::PhantomData,
        }
    }

    fn started(node: &mut Node<A>) {
        node.report();
    }

    fn work(node: &mut Node<A>) {
        while let Some(c) = node.stack.poll() {
            node.apply(c);
        }
    }

    fn poll_once(node: &mut Node<A>) -> Option<String> {
        node.stack.poll().map(|c| format!("{c:?}"))
    }

    fn tick(node: &mut Node<A>) {
        node.tick();
    }

    fn waits_for_harness(&self, now: u32) -> bool {
        self.off_at.is_some_and(|at| now.wrapping_sub(at) as i32 >= 0)
    }

    fn polled_always(app: &A) -> bool {
        app.polled_always()
    }
}

pub trait Lamps {
    fn apply(&mut self, c: Command);

    fn tick(&mut self);

    fn report(&mut self);
}

impl<A: SimApp> Lamps for Node<A> {
    fn apply(&mut self, c: Command) {
        if matches!(c, Command::On | Command::Off | Command::FadeOff { .. } | Command::Toggle | Command::MoveToLevel { .. } | Command::StopTransition) {
            self.off_at = None;
            self.level_fade = None;
        }
        let now = self.stack.hal.air.borrow().now;
        match c {
            Command::MoveToXy { x: 0, y: 0, .. } => {}
            Command::MoveToColorTemperature { transition_ms, .. } => self.ct_fade = (transition_ms != 0).then_some(now.wrapping_add(transition_ms)),
            Command::MoveToHueSaturation { transition_ms, .. } | Command::MoveToXy { transition_ms, .. } => {
                self.colour_fade = (transition_ms != 0).then_some(now.wrapping_add(transition_ms));
            }
            Command::StopColorTransition => (self.ct_fade, self.colour_fade) = (None, None),
            _ => {}
        }
        match c {
            Command::On => self.on = true,
            Command::Off | Command::FadeOff { .. } => self.on = false,
            Command::Toggle => self.on = !self.on,
            Command::MoveToLevel { level, transition_ms } => {
                let from = if self.on { self.level } else { 0 };
                if level == 0 {
                    self.on &= transition_ms != 0;
                    self.off_at = self.on.then_some(now.wrapping_add(transition_ms));
                } else {
                    self.on = true;
                    self.level = level;
                }
                self.level_fade = (self.on && transition_ms != 0).then_some((from, level, now, now.wrapping_add(transition_ms)));
            }
            Command::MoveToColorTemperature { mireds, .. } => {
                self.hue_moving = false;
                self.color_temp = mireds;
                self.color_mode = bulb_core::colour::ColorMode::Temperature;
            }
            Command::MoveToHueSaturation { hue, sat, .. } => {
                self.hue_moving = false;
                (self.hue, self.sat) = (hue, sat);
                self.color_mode = bulb_core::colour::ColorMode::HueSaturation;
            }
            Command::MoveToXy { x: 0, y: 0, .. } => {}
            Command::MoveToXy { x, y, .. } => {
                self.hue_moving = false;
                (self.x, self.y) = (x, y);
                self.color_mode = bulb_core::colour::ColorMode::Xy;
            }
            Command::SetLevelWhileOff(level) => self.level = level,
            Command::MoveHue { rate, .. } => {
                self.hue_moving = rate != 0;
                self.color_mode = bulb_core::colour::ColorMode::HueSaturation;
            }
            Command::StopColorTransition => self.hue_moving = false,
            _ => {}
        }
        self.commands.push(c);
        let frames = self.stack.hal.air.borrow().log.len();
        self.command_frames.push(frames);
        if !matches!(c, Command::Identify { .. }) {
            self.report();
        }
    }

    fn tick(&mut self) {
        let now = self.stack.hal.air.borrow().now;
        if self.off_at.is_some_and(|at| now.wrapping_sub(at) as i32 >= 0) {
            self.off_at = None;
            self.on = false;
            self.report();
        }
    }

    fn report(&mut self) {
        let now = self.stack.hal.air.borrow().now;
        let left = |until: u32| Some(until.wrapping_sub(now)).filter(|l| *l as i32 > 0);
        let level_fade = self.level_fade.and_then(|(from, to, since, until)| {
            let left_ms = left(until)?;
            let at = from as i64 + (to as i64 - from as i64) * now.wrapping_sub(since) as i64 / until.wrapping_sub(since) as i64;
            Some(bulb_core::command::LevelFade { at: at as u8, to, left_ms })
        });
        let ct_fade_ms = self.ct_fade.and_then(left);
        let colour_fading = self.colour_fade.and_then(left).is_some();
        self.stack.set_light(&StateReport {
            on: self.on,
            level: self.level,
            power_on_behavior: PowerOnBehavior::Previous,
            startup_level: 0xFF,
            color_temp: self.color_temp,
            startup_color_temp: 0xFFFF,
            color_mode: self.color_mode,
            hue: self.hue,
            sat: self.sat,
            x: self.x,
            y: self.y,
            hue_moving: self.hue_moving,
            level_fade,
            ct_fade_ms,
            colour_fading,
            candle: false,
            shown: bulb_core::command::Shown { level: self.level, mireds: self.color_temp, hue: self.hue, sat: self.sat },
        });
    }

}
