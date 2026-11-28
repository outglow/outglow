use crate::cell::Shared;
use ble::diag::{code, Config, DiagCommand, FrameLog, Info, LogEntry, State, COUNTERS_MAX, TIME_PREVIOUS};
use bulb_core::Command;
use zigbee::stack::{ev, DIAG_COUNTERS_MAX};
use zigbee_bulb::ble_ev;
use zigbee_light::LightSettings;
use zigbee::hal::{Clock as _, Radio as _, Retain as _};

use crate::ble::IDENTITY;
use crate::zb::Bulb;
use zigbee_light::LightStackExt;

static FRAMES: Shared<FrameLog> = Shared::new(FrameLog::EMPTY);
static FRAMES_IN: Shared<u32> = Shared::new(0);

const REFRESH_MS: u32 = 1_000;
const RESTART_MS: u32 = 500;

pub fn frame(time_s: u32, src: u16, cluster: u16, cmd: u8, frame_control: u8, lqi: u8, rssi: i8) {
    FRAMES.update(|mut log| {
        log.push(time_s, src, cluster, cmd, frame_control, lqi, rssi);
        log
    });
    FRAMES_IN.update(|n| n.wrapping_add(1));
}

const _: () = assert!(COUNTERS_MAX == DIAG_COUNTERS_MAX, "the device page holds the stack's counters whole");

pub fn zigbee_event(kind: u8, a: u16, b: u16, channel: u8) -> (u8, u8) {
    match kind {
        ev::START => (code::START, a as u8),
        ev::UP => (code::JOINED, channel),
        ev::LEFT => (code::LEFT, 0),
        ble_ev::CONNECT => (code::BLE_CONNECT, 0),
        ble_ev::DISCONNECT => (code::BLE_DISCONNECT, 0),
        ev::IDENTIFY => (code::IDENTIFY, 0),
        ev::NEIGHBOR_ADDED | ev::NEIGHBOR_STALE | ev::NEIGHBOR_REMOVED | ev::TX_FAIL => (code::RUST + kind, b as u8),
        _ => (code::RUST + kind, a as u8),
    }
}

pub fn config(c: &LightSettings) -> Config {
    Config {
        start_up_on_off: c.start_up_on_off,
        start_up_level: c.start_up_level,
        level_options: c.level_options,
        color_options: c.color_options,
        start_up_color_temperature: c.start_up_color_temperature,
        ct_min: c.ct_min,
        ct_max: c.ct_max,
        global_scene_control: c.global_scene_control,
        on_time: c.on_time,
        off_wait_time: c.off_wait_time,
        remaining_tenths: c.remaining_tenths,
        min_level: c.min_level,
        max_level: c.max_level,
    }
}

fn reached(now: u32, t: u32) -> bool {
    now.wrapping_sub(t) as i32 >= 0
}

pub struct Glue {
    pub(crate) refresh_at: u32,
    frames_seen: u32,
    log_seq: Option<u16>,
    restart: Option<(u32, bool)>,
}

impl Glue {
    pub const fn new() -> Glue {
        Glue { refresh_at: 0, frames_seen: 0, log_seq: None, restart: None }
    }

    pub fn start(&mut self, ble: &mut ble::Ble<crate::ble::BleHal>, stack: &mut Bulb) {
        ble.set_diag_info(&Info {
            tunable: IDENTITY.tunable,
            watchdog: true,
            sense: cfg!(feature = "sense"),
            release: crate::zb::FILE_VERSION as u8,
            ieee: stack.hal.ieee(),
            model: IDENTITY.model,
            firmware: IDENTITY.firmware_revision,
        });
        self.refresh_at = stack.hal.now_ms();
        self.frames_seen = self.frames_seen.wrapping_sub(1);
        self.log_seq = None;
        self.refresh(ble, stack);
    }

    pub fn refresh(&mut self, ble: &mut ble::Ble<crate::ble::BleHal>, stack: &mut Bulb) {
        let frames_in = FRAMES_IN.get();
        if frames_in != self.frames_seen {
            self.frames_seen = frames_in;
            ble.set_diag_frames(&FRAMES.get());
        }
        if self.log_seq != Some(stack.event_seq()) {
            self.log_seq = Some(stack.event_seq());
            let channel = stack.channel();
            ble.set_diag_log((0..).map_while(|i| stack.event(i)).map(|e| {
                let (code, arg) = zigbee_event(e.kind, e.a, e.b, channel);
                LogEntry { time: if e.this_start { e.t } else { TIME_PREVIOUS }, code, arg }
            }));
        }
        let now = stack.hal.now_ms();
        if !reached(now, self.refresh_at) {
            return;
        }
        self.refresh_at = now.wrapping_add(REFRESH_MS);
        let (starts, watchdog_resets) = stack.resets();
        let n = stack.neighbor_counts();
        let (lqi, rssi) = stack.last_signal();
        let mac = stack.mac_counters();
        ble.set_diag_state(&State {
            uptime_s: stack.uptime_s(),
            reset_cause: stack.reset_cause() as u8,
            watchdog_resets: watchdog_resets.min(255) as u8,
            reset_step: crate::link::reset_step(),
            starts,
            joined: stack.is_joined(),
            short: stack.short_address(),
            pan: stack.pan_id(),
            channel: stack.channel(),
            neighbors: n.routers.saturating_add(n.end_devices),
            routers: n.routers,
            end_devices: n.end_devices,
            lqi,
            rssi,
            mac_rx: mac.rx_ucast,
            mac_tx: mac.tx_ucast,
            mac_retries: mac.tx_ucast_retries as u16,
            mac_failures: mac.tx_ucast_failures as u16,
            ..State::default()
        });
        ble.set_diag_config(&config(&stack.light_settings()));
        let mut counters = [0u8; DIAG_COUNTERS_MAX];
        let len = stack.diag_counters(&mut counters);
        ble.set_diag_counters(&counters[..len]);
    }

    pub fn execute(&mut self, c: DiagCommand, stack: &mut Bulb) -> Option<Command> {
        let now = stack.hal.now_ms();
        let at = now.wrapping_add(RESTART_MS);
        self.refresh_at = now;
        match c {
            DiagCommand::Identify => {
                stack.log_identify();
                return Some(Command::Identify { times: 3 });
            }
            DiagCommand::Light(c) => return Some(c),
            DiagCommand::LevelOptions(v) => {
                stack.set_level_options(v);
            }
            DiagCommand::ColorOptions(v) => {
                stack.set_color_options(v);
            }
            DiagCommand::Restart => self.restart = Some((at, false)),
            DiagCommand::FactoryReset => self.restart = Some((at, true)),
        }
        None
    }

    pub fn restart_due(&mut self, stack: &mut Bulb) {
        let Some((at, factory)) = self.restart else { return };
        if !reached(stack.hal.now_ms(), at) {
            return;
        }
        if factory {
            crate::factory_reset();
            stack.hal.retain(&[]);
        } else {
            stack.keep_for_restart();
        }
        crate::board::reboot()
    }
}

#[cfg(test)]
#[path = "tests/diag.rs"]
pub(crate) mod tests;
