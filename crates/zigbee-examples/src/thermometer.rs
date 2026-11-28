use zigbee::hal::{AppItem, Hal};
use zigbee::stack::basic::{self, BasicInfo, PowerSource};
use zigbee::stack::identify;
use zigbee::stack::poll_control::{self as poll, PollControl, PollLimits};
use zigbee::stack::power_config::{self as pc, size, Battery, BatteryProfile};
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, Event, NodeInfo, PowerDescriptor, ReportDefault, Status, ZclCommand, OTA_OUT_CLUSTERS};
use zigbee::util::{due, Long};

use zigbee_sensors::{humidity, temperature, Humidity, Temperature};

pub const EP: u8 = 1;
pub const PROFILE_HA: u16 = 0x0104;
pub const TEMPERATURE_SENSOR: u16 = 0x0302;
pub const IMAGE_TYPE: u16 = 0x0402;
pub const BASIC: u16 = basic::CLUSTER;
pub const IDENTIFY: u16 = identify::CLUSTER;
pub const POWER: u16 = pc::CLUSTER;
pub const POLL: u16 = poll::CLUSTER;
pub const TEMPERATURE: u16 = temperature::CLUSTER;
pub const HUMIDITY: u16 = humidity::CLUSTER;
pub const IN_CLUSTERS: [u16; 6] = [BASIC, IDENTIFY, POWER, POLL, TEMPERATURE, HUMIDITY];

pub const MEASURE_MS: u32 = 300_000;
pub const TEMPERATURE_RANGE: (i16, i16) = (-4_000, 8_500);
pub const HUMIDITY_RANGE: (u16, u16) = (0, 10_000);
pub const BATTERY: BatteryProfile = BatteryProfile { size: size::AA, quantity: 2, rated_100mv: 30, empty_mv: 2_000, full_mv: 3_000 };
pub const ALARM_MIN_VOLTAGE: u8 = 0x01;
pub const LOW_100MV: u8 = 22;
pub const POLL_LIMITS: PollLimits = PollLimits { check_in_min_qs: 240, long_poll_min_qs: 20, fast_poll_timeout_max_qs: 480 };

pub const BATTERY_RECORD: AppItem = AppItem::new(20);
pub const POLL_RECORD: AppItem = AppItem::new(21);
const BATTERY_UNSAVED: u8 = 1;
const POLL_UNSAVED: u8 = 2;

pub const PERCENTAGE_AT: Attr = Attr { ep: EP, cluster: POWER, id: pc::BATTERY_PERCENTAGE_REMAINING, mfr: None };
pub const ALARM_STATE_AT: Attr = Attr { ep: EP, cluster: POWER, id: pc::BATTERY_ALARM_STATE, mfr: None };

pub const PERCENTAGE_REPORT: ReportDefault = ReportDefault::new(PERCENTAGE_AT, 3600, 43200, 2);
pub static DEFAULT_REPORTS: [ReportDefault; 4] = [Temperature::report_default(EP), Humidity::report_default(EP), ReportDefault::new(ALARM_STATE_AT, 0, 0, 0), PERCENTAGE_REPORT];
const _: () = assert!(DEFAULT_REPORTS.len() <= zigbee::stack::DEFAULT_REPORTS_MAX, "every default report has an entry in the core's table");

const ENDPOINTS: [Endpoint; 1] =
    [Endpoint { id: EP, profile: PROFILE_HA, device_id: TEMPERATURE_SENSOR, device_version: 0, in_clusters: &IN_CLUSTERS, out_clusters: OTA_OUT_CLUSTERS }];

const fn basic_info(node: &NodeInfo) -> BasicInfo {
    BasicInfo { power_source: PowerSource::Battery, ..BasicInfo::new(node) }
}

const fn fresh_battery() -> Battery {
    Battery::new(EP, BATTERY).with_alarms(ALARM_MIN_VOLTAGE, LOW_100MV, [0; 3])
}

#[doc = include_str!("../docs/climate-sensor.md")]
pub struct ClimateSensor {
    pub temperature: Temperature,
    pub humidity: Humidity,
    pub battery: Battery,
    pub poll: PollControl,
    pub measure_at: u32,
    pub measurements: u32,
    unsaved: u8,
}

impl ClimateSensor {
    pub const fn new(now: u32) -> ClimateSensor {
        ClimateSensor {
            temperature: Temperature::new(EP, TEMPERATURE_RANGE.0, TEMPERATURE_RANGE.1),
            humidity: Humidity::new(EP, HUMIDITY_RANGE.0, HUMIDITY_RANGE.1),
            battery: fresh_battery(),
            poll: PollControl::new(EP, POLL_LIMITS),
            measure_at: now.wrapping_add(MEASURE_MS),
            measurements: 0,
            unsaved: 0,
        }
    }

