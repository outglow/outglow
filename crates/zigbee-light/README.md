# zigbee-light

The lamp on the Zigbee stack of the crate `zigbee`: an application
([`LightApp`]) with the ZCL light clusters, On/Off, Level Control, Color
Control and Scenes (ZCL8 chapters 3.8, 3.10, 5.2 and 3.7), the light side of
Identify and Groups (the stack serves the clusters; the lamp blinks and
answers the commands of Groups), the lamp's attribute tables, its model of the
transitions it has started, and the clusters of the Outglow product that live
with the lamp today: the BLE settings (manufacturer cluster 0xFC5F), the
diagnostic objects on endpoints 2 to 8 and the BLE counters of Diagnostics.
`no_std`, no allocation. The device types are those of the Lighting &
Occupancy Device Specification (15-0014-05): a dimmable, a colour temperature
or an extended colour light, as [`Identity`] says.

The lamp speaks `bulb_core::command::Command` and
`bulb_core::command::StateReport`: the vocabulary of a lamp (on, off, move to
level, move to colour temperature, identify, start-up behaviour). It parses
the ZCL commands of its clusters into these and keeps the lamp's attributes,
scenes and transitions. The stack itself knows nothing of a light: `zigbee`
does not depend on `bulb-core`.

```text
Stack::new(hal, identity)                     -> Stack<H, LightApp>       (NewLightStack)
Stack::new_in(&mut slot, hal, identity)       -> &mut Stack<H, LightApp>  (NewLightStack)
stack.poll()                                  -> Option<Command>          (LightStackExt)
stack.set_light(&state)                                                   (LightStackExt)
```

[`NewLightStack`] builds the stack with the lamp from an [`Identity`], the
node's fields with the lamp's. [`LightStackExt`] adds the lamp's methods to
every stack whose application is a [`Light`] (the lamp itself, or an
application around it such as `zigbee-sense`'s): `poll`, a `step` that then
returns the oldest queued lamp command, `set_light`, which tells the lamp
what the hardware really shows, the light settings and the BLE settings of
the product. The rest of the stack's API is the stack's own.

A complete loop of the lamp on a host, with a HAL that receives nothing (the
HAL is the minimal one of the stack's `hal` guide, hidden here):

```
# use zigbee::hal::*;
# use zigbee::{BlackBox, RxMeta, TxStatus};
# #[derive(Default)]
# struct Host { now: u32, sent: usize }
# impl Clock for Host { fn now_ms(&mut self) -> u32 { self.now } }
# impl Entropy for Host { fn random(&mut self) -> u32 { 7 } }
# impl Radio for Host {
#     fn ieee(&mut self) -> u64 { 0x0011_2233_4455_6677 }
#     fn set_channel(&mut self, _: u8) {}
#     fn set_filter(&mut self, _: u16, _: u16) {}
#     fn transmit(&mut self, _: &[u8]) -> TxStatus { self.sent += 1; TxStatus::Sent }
#     fn receive(&mut self, _: &mut [u8; 127]) -> Option<RxMeta> { None }
#     fn tx_attempts(&mut self) -> u8 { 1 }
#     fn energy_detect(&mut self, _: u8) -> u8 { 0 }
# }
# impl zigbee::hal::Hal for Host {
#     type ParentRadio = zigbee::hal::Absent;
#     type TimedRadio = zigbee::hal::Absent;
#     type NoiseRadio = zigbee::hal::Absent;
#     type SleepyRadio = zigbee::hal::Absent;
#     type ExtraPanRadio = zigbee::hal::Absent;
#     type OtaStorage = zigbee::hal::Absent;
#     type Retain = zigbee::hal::Absent;
#     type BlackBoxStore = zigbee::hal::Absent;
#     type ZclObserver = zigbee::hal::Absent;
# }
# impl Nv for Host {
#     fn nv_load(&mut self, _: NvId, _: &mut [u8]) -> Option<usize> { None }
#     fn nv_store(&mut self, _: NvId, _: &[u8]) {}
#     fn nv_store_pair(&mut self, _: NvId, _: &[u8], _: NvId, _: &[u8]) {}
#     fn nv_erase(&mut self) {}
# }
# impl Platform for Host {
#     fn reset_cause(&mut self) -> ResetCause { ResetCause::PowerOn }
#     fn counters(&mut self) -> HalCounters { HalCounters::default() }
# }
use bulb_core::colour::ColorMode;
use bulb_core::command::{Command, PowerOnBehavior, Shown, StateReport};
use zigbee::mac::Role;
use zigbee::stack::{OtaState, State};
use zigbee::Stack;
use zigbee_light::{Identity, LightStack, LightStackExt, NewLightStack};

# #[cfg(feature = "router")]
const IDENTITY: Identity = Identity {
    manufacturer: "Example",
    model: "host-lamp",
    sw_build: "0.1.0",
    manufacturer_code: 0xFFFF,
    app_version: 1,
    hw_version: 1,
    color_temperature: false,
    ct_min: 153,
    ct_max: 370,
    color: false,
    image_type: 0x0001,
    file_version: 0x0000_0001,
    touchlink_master_key: None,
    install_code: None,
    role: Role::Router,
    mains_powered: true,
    ble: false,
};

struct Lamp {
    on: bool,
    level: u8,
}

impl Lamp {
    fn apply(&mut self, command: Command) {
        match command {
            Command::On => self.on = true,
            Command::Off => self.on = false,
            Command::Toggle => self.on = !self.on,
            Command::MoveToLevel { level, .. } => self.level = level,
            _ => {}
        }
    }

    fn state(&self) -> StateReport {
        StateReport {
            on: self.on,
            level: self.level,
            power_on_behavior: PowerOnBehavior::Previous,
            startup_level: 0xFF,
            color_temp: 370,
            startup_color_temp: 0xFFFF,
            color_mode: ColorMode::Temperature,
            hue: 0,
            sat: 0,
            x: 0,
            y: 0,
            hue_moving: false,
            level_fade: None,
            ct_fade_ms: None,
            colour_fading: false,
            candle: false,
            shown: Shown { level: self.level, mireds: 370, hue: 0, sat: 0 },
        }
    }
}

# #[cfg(not(feature = "router"))]
# fn main() {}
# #[cfg(feature = "router")]
# fn main() {
let mut slot: Option<LightStack<Host>> = None;
let stack = Stack::new_in(&mut slot, Host::default(), IDENTITY);
let mut lamp = Lamp { on: true, level: 254 };
stack.set_light(&lamp.state());

for _ in 0..1000 {
    while let Some(command) = stack.poll() {
        lamp.apply(command);
        stack.set_light(&lamp.state());
    }
    stack.hal.now += 1;
}

assert!(!stack.is_joined());
assert_eq!(stack.state(), State::Scan);
assert_eq!(stack.short_address(), 0xFFFF);
assert_eq!(stack.ota_state(), OtaState::Idle);
assert_eq!(stack.hal.sent, 8);
# }
```

In that second of simulated time the stack sent eight beacon requests, one
per channel every 140 ms, and nobody answered.
