use zigbee::hal::Hal;
use zigbee::mac::Role;
use zigbee::stack::basic::{self, BasicInfo};
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, NodeInfo, Status, ZclCommand};
use zigbee::util::Long;

use super::Model;

pub const ENDPOINT: u8 = 1;
pub const PROFILE_HA: u16 = 0x0104;
pub const ON_OFF: u16 = 0x0006;
pub const DEVICE_ON_OFF_OUTPUT: u16 = 0x0002;

pub const DIAGNOSTICS: u16 = 0x0B05;

static WITH_DIAGNOSTICS: [u16; 4] = [basic::CLUSTER, 0x0003, ON_OFF, DIAGNOSTICS];
static IN_CLUSTERS: &[u16] = if zigbee::stack::DIAGNOSTICS_SERVED { &WITH_DIAGNOSTICS } else { WITH_DIAGNOSTICS.split_at(3).0 };

pub const NODE: NodeInfo = NodeInfo {
    manufacturer: "AwoX",
    model: "ESMLFzm_w6_Dimm",
    sw_build: "test",
    manufacturer_code: 0x1141,
    app_version: 1,
    hw_version: 1,
    image_type: 0x0390,
    file_version: 0x0001_0000,
    touchlink_master_key: None,
    install_code: None,
    role: match Role::ROUTER {
        Some(router) => router,
        None => Role::EndDevice { rx_on_when_idle: true },
    },
    mains_powered: true,
};

#[doc = include_str!("../docs/plain-app.md")]
#[derive(Debug, Default)]
pub struct PlainApp {
    pub on: bool,
    pub commands: Vec<(u16, u8, Vec<u8>)>,
}

impl Application for PlainApp {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        (index == 0).then_some(Endpoint {
            id: ENDPOINT,
            profile: PROFILE_HA,
            device_id: DEVICE_ON_OFF_OUTPUT,
            device_version: 1,
            in_clusters: IN_CLUSTERS,
            out_clusters: zigbee::stack::OTA_OUT_CLUSTERS,
        })
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        match (ep, cluster, mfr) {
            (ENDPOINT, basic::CLUSTER, None) => basic::attributes(each),
            (ENDPOINT, ON_OFF, None) => each(0x0000, AttrInfo { ty: 0x10, writable: false, reportable: true }),
            _ => {}
        }
    }

    fn read<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        match at.cluster {
            basic::CLUSTER => {
                basic::read(&BasicInfo::new(cx.node()), at.id, out);
            }
            _ => out.u8(self.on as u8),
        }
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        self.commands.push((c.cluster, c.id, c.payload.to_vec()));
        match (c.ep, c.cluster, c.id) {
            (ENDPOINT, ON_OFF, 0x00..=0x02) => {
                self.on = [false, true, !self.on][c.id as usize];
                Some(Status::SUCCESS)
            }
            _ => Some(Status::UNSUP_COMMAND),
        }
    }

    fn basic(&self, node: &NodeInfo) -> Option<BasicInfo> {
        Some(BasicInfo::new(node))
    }
}

#[doc = include_str!("../docs/plain.md")]
#[derive(Debug, Default)]
pub struct Plain;

impl Model for Plain {
    type App = PlainApp;
    type Identity = NodeInfo;

    const IDENTITY: NodeInfo = NODE;

    fn node(identity: &NodeInfo) -> NodeInfo {
        *identity
    }

    fn app(_now: u32, _identity: &NodeInfo) -> PlainApp {
        PlainApp::default()
    }

    fn as_end_device(identity: NodeInfo, role: Role, mains_powered: bool) -> NodeInfo {
        NodeInfo { role, mains_powered, ..identity }
    }

    fn new() -> Plain {
        Plain
    }
}

pub type Net = super::Net<Plain>;