    pub fn measure_due(&self, now: u32) -> bool {
        due(now, self.measure_at)
    }

    pub fn measured<H: Hal>(&mut self, cx: &mut Cx<'_, H>, centi_c: i16, centi_rh: u16, battery_mv: u16) {
        self.temperature.set(cx, Some(centi_c));
        self.humidity.set(cx, Some(centi_rh));
        self.battery.measured(cx, battery_mv);
        self.measurements += 1;
        let now = cx.now();
        self.next_measurement(now);
    }

    fn next_measurement(&mut self, now: u32) {
        while due(now, self.measure_at) {
            self.measure_at = self.measure_at.wrapping_add(MEASURE_MS);
        }
    }

    fn save<H: Hal>(&mut self, cx: &mut Cx<'_, H>, records: u8) {
        self.unsaved |= records;
        if self.unsaved & BATTERY_UNSAVED != 0 && cx.nv_store(BATTERY_RECORD, &self.battery.record()) {
            self.unsaved &= !BATTERY_UNSAVED;
        }
        if self.unsaved & POLL_UNSAVED != 0 && cx.nv_store(POLL_RECORD, &self.poll.record()) {
            self.unsaved &= !POLL_UNSAVED;
        }
    }

    fn defaults<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.battery = fresh_battery();
        self.poll.reset(cx);
    }
}

impl Application for ClimateSensor {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        match (ep, cluster, mfr) {
            (EP, BASIC, None) => basic::attributes(each),
            (EP, POWER, None) => pc::attributes(each),
            (EP, POLL, None) => poll::attributes(each),
            (EP, TEMPERATURE, None) => self.temperature.attributes(each),
            (EP, HUMIDITY, None) => self.humidity.attributes(each),
            _ => {}
        }
    }

    fn read<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        let _ = match at.cluster {
            BASIC => basic::read(&basic_info(cx.node()), at.id, out),
            POWER => self.battery.read(at.id, out),
            POLL => self.poll.read(at.id, out),
            TEMPERATURE => self.temperature.read(at.id, out),
            _ => self.humidity.read(at.id, out),
        };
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
            _ => {
                self.poll.write(cx, at.id, value);
                self.save(cx, POLL_UNSAVED);
            }
        }
    }

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        if c.cluster != POLL {
            return Some(Status::UNSUP_COMMAND);
        }
        let before = self.poll.intervals();
        let status = self.poll.command(cx, c);
        if self.poll.intervals() != before {
            self.save(cx, POLL_UNSAVED);
        }
        status
    }

    fn tick<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        if self.unsaved != 0 {
            self.save(cx, 0);
        }
        self.poll.tick(cx, now);
        self.next_measurement(now);
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, _joined: bool) {
        let mut record = [0u8; pc::RECORD_LEN];
        if let Some(n) = cx.nv_load(BATTERY_RECORD, &mut record) {
            self.battery.restore(&record[..n]);
        }
        let mut record = [0u8; poll::RECORD_LEN];
        if let Some(n) = cx.nv_load(POLL_RECORD, &mut record) {
            self.poll.restore(&record[..n]);
        }
        self.poll.start(cx);
    }

    fn factory_reset<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.defaults(cx);
    }

    fn reset_to_defaults<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.defaults(cx);
        self.save(cx, BATTERY_UNSAVED | POLL_UNSAVED);
    }

    fn next_deadline(&self, _now: u32, joined: bool) -> Option<u32> {
        let measure = joined.then_some(self.measure_at);
        match (measure, self.poll.next_deadline(joined)) {
            (Some(a), Some(b)) => Some(if due(b, a) { a } else { b }),
            (a, b) => a.or(b),
        }
    }

    fn event<H: Hal>(&mut self, cx: &mut Cx<'_, H>, event: Event<'_>) {
        self.poll.event(cx, &event);
    }

    fn announces(&self, at: Attr) -> bool {
        self.temperature.announces(at) || self.humidity.announces(at) || self.battery.announces(at)
    }

    fn default_reports(&self) -> &'static [ReportDefault] {
        &DEFAULT_REPORTS
    }

    fn basic(&self, node: &NodeInfo) -> Option<BasicInfo> {
        Some(basic_info(node))
    }

    fn power_descriptor(&self, _node: &NodeInfo) -> PowerDescriptor {
        PowerDescriptor::battery(PowerDescriptor::DISPOSABLE, self.battery.percentage_x2())
    }
}
