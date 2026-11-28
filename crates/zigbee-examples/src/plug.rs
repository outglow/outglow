use zigbee::hal::{AppItem, Hal};
use zigbee::stack::basic::{self, BasicInfo, PowerSource};
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, Event, NodeInfo, ReportDefault, Status, ZclCommand, OTA_OUT_CLUSTERS};
use zigbee::util::{Long, Reader};

pub const ENDPOINT: u8 = 1;
pub const PROFILE_HA: u16 = 0x0104;
pub const DEVICE_SMART_PLUG: u16 = 0x0051;
pub const DEVICE_VERSION: u8 = 1;

pub const IDENTIFY: u16 = 0x0003;
pub const GROUPS: u16 = 0x0004;
pub const ON_OFF: u16 = 0x0006;
pub const ELECTRICAL_MEASUREMENT: u16 = 0x0B04;
pub const IN_CLUSTERS: [u16; 5] = [basic::CLUSTER, IDENTIFY, GROUPS, ON_OFF, ELECTRICAL_MEASUREMENT];

pub const CLUSTER_REVISION: u16 = 0xFFFD;
pub const ON_OFF_REVISION: u16 = 2;
pub const GROUPS_REVISION: u16 = 3;
pub const ELECTRICAL_REVISION: u16 = 3;

pub const ATTR_ON_OFF: u16 = 0x0000;
pub const ATTR_START_UP_ON_OFF: u16 = 0x4003;
pub const ATTR_NAME_SUPPORT: u16 = 0x0000;
pub const ATTR_MEASUREMENT_TYPE: u16 = 0x0000;
pub const ATTR_RMS_VOLTAGE: u16 = 0x0505;
pub const ATTR_RMS_CURRENT: u16 = 0x0508;
pub const ATTR_ACTIVE_POWER: u16 = 0x050B;

pub const OFF: u8 = 0x00;
pub const ON: u8 = 0x01;
pub const TOGGLE: u8 = 0x02;

pub const ADD_GROUP: u8 = 0x00;
pub const VIEW_GROUP: u8 = 0x01;
pub const GET_GROUP_MEMBERSHIP: u8 = 0x02;
pub const REMOVE_GROUP: u8 = 0x03;
pub const REMOVE_ALL_GROUPS: u8 = 0x04;
pub const ADD_GROUP_IF_IDENTIFYING: u8 = 0x05;

pub const START_UP_OFF: u8 = 0x00;
pub const START_UP_ON: u8 = 0x01;
pub const START_UP_TOGGLE: u8 = 0x02;
pub const START_UP_PREVIOUS: u8 = 0xFF;
pub const START_UP_DEFAULT: u8 = START_UP_PREVIOUS;

pub const MEASURES_ACTIVE_AC_PHASE_A: u32 = 0x0000_0009;
pub const FORMATTING: [(u16, u16); 6] = [(0x0600, 1), (0x0601, 1), (0x0602, 1), (0x0603, 1000), (0x0604, 1), (0x0605, 10)];

pub const RECORD: AppItem = AppItem::new(0x30);

const FC_CLUSTER_RSP: u8 = 0x19;
const T_BOOL: u8 = 0x10;
const T_MAP8: u8 = 0x18;
const T_MAP32: u8 = 0x1B;
const T_U16: u8 = 0x21;
const T_S16: u8 = 0x29;
const T_ENUM8: u8 = 0x30;

const READ_ONLY: AttrInfo = AttrInfo { ty: T_U16, writable: false, reportable: false };
const MEASURED: AttrInfo = AttrInfo { ty: T_U16, writable: false, reportable: true };

