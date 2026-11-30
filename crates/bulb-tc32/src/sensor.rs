use zigbee::hal::{AppItem, Hal, Wake};
use zigbee::mac::Role;
use zigbee::stack::basic::{self, BasicInfo, PowerSource};
use zigbee::stack::identify;
use zigbee::stack::poll_control::{self as poll, PollControl, PollLimits};
use zigbee::stack::power_config::{self as pc, size, Battery, BatteryProfile};
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, Event, NodeInfo, PowerDescriptor, ReportDefault, Status, ZclCommand};
use zigbee::util::{due, Long};
use zigbee_sensors::temperature::{self as temperature, Temperature};

use crate::adc::{self, Sense};
use crate::board::BOARD;
use crate::sleep::Pin;

pub const EP: u8 = 1;
pub const BASIC: u16 = basic::CLUSTER;
pub const POWER: u16 = pc::CLUSTER;
pub const POLL: u16 = poll::CLUSTER;
pub const IDENTIFY: u16 = identify::CLUSTER;
pub const TEMPERATURE: u16 = Temperature::CLUSTER;
pub const MEASURED: u16 = temperature::MEASURED_VALUE;
pub const MIN_MEASURED: u16 = temperature::MIN_MEASURED_VALUE;
pub const MAX_MEASURED: u16 = temperature::MAX_MEASURED_VALUE;
pub const TEMPERATURE_REVISION: u16 = temperature::REVISION;
pub const CLUSTER_REVISION: u16 = temperature::CLUSTER_REVISION;
pub const NO_LIMIT: i16 = temperature::UNKNOWN;
const THERMOMETER: Temperature = Temperature::new(EP, NO_LIMIT, NO_LIMIT).with_value(Some(FIRST));
const HA: u16 = 0x0104;
pub const SAMPLE_MS: u32 = 30_000;
pub const CONVERSION_MS: u32 = 20;
pub const FIRST: i16 = 2_100;
pub const PRESS_STEP: i16 = 100;
pub const RECORD: AppItem = AppItem::new(20);
pub const POLL_RECORD: AppItem = AppItem::new(21);
pub const POLL_LIMITS: PollLimits = PollLimits { check_in_min_qs: 240, long_poll_min_qs: 20, fast_poll_timeout_max_qs: 480 };
const POLL_SERVER: PollControl = PollControl::new(EP, POLL_LIMITS);

pub const MEASURED_AT: Attr = Temperature::measured_at(EP);
pub const PERCENTAGE_AT: Attr = Attr { ep: EP, cluster: POWER, id: pc::BATTERY_PERCENTAGE_REMAINING, mfr: None };
pub const ALARM_STATE_AT: Attr = Attr { ep: EP, cluster: POWER, id: pc::BATTERY_ALARM_STATE, mfr: None };

static DEFAULTS: [ReportDefault; 3] = [
    ReportDefault::new(MEASURED_AT, 0, 3600, 1),
    ReportDefault::new(PERCENTAGE_AT, 3600, 43200, 2),
    ReportDefault::new(ALARM_STATE_AT, 0, 0, 0),
];

pub const OTA: u16 = 0x0019;
pub const OUT_CLUSTERS: &[u16] = if cfg!(feature = "sensor-ota") { &[OTA] } else { &[] };
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: HA, device_id: 0x0302, device_version: 0, in_clusters: &[BASIC, IDENTIFY, POWER, TEMPERATURE, POLL], out_clusters: OUT_CLUSTERS }];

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

pub const ROLE: Role = Role::EndDevice { rx_on_when_idle: false };

const _: () = assert!(
    NODE.role.routes() == ROLE.routes() && NODE.role.listens() == ROLE.listens(),
    "the role Tc32Hal fixes in the sensor's image is the role of its node"
);

const fn basic_info(node: &NodeInfo) -> BasicInfo {
    BasicInfo { power_source: PowerSource::Battery, ..BasicInfo::new(node) }
}

pub trait BatteryVoltage {
    const PROFILE: BatteryProfile;
    const SOURCE: u8 = PowerDescriptor::DISPOSABLE;

    fn millivolts(&mut self) -> Option<u16>;
}

#[doc = include_str!("../docs/sensor-indicator.md")]
pub trait Indicator {
    fn indicate(&mut self, _on: bool) {}
}

pub const LI_ION_BEHIND_LDO: BatteryProfile = BatteryProfile { size: size::OTHER, quantity: 1, rated_100mv: 37, empty_mv: 3_000, full_mv: 3_300 };
pub const TWO_AA: BatteryProfile = BatteryProfile { size: size::AA, quantity: 2, rated_100mv: 30, empty_mv: 2_000, full_mv: 3_000 };

