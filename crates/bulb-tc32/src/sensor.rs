use zigbee::hal::{Hal, Wake};
use zigbee::mac::Role;
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, NodeInfo, Status, ZclCommand};
use zigbee::util::{due, Long};

use crate::board::BOARD;

pub const EP: u8 = 1;
pub const TEMPERATURE: u16 = 0x0402;
pub const MEASURED: u16 = 0x0000;
const S16: u8 = 0x29;
const HA: u16 = 0x0104;
const COORDINATOR: u16 = 0x0000;
const REPORT: u8 = 0x0a;
const TO_CLIENT_NO_DEFAULT_RESPONSE: u8 = 0x18;
pub const SAMPLE_MS: u32 = 30_000;
pub const CONVERSION_MS: u32 = 20;
pub const FIRST: i16 = 2_100;
pub const PRESS_STEP: i16 = 100;

const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: HA, device_id: 0x0302, device_version: 0, in_clusters: &[0x0000, TEMPERATURE], out_clusters: &[] }];

pub const NODE: NodeInfo = NodeInfo {
    manufacturer: "Outglow",
    model: "outglow-sensor",
    sw_build: crate::zb::VERSION,
    manufacturer_code: 0x1141,
    app_version: 1,
    hw_version: BOARD.hw_version,
    image_type: BOARD.image_type,
    file_version: crate::zb::FILE_VERSION,
    touchlink_master_key: None,
    install_code: None,
    role: Role::EndDevice { rx_on_when_idle: false },
    mains_powered: false,
};

pub struct Sensor {
    pub value: i16,
    pub sample_at: u32,
    pub ready_at: Option<u32>,
    pub report: bool,
}

impl Sensor {
    pub fn new(now: u32) -> Sensor {
        Sensor { value: FIRST, sample_at: now.wrapping_add(SAMPLE_MS), ready_at: None, report: false }
    }

    pub fn frame(&self, seq: u8) -> [u8; 8] {
        let [lo, hi] = self.value.to_le_bytes();
        let [id_lo, id_hi] = MEASURED.to_le_bytes();
        [TO_CLIENT_NO_DEFAULT_RESPONSE, seq, REPORT, id_lo, id_hi, S16, lo, hi]
    }
}

impl Application for Sensor {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if (ep, cluster, mfr) == (EP, TEMPERATURE, None) {
            each(MEASURED, AttrInfo { ty: S16, writable: false, reportable: true });
        }
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, out: &mut Long) {
        out.u16(self.value as u16);
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }

    fn tick<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        if !cx.joined() {
            return;
        }
        if self.ready_at.is_some_and(|at| due(now, at)) {
            self.ready_at = None;
            self.value = self.value.wrapping_add(1);
            self.report = true;
        }
        if due(now, self.sample_at) {
            self.sample_at = self.sample_at.wrapping_add(SAMPLE_MS);
            self.ready_at = Some(now.wrapping_add(CONVERSION_MS));
        }
        if self.report {
            self.report = false;
            let seq = cx.next_zcl_seq();
            cx.aps_data(COORDINATOR, EP, TEMPERATURE, HA, EP, &self.frame(seq));
        }
    }

    fn next_deadline(&self, _now: u32, joined: bool) -> Option<u32> {
        joined.then_some(self.ready_at.unwrap_or(self.sample_at))
    }

    fn woke<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, why: Wake) {
        if let Wake::Input(_) = why {
            self.value = self.value.wrapping_add(PRESS_STEP);
            self.report = true;
        }
    }
}

#[cfg(feature = "sensor")]
pub mod image {
    use zigbee::stack::{run, Stack};

    use super::{Sensor, NODE};
    use crate::cell::TakeOnce;
    use crate::zb::Tc32Hal;
    use crate::{board, radio, sleep};

    type Node = Stack<Tc32Hal, Sensor>;

    static STACK: TakeOnce<Option<Node>> = TakeOnce::new();

    pub fn main(retained: bool) -> ! {
        match retained {
            true => resume(),
            false => start(),
        }
    }

    fn start() -> ! {
        board::init();
        board::warm_reset();
        sleep::start();
        board::watchdog_start(crate::WATCHDOG_MS);
        radio::init();
        let slot = STACK.take_with(|| None).expect("the sensor's stack is taken once");
        run(Stack::with_in(slot, Tc32Hal::new(), NODE, Sensor::new))
    }

    fn resume() -> ! {
        board::init_retained();
        sleep::pins();
        board::watchdog_start(crate::WATCHDOG_MS);
        radio::init();
        let Some(stack) = STACK.kept().and_then(Option::as_mut) else { board::reboot() };
        let why = stack.hal.after_retention();
        stack.woke(why);
        run(stack)
    }
}

#[cfg(test)]
#[path = "tests/sensor.rs"]
mod tests;