static ON_OFF_ATTRIBUTES: [(u16, AttrInfo); 3] = [
    (ATTR_ON_OFF, AttrInfo { ty: T_BOOL, writable: false, reportable: true }),
    (ATTR_START_UP_ON_OFF, AttrInfo { ty: T_ENUM8, writable: true, reportable: false }),
    (CLUSTER_REVISION, READ_ONLY),
];
static GROUPS_ATTRIBUTES: [(u16, AttrInfo); 2] = [(ATTR_NAME_SUPPORT, AttrInfo { ty: T_MAP8, ..READ_ONLY }), (CLUSTER_REVISION, READ_ONLY)];
static ELECTRICAL_ATTRIBUTES: [(u16, AttrInfo); 11] = [
    (ATTR_MEASUREMENT_TYPE, AttrInfo { ty: T_MAP32, ..READ_ONLY }),
    (ATTR_RMS_VOLTAGE, MEASURED),
    (ATTR_RMS_CURRENT, MEASURED),
    (ATTR_ACTIVE_POWER, AttrInfo { ty: T_S16, ..MEASURED }),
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
            GROUPS => &GROUPS_ATTRIBUTES,
            ELECTRICAL_MEASUREMENT => &ELECTRICAL_ATTRIBUTES,
            _ => &[],
        }
    }

    fn revision(cluster: u16) -> u16 {
        match cluster {
            ON_OFF => ON_OFF_REVISION,
            GROUPS => GROUPS_REVISION,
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

    fn groups<H: Hal>(cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, rsp: &mut Long) -> Option<Status> {
        let mut r = Reader::new(c.payload);
        rsp.bytes(&[FC_CLUSTER_RSP, c.seq, c.id]);
        let answered = match c.id {
            ADD_GROUP => {
                let group = r.u16()?;
                rsp.u8(cx.group_add(group).0);
                rsp.u16(group);
                c.unicast
            }
            VIEW_GROUP => {
                let group = r.u16()?;
                rsp.u8(cx.group_status(group).0);
                rsp.u16(group);
                rsp.u8(0);
                c.unicast
            }
            GET_GROUP_MEMBERSHIP => {
                let asked = r.u8()?;
                let wanted = r.take(2 * asked as usize)?;
                rsp.u8(cx.groups_free() as u8);
                let count_at = rsp.len();
                rsp.u8(0);
                let listed = |g: u16| asked == 0 || wanted.chunks(2).any(|w| u16::from_le_bytes([w[0], w[1]]) == g);
                let mut count = 0;
                for g in cx.groups().filter(|g| listed(*g)) {
                    rsp.u16(g);
                    count += 1;
                }
                rsp.set(count_at, count);
                c.unicast || asked == 0 || count != 0
            }
            REMOVE_GROUP => {
                let group = r.u16()?;
                let status = cx.group_status(group);
                if status == Status::SUCCESS {
                    cx.group_remove(group);
                }
                rsp.u8(status.0);
                rsp.u16(group);
                c.unicast
            }
            REMOVE_ALL_GROUPS => {
                cx.groups_clear();
                false
            }
            ADD_GROUP_IF_IDENTIFYING => {
                let group = r.u16()?;
                rsp.clear();
                return Some(match cx.identifying(ENDPOINT) {
                    true => cx.group_add(group),
                    false => Status::SUCCESS,
                });
            }
            _ => {
                rsp.clear();
                return Some(Status::UNSUP_COMMAND);
            }
        };
        if !answered {
            rsp.clear();
        }
        Some(Status::SUCCESS)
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
            (_, CLUSTER_REVISION) => out.u16(Self::revision(at.cluster)),
            (ON_OFF, ATTR_ON_OFF) => out.u8(self.on as u8),
            (ON_OFF, _) => out.u8(self.start_up),
            (GROUPS, _) => out.u8(0),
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
            (GROUPS, false) => &[ADD_GROUP, VIEW_GROUP, GET_GROUP_MEMBERSHIP, REMOVE_GROUP, REMOVE_ALL_GROUPS, ADD_GROUP_IF_IDENTIFYING],
            (GROUPS, true) => &[ADD_GROUP, VIEW_GROUP, GET_GROUP_MEMBERSHIP, REMOVE_GROUP],
            _ => &[],
        }
    }

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, rsp: &mut Long) -> Option<Status> {
        match (c.to_client, c.cluster) {
            (false, ON_OFF) => Some(self.on_off(cx, c.id)),
            (false, GROUPS) => Self::groups(cx, c, rsp),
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