#[doc = include_str!("../docs/sensor-battery.md")]
pub struct TZigbee;

impl TZigbee {
    pub const SENSE: Sense = Sense::new(Pin { port: 1, bit: 6 });
    pub const BOARD: &'static str = "LILYGO_T_ZigBee-1.00";
    pub const GREEN_LED: Pin = Pin { port: 0, bit: 0 };
}

impl Indicator for TZigbee {
    fn indicate(&mut self, on: bool) {
        crate::sleep::held_output(Self::GREEN_LED, on);
    }
}

impl BatteryVoltage for TZigbee {
    const PROFILE: BatteryProfile = LI_ION_BEHIND_LDO;
    const SOURCE: u8 = PowerDescriptor::RECHARGEABLE;

    fn millivolts(&mut self) -> Option<u16> {
        adc::millivolts(Self::SENSE)
    }
}

pub const FLASH_STOP_MV: u16 = 2_000;
pub const FLASH_RESUME_MV: u16 = 2_200;
#[doc = include_str!("../docs/flash-supply.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlashSupply {
    pub low: bool,
}

impl FlashSupply {
    pub const fn new() -> FlashSupply {
        FlashSupply { low: false }
    }

    pub fn ready(&mut self, mv: Option<u16>) -> bool {
        if let Some(mv) = mv {
            self.low = match self.low {
                true => mv <= FLASH_RESUME_MV,
                false => mv < FLASH_STOP_MV,
            };
        }
        !self.low
    }
}

pub fn supply_mv() -> Option<u16> {
    adc::millivolts(TZigbee::SENSE)
}

pub fn hal() -> crate::zb::Tc32Hal {
    let mut hal = crate::zb::Tc32Hal::new();
    zigbee::hal::Nv::nv_housekeep(&mut hal);
    hal
}

pub struct Sensor<B: BatteryVoltage + Indicator> {
    pub temperature: Temperature,
    pub sample_at: u32,
    pub ready_at: Option<u32>,
    pub battery: Battery,
    pub poll: PollControl,
    pub board: B,
    pub unsaved: u8,
}

pub const BATTERY_UNSAVED: u8 = 1;
pub const POLL_UNSAVED: u8 = 2;

impl<B: BatteryVoltage + Indicator> Sensor<B> {
    pub fn new(now: u32, board: B) -> Sensor<B> {
        Sensor { temperature: THERMOMETER, sample_at: now.wrapping_add(SAMPLE_MS), ready_at: None, battery: Battery::new(EP, B::PROFILE), poll: POLL_SERVER, board, unsaved: 0 }
    }

    fn measure<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        if let Some(mv) = self.board.millivolts() {
            self.battery.measured(cx, mv);
        }
    }

    fn raise<H: Hal>(&mut self, cx: &mut Cx<'_, H>, step: i16) {
        let value = self.temperature.value().unwrap_or(FIRST).wrapping_add(step);
        self.temperature.set(cx, Some(value));
    }

    fn fresh_battery<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.battery = Battery::new(EP, B::PROFILE);
        self.measure(cx);
    }

    fn store_poll<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.save(cx, POLL_UNSAVED);
    }

    fn on_command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, cluster: u16, run: impl FnOnce(&mut PollControl, &mut Cx<'_, H>) -> Option<Status>) -> Option<Status> {
        if cluster != POLL {
            return Some(Status::UNSUP_COMMAND);
        }
        let before = self.poll.intervals();
        let status = run(&mut self.poll, cx);
        if self.poll.intervals() != before {
            self.store_poll(cx);
        }
        status
    }

    fn save<H: Hal>(&mut self, cx: &mut Cx<'_, H>, records: u8) {
        self.unsaved |= records;
        if self.unsaved & BATTERY_UNSAVED != 0 && cx.nv_store(RECORD, &self.battery.record()) {
            self.unsaved &= !BATTERY_UNSAVED;
        }
        if self.unsaved & POLL_UNSAVED != 0 && cx.nv_store(POLL_RECORD, &self.poll.record()) {
            self.unsaved &= !POLL_UNSAVED;
        }
    }
}

