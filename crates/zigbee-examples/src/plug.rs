use zigbee::hal::{AppItem, Hal};
use zigbee::stack::basic::{self, BasicInfo, PowerSource};
use zigbee::stack::groups;
pub use zigbee::stack::groups::{ADD_GROUP, ADD_GROUP_IF_IDENTIFYING, GET_GROUP_MEMBERSHIP, REMOVE_ALL_GROUPS, REMOVE_GROUP, VIEW_GROUP};
use zigbee::stack::zcl_codes::ty;
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, Event, NodeInfo, ReportDefault, Status, ZclCommand, OTA_OUT_CLUSTERS};
use zigbee::util::Long;

pub const ENDPOINT: u8 = 1;
pub const PROFILE_HA: u16 = 0x0104;
pub const DEVICE_SMART_PLUG: u16 = 0x0051;
pub const DEVICE_VERSION: u8 = 1;

pub const IDENTIFY: u16 = 0x0003;
pub const GROUPS: u16 = groups::CLUSTER;
pub const ON_OFF: u16 = 0x0006;
pub const ELECTRICAL_MEASUREMENT: u16 = 0x0B04;
pub const IN_CLUSTERS: [u16; 5] = [basic::CLUSTER, IDENTIFY, GROUPS, ON_OFF, ELECTRICAL_MEASUREMENT];

pub const CLUSTER_REVISION: u16 = zigbee::stack::zcl_codes::CLUSTER_REVISION;
pub const ON_OFF_REVISION: u16 = 2;
pub const ELECTRICAL_REVISION: u16 = 3;

pub const ATTR_ON_OFF: u16 = 0x0000;
pub const ATTR_START_UP_ON_OFF: u16 = 0x4003;
pub const ATTR_MEASUREMENT_TYPE: u16 = 0x0000;
pub const ATTR_RMS_VOLTAGE: u16 = 0x0505;
pub const ATTR_RMS_CURRENT: u16 = 0x0508;
pub const ATTR_ACTIVE_POWER: u16 = 0x050B;

pub const OFF: u8 = 0x00;
pub const ON: u8 = 0x01;
pub const TOGGLE: u8 = 0x02;

pub const START_UP_OFF: u8 = 0x00;
pub const START_UP_ON: u8 = 0x01;
pub const START_UP_TOGGLE: u8 = 0x02;
pub const START_UP_PREVIOUS: u8 = 0xFF;
pub const START_UP_DEFAULT: u8 = START_UP_PREVIOUS;

pub const MEASURES_ACTIVE_AC_PHASE_A: u32 = 0x0000_0009;
pub const FORMATTING: [(u16, u16); 6] = [(0x0600, 1), (0x0601, 1), (0x0602, 1), (0x0603, 1000), (0x0604, 1), (0x0605, 10)];

pub const RECORD: AppItem = AppItem::new(0x30);

const READ_ONLY: AttrInfo = AttrInfo { ty: ty::UINT16, writable: false, reportable: false };
const MEASURED: AttrInfo = AttrInfo { ty: ty::UINT16, writable: false, reportable: true };

static ON_OFF_ATTRIBUTES: [(u16, AttrInfo); 3] = [
    (ATTR_ON_OFF, AttrInfo { ty: ty::BOOL, writable: false, reportable: true }),
    (ATTR_START_UP_ON_OFF, AttrInfo { ty: ty::ENUM8, writable: true, reportable: false }),
    (CLUSTER_REVISION, READ_ONLY),
];
static ELECTRICAL_ATTRIBUTES: [(u16, AttrInfo); 11] = [
    (ATTR_MEASUREMENT_TYPE, AttrInfo { ty: ty::MAP32, ..READ_ONLY }),
    (ATTR_RMS_VOLTAGE, MEASURED),
    (ATTR_RMS_CURRENT, MEASURED),
    (ATTR_ACTIVE_POWER, AttrInfo { ty: ty::INT16, ..MEASURED }),
    (FORMATTING[0].0, READ_ONLY),
    (FORMATTING[1].0, READ_ONLY),
    (FORMATTING[2].0, READ_ONLY),
    (FORMATTING[3].0, READ_ONLY),
    (FORMATTING[4].0, READ_ONLY),
    (FORMATTING[5].0, READ_ONLY),
    (CLUSTER_REVISION, READ_ONLY),
];

