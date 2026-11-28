use zigbee::hal::{Hal, Wake};
use zigbee::stack::basic::{self, BasicInfo, PowerSource};
use zigbee::stack::client::{self, Command, Direction};
use zigbee::stack::identify;
use zigbee::stack::power_config::{self as pc, size, Battery, BatteryProfile};
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Dest, Endpoint, Event, Handle, NodeInfo, Outcome, PollRate, PowerDescriptor, SendError, SendOptions, Status, ZclCommand, OTA_OUT_CLUSTERS};
use zigbee::util::Long;

pub const EP: u8 = 1;
pub const PROFILE_HA: u16 = 0x0104;
pub const DIMMER_SWITCH: u16 = 0x0104;
pub const IMAGE_TYPE: u16 = 0x0403;
pub const BASIC: u16 = basic::CLUSTER;
pub const IDENTIFY: u16 = identify::CLUSTER;
pub const POWER: u16 = pc::CLUSTER;
pub const ON_OFF: u16 = client::ON_OFF;
pub const LEVEL: u16 = client::LEVEL;
pub const IN_CLUSTERS: [u16; 3] = [BASIC, IDENTIFY, POWER];
const OUT_WITH_OTA: [u16; 3] = [ON_OFF, LEVEL, 0x0019];
pub const OUT_CLUSTERS: &[u16] = if OTA_OUT_CLUSTERS.is_empty() { OUT_WITH_OTA.split_at(2).0 } else { &OUT_WITH_OTA };

pub const PRESS: u8 = 1;
pub const HOLD: u8 = 2;
pub const RELEASE: u8 = 3;
pub const MOVE_RATE: u8 = 64;
pub const HOUR_MS: u32 = 3_600_000;
pub const POLLS: PollRate = PollRate { long_ms: 24 * HOUR_MS, short_ms: 500 };
pub const BATTERY: BatteryProfile = BatteryProfile { size: size::CR2, quantity: 1, rated_100mv: 30, empty_mv: 2_200, full_mv: 3_000 };

const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: PROFILE_HA, device_id: DIMMER_SWITCH, device_version: 0, in_clusters: &IN_CLUSTERS, out_clusters: OUT_CLUSTERS }];

const fn basic_info(node: &NodeInfo) -> BasicInfo {
    BasicInfo { power_source: PowerSource::Battery, ..BasicInfo::new(node) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    Refused(SendError),
    Sent(Outcome),
    Answered(Status),
    Unanswered,
}

#[doc = include_str!("../docs/switch.md")]
pub struct Switch {
    pub battery: Battery,
    pub await_ms: u16,
    pub down: bool,
    pub handle: Option<Handle>,
    pub told: Option<Told>,
    pub presses: u32,
}

impl Switch {
    pub const fn new() -> Switch {
        Switch { battery: Battery::new(EP, BATTERY), await_ms: 0, down: true, handle: None, told: None, presses: 0 }
    }

    pub const fn waiting(await_ms: u16) -> Switch {
        Switch { await_ms, ..Switch::new() }
    }

    fn send<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: Command) {
        let options = SendOptions { disable_default_response: self.await_ms == 0, await_ms: self.await_ms, ..SendOptions::default() };
        match cx.send(EP, Dest::Bindings, c.cluster, c.id, c.payload(), options) {
            Ok(handle) => (self.handle, self.told) = (Some(handle), None),
            Err(e) => (self.handle, self.told) = (None, Some(Told::Refused(e))),
        }
    }

    pub fn pressed<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.presses += 1;
        self.send(cx, client::toggle());
    }

    pub fn held<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let direction = if self.down { Direction::Down } else { Direction::Up };
        self.down = !self.down;
        self.send(cx, client::move_level(direction, MOVE_RATE, true));
    }

    pub fn released<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.send(cx, client::stop_level(true));
    }

    fn tell(&mut self, handle: Handle, told: Told) {
        if self.handle == Some(handle) {
            self.told = Some(told);
        }
    }
}

impl Default for Switch {
    fn default() -> Switch {
        Switch::new()
    }
}

impl Application for Switch {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        match (ep, cluster, mfr) {
            (EP, BASIC, None) => basic::attributes(each),
            (EP, POWER, None) => pc::attributes(each),
            _ => {}
        }
    }

    fn read<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        let _ = match at.cluster {
            BASIC => basic::read(&basic_info(cx.node()), at.id, out),
            _ => self.battery.read(at.id, out),
        };
    }

    fn check(&self, at: Attr, value: &[u8]) -> Status {
        match at.cluster {
            POWER => self.battery.check(at.id, value),
            _ => Status::READ_ONLY,
        }
    }

    fn write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, value: &[u8]) {
        self.battery.write(cx, at.id, value);
    }

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, _joined: bool) {
        cx.set_poll(POLLS);
    }

    fn event<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, event: Event<'_>) {
        match event {
            Event::Sent { handle, outcome } => self.tell(handle, Told::Sent(outcome)),
            Event::DefaultResponse { handle, status, .. } => self.tell(handle, Told::Answered(status)),
            Event::Unanswered { handle } => self.tell(handle, Told::Unanswered),
            _ => {}
        }
    }

    fn woke<H: Hal>(&mut self, cx: &mut Cx<'_, H>, why: Wake) {
        match why {
            Wake::Input(PRESS) => self.pressed(cx),
            Wake::Input(HOLD) => self.held(cx),
            Wake::Input(RELEASE) => self.released(cx),
            _ => {}
        }
    }

    fn basic(&self, node: &NodeInfo) -> Option<BasicInfo> {
        Some(basic_info(node))
    }

    fn power_descriptor(&self, _node: &NodeInfo) -> PowerDescriptor {
        PowerDescriptor::battery(PowerDescriptor::DISPOSABLE, self.battery.percentage_x2())
    }
}