impl<B: BatteryVoltage + Indicator> Application for Sensor<B> {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        match (ep, cluster, mfr) {
            (EP, BASIC, None) => basic::attributes(each),
            (EP, POWER, None) => pc::attributes(each),
            (EP, POLL, None) => poll::attributes(each),
            (EP, TEMPERATURE, None) => self.temperature.attributes(each),
            _ => {}
        }
    }

    fn read<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        match (at.cluster, at.id) {
            (BASIC, id) => {
                basic::read(&basic_info(cx.node()), id, out);
            }
            (POWER, id) => {
                self.battery.read(id, out);
            }
            (POLL, id) => {
                self.poll.read(id, out);
            }
            (TEMPERATURE, id) => {
                self.temperature.read(id, out);
            }
            _ => {}
        }
    }

    fn check(&self, at: Attr, value: &[u8]) -> Status {
        match at.cluster {
            POWER => self.battery.check(at.id, value),
            POLL => self.poll.check(at.id, value),
            _ => Status::READ_ONLY,
        }
    }

    fn write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, value: &[u8]) {
        match at.cluster {
            POWER => {
                self.battery.write(cx, at.id, value);
                self.save(cx, BATTERY_UNSAVED);
            }
            POLL => {
                self.poll.write(cx, at.id, value);
                self.store_poll(cx);
            }
            _ => {}
        }
    }

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        self.on_command(cx, c.cluster, |poll, cx| poll.command(cx, c))
    }

    fn tick<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        if self.unsaved != 0 {
            self.save(cx, 0);
        }
        self.poll.tick(cx, now);
        if !cx.joined() {
            return;
        }
        if self.ready_at.is_some_and(|at| due(now, at)) {
            self.ready_at = None;
            self.raise(cx, 1);
            self.measure(cx);
        }
        if due(now, self.sample_at) {
            self.sample_at = self.sample_at.wrapping_add(SAMPLE_MS);
            self.ready_at = Some(now.wrapping_add(CONVERSION_MS));
        }
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, _joined: bool) {
        let mut record = [0u8; pc::RECORD_LEN];
        if let Some(n) = cx.nv_load(RECORD, &mut record) {
            self.battery.restore(&record[..n]);
        }
        let mut record = [0u8; poll::RECORD_LEN];
        if let Some(n) = cx.nv_load(POLL_RECORD, &mut record) {
            self.poll.restore(&record[..n]);
        }
        self.poll.start(cx);
        self.measure(cx);
    }

    fn factory_reset<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.fresh_battery(cx);
        self.poll.reset(cx);
    }

    fn reset_to_defaults<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.fresh_battery(cx);
        self.poll.reset(cx);
        self.save(cx, BATTERY_UNSAVED | POLL_UNSAVED);
    }

    fn next_deadline(&self, _now: u32, joined: bool) -> Option<u32> {
        let sample = joined.then_some(self.ready_at.unwrap_or(self.sample_at));
        match (sample, self.poll.next_deadline(joined)) {
            (Some(a), Some(b)) => Some(if due(b, a) { a } else { b }),
            (a, b) => a.or(b),
        }
    }

    fn event<H: Hal>(&mut self, cx: &mut Cx<'_, H>, event: Event<'_>) {
        if let Event::Identify { seconds, .. } = event {
            self.board.indicate(seconds != 0);
        }
        self.poll.event(cx, &event);
    }

    fn woke<H: Hal>(&mut self, cx: &mut Cx<'_, H>, why: Wake) {
        if cx.identifying(EP) {
            self.board.indicate(true);
        }
        if let Wake::Input(_) = why {
            self.raise(cx, PRESS_STEP);
        }
    }

    fn announces(&self, at: Attr) -> bool {
        self.temperature.announces(at) || self.battery.announces(at)
    }

    fn default_reports(&self) -> &'static [ReportDefault] {
        &DEFAULTS
    }

    fn basic(&self, node: &NodeInfo) -> Option<BasicInfo> {
        Some(basic_info(node))
    }

    fn power_descriptor(&self, _node: &NodeInfo) -> PowerDescriptor {
        PowerDescriptor::battery(B::SOURCE, self.battery.percentage_x2())
    }
}

pub mod image {
    use zigbee::stack::{run, Stack};

    use super::{Sensor, TZigbee, NODE};
    use crate::board::{str_eq, BOARD};
    use crate::cell::TakeOnce;
    use crate::zb::Tc32Hal;
    use crate::{board, radio, sleep};

    type Node = Stack<Tc32Hal, Sensor<TZigbee>>;

    #[cfg(not(test))]
    const _: () = assert!(str_eq(BOARD.name, TZigbee::BOARD), "the sensor image knows the battery of the LILYGO T-Zigbee only");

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
        run(Stack::with_in(slot, super::hal(), NODE, |now| Sensor::new(now, TZigbee)))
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