const fn at(cluster: u16, id: u16) -> Attr {
    Attr { ep: ENDPOINT, cluster, id, mfr: None }
}

pub const ON_OFF_AT: Attr = at(ON_OFF, ATTR_ON_OFF);
pub const VOLTAGE_AT: Attr = at(ELECTRICAL_MEASUREMENT, ATTR_RMS_VOLTAGE);
pub const CURRENT_AT: Attr = at(ELECTRICAL_MEASUREMENT, ATTR_RMS_CURRENT);
pub const POWER_AT: Attr = at(ELECTRICAL_MEASUREMENT, ATTR_ACTIVE_POWER);

pub static DEFAULT_REPORTS: [ReportDefault; 2] = [ReportDefault::new(ON_OFF_AT, 0, 600, 0), ReportDefault::new(POWER_AT, 1, 600, 10)];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Reading {
    pub volts: u16,
    pub milliamps: u16,
    pub deciwatts: i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plug {
    on: bool,
    start_up: u8,
    meter: Reading,
    identifying: bool,
}

impl Default for Plug {
    fn default() -> Plug {
        Plug::new()
    }
}

impl Plug {
    pub const fn new() -> Plug {
        Plug { on: false, start_up: START_UP_DEFAULT, meter: Reading { volts: 0, milliamps: 0, deciwatts: 0 }, identifying: false }
    }

    pub fn relay(&self) -> bool {
        self.on
    }

    pub fn start_up(&self) -> u8 {
        self.start_up
    }

    pub fn identifying(&self) -> bool {
        self.identifying
    }

    pub fn reading(&self) -> Reading {
        match self.on {
            true => self.meter,
            false => Reading { milliamps: 0, deciwatts: 0, ..self.meter },
        }
    }

    pub fn measured<H: Hal>(&mut self, cx: &mut Cx<'_, H>, meter: Reading) {
        self.meter = meter;
        Self::announce(cx);
    }

    pub fn switch<H: Hal>(&mut self, cx: &mut Cx<'_, H>, on: bool) {
        if on != self.on {
            self.on = on;
            cx.changed(ON_OFF_AT);
            Self::announce(cx);
            self.store(cx);
        }
    }

    fn announce<H: Hal>(cx: &mut Cx<'_, H>) {
        [VOLTAGE_AT, CURRENT_AT, POWER_AT].into_iter().for_each(|at| cx.changed(at));
    }

    fn store<H: Hal>(&self, cx: &mut Cx<'_, H>) {
        cx.nv_store(RECORD, &[self.on as u8, self.start_up]);
    }

    fn table(cluster: u16) -> &'static [(u16, AttrInfo)] {
        match cluster {
            ON_OFF => &ON_OFF_ATTRIBUTES,
            GROUPS => &groups::ATTRIBUTES,
            ELECTRICAL_MEASUREMENT => &ELECTRICAL_ATTRIBUTES,
            _ => &[],
        }
    }

    fn revision(cluster: u16) -> u16 {
        match cluster {
            ON_OFF => ON_OFF_REVISION,
            _ => ELECTRICAL_REVISION,
        }
    }

    fn basic_info(node: &NodeInfo) -> BasicInfo {
        BasicInfo { power_source: PowerSource::Mains, ..BasicInfo::new(node) }
    }

    fn electrical(&self, id: u16, out: &mut Long) {
        let r = self.reading();
        match id {
            ATTR_MEASUREMENT_TYPE => out.u32(MEASURES_ACTIVE_AC_PHASE_A),
            ATTR_RMS_VOLTAGE => out.u16(r.volts),
            ATTR_RMS_CURRENT => out.u16(r.milliamps),
            ATTR_ACTIVE_POWER => out.u16(r.deciwatts as u16),
            _ => out.u16(FORMATTING.iter().find(|f| f.0 == id).map_or(1, |f| f.1)),
        }
    }

    fn on_off<H: Hal>(&mut self, cx: &mut Cx<'_, H>, id: u8) -> Status {
        let on = match id {
            OFF => false,
            ON => true,
            TOGGLE => !self.on,
            _ => return Status::UNSUP_COMMAND,
        };
        self.switch(cx, on);
        Status::SUCCESS
    }
}

impl Application for Plug {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        (index == 0).then_some(Endpoint {
            id: ENDPOINT,
            profile: PROFILE_HA,
            device_id: DEVICE_SMART_PLUG,
            device_version: DEVICE_VERSION,
            in_clusters: &IN_CLUSTERS,
            out_clusters: OTA_OUT_CLUSTERS,
        })
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        match (ep, cluster, mfr) {
            (ENDPOINT, basic::CLUSTER, None) => basic::attributes(each),
            (ENDPOINT, _, None) => Self::table(cluster).iter().for_each(|(id, info)| each(*id, *info)),
            _ => {}
        }
    }

    fn read<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        match (at.cluster, at.id) {
            (basic::CLUSTER, id) => {
                basic::read(&Self::basic_info(cx.node()), id, out);
            }
            (GROUPS, id) => {
                groups::read(id, out);
            }
            (_, CLUSTER_REVISION) => out.u16(Self::revision(at.cluster)),
            (ON_OFF, ATTR_ON_OFF) => out.u8(self.on as u8),
            (ON_OFF, _) => out.u8(self.start_up),
            (_, id) => self.electrical(id, out),
        }
    }

    fn check(&self, _at: Attr, value: &[u8]) -> Status {
        match value {
            [START_UP_OFF | START_UP_ON | START_UP_TOGGLE | START_UP_PREVIOUS] => Status::SUCCESS,
            _ => Status::INVALID_VALUE,
        }
    }

    fn write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, _at: Attr, value: &[u8]) {
        self.start_up = value[0];
        self.store(cx);
    }

    fn commands(&self, _ep: u8, cluster: u16, generated: bool) -> &[u8] {
        match (cluster, generated) {
            (basic::CLUSTER, false) => &[basic::RESET_TO_FACTORY_DEFAULTS],
            (ON_OFF, false) => &[OFF, ON, TOGGLE],
            (GROUPS, generated) => groups::commands(generated),
            _ => &[],
        }
    }

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, rsp: &mut Long) -> Option<Status> {
        match (c.to_client, c.cluster) {
            (false, ON_OFF) => Some(self.on_off(cx, c.id)),
            (false, GROUPS) => groups::command(cx, c, rsp, |_| {}),
            _ => Some(Status::UNSUP_COMMAND),
        }
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, _joined: bool) {
        let mut record = [0u8; 2];
        if cx.nv_load(RECORD, &mut record) != Some(2) {
            return;
        }
        let previous = record[0] != 0;
        self.start_up = record[1];
        self.on = match self.start_up {
            START_UP_OFF => false,
            START_UP_ON => true,
            START_UP_TOGGLE => !previous,
            _ => previous,
        };
        if self.on != previous {
            self.store(cx);
        }
    }

    fn factory_reset<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.start_up = START_UP_DEFAULT;
        self.store(cx);
    }

    fn reset_to_defaults<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.factory_reset(cx);
    }

    fn announces(&self, at: Attr) -> bool {
        [ON_OFF_AT, VOLTAGE_AT, CURRENT_AT, POWER_AT].contains(&at)
    }

    fn default_reports(&self) -> &'static [ReportDefault] {
        &DEFAULT_REPORTS
    }

    fn event<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, event: Event<'_>) {
        if let Event::Identify { seconds, .. } = event {
            self.identifying = seconds != 0;
        }
    }

    fn basic(&self, node: &NodeInfo) -> Option<BasicInfo> {
        Some(Self::basic_info(node))
    }
}
