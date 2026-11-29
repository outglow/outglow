use crate::application::Rig;
use crate::sim::*;
use zigbee::hal::Hal;
use zigbee::stack::basic::{self, BasicInfo, PowerSource};
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, Status, ZclCommand};
use zigbee::util::Long;

const EP: u8 = 5;
const BASIC: u16 = 0x0000;
const ON_OFF: u16 = 0x0006;
const ENDPOINTS: [Endpoint; 2] = [
    Endpoint { id: EP, profile: 0x0104, device_id: 0x0402, device_version: 1, in_clusters: &[BASIC], out_clusters: &[] },
    Endpoint { id: 6, profile: 0x0104, device_id: 0x0402, device_version: 1, in_clusters: &[ON_OFF], out_clusters: &[BASIC] },
];

struct Sensor {
    power_source: PowerSource,
    backup_battery: bool,
    resets: u32,
    commands: Vec<(u16, u8)>,
    holds: bool,
    busy: bool,
}

impl Sensor {
    fn on(power_source: PowerSource, backup_battery: bool) -> Sensor {
        Sensor { power_source, backup_battery, resets: 0, commands: vec![], holds: false, busy: false }
    }
}

impl Application for Sensor {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, _mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if (ep, cluster) == (EP, BASIC) {
            basic::attributes(each);
        }
    }

    fn read<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        let info = self.basic(cx.node()).unwrap();
        assert_eq!(basic::read(&info, at.id, out), Status::SUCCESS);
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        self.commands.push((c.cluster, c.id));
        Some(Status::SUCCESS)
    }

    fn manufacturer(&self, ep: u8, cluster: u16, code: u16) -> bool {
        (ep, cluster, code) == (EP, BASIC, 0x1234)
    }

    fn basic(&self, node: &zigbee::stack::NodeInfo) -> Option<BasicInfo> {
        Some(BasicInfo { power_source: self.power_source, backup_battery: self.backup_battery, date_code: "20261127", device_type: 0xE3, ..BasicInfo::new(node) })
    }

    fn reset_to_defaults<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        self.resets += 1;
        if self.holds {
            cx.hold_reply();
        }
    }

    fn settled(&self) -> bool {
        !self.busy
    }
}

fn table_3_8(source: PowerSource) -> u8 {
    match source {
        PowerSource::Unknown => 0x00,
        PowerSource::Mains => 0x01,
        PowerSource::MainsThreePhase => 0x02,
        PowerSource::Battery => 0x03,
        PowerSource::Dc => 0x04,
        PowerSource::EmergencyConstant => 0x05,
        PowerSource::EmergencyTransfer => 0x06,
    }
}

fn read_one(rig: &mut Rig<Sensor>, id: u16) -> Vec<u8> {
    let answers = rig.asked(EP, BASIC, 0x00, 0x00, &id.to_le_bytes());
    assert_eq!(answers.len(), 1, "{id:#06x}");
    answers[0].1.clone()
}

#[test]
fn a_battery_device_reads_as_battery_powered() {
    let mut rig = Rig::joined(Sensor::on(PowerSource::Battery, false));
    assert_eq!(read_one(&mut rig, 0x0007), [0x18, 0x01, 0x07, 0x00, 0x00, 0x30, 0x03]);
    assert_eq!(rig.stack.basic().map(|b| b.power_source), Some(PowerSource::Battery), "the core sees the same source");
    let mut seen = Vec::new();
    for source in PowerSource::ALL {
        for backup in [false, true] {
            rig.stack.app_mut().power_source = source;
            rig.stack.app_mut().backup_battery = backup;
            let value = table_3_8(source) | if backup { 0x80 } else { 0 };
            assert_eq!(read_one(&mut rig, 0x0007), [0x18, 0x01, 0x07, 0x00, 0x00, 0x30, value], "{source:?}, backup battery {backup}");
            assert_eq!(rig.stack.basic().unwrap().power_source_value(), value);
            seen.push(value);
        }
    }
    seen.sort();
    seen.dedup();
    assert_eq!(seen, [0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x80, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86], "every value of Table 3-8 once");
}

#[test]
fn the_other_attributes_come_from_the_node_and_the_application() {
    let mut rig = Rig::joined(Sensor::on(PowerSource::Battery, false));
    let node = IDENTITY;
    let string = |s: &str| [&[0x42, s.len() as u8][..], s.as_bytes()].concat();
    for (id, value) in [
        (0x0000, vec![0x20, 8]),
        (0x0001, vec![0x20, node.app_version]),
        (0x0002, vec![0x20, 2]),
        (0x0003, vec![0x20, node.hw_version]),
        (0x0004, string(node.manufacturer)),
        (0x0005, string(node.model)),
        (0x0006, string("20261127")),
        (0x0008, vec![0x30, 0xFF]),
        (0x0009, vec![0x30, 0xE3]),
        (0x000A, vec![0x41, 0]),
        (0x000B, vec![0x42, 0]),
        (0x0012, vec![0x10, 1]),
        (0x4000, string(node.sw_build)),
        (0xFFFD, vec![0x21, 3, 0]),
    ] {
        let rsp = read_one(&mut rig, id);
        assert_eq!(rsp[2..], [&id.to_le_bytes()[..], &[0], &value].concat()[..], "{id:#06x}");
    }
    let mut out = Long::new();
    assert_eq!(basic::read(&BasicInfo::new(&node), 0x0010, &mut out), Status::UNSUPPORTED_ATTRIBUTE);
    assert!(out.is_empty(), "nothing for an attribute it does not have");
}

#[test]
fn the_defaults_of_a_basic_info_are_those_of_the_library() {
    let node = IDENTITY;
    let info = BasicInfo::new(&node);
    assert_eq!((info.manufacturer, info.model, info.sw_build, info.app_version, info.hw_version), (node.manufacturer, node.model, node.sw_build, node.app_version, node.hw_version));
    assert_eq!((info.date_code, info.power_source, info.backup_battery, info.device_class, info.device_type), ("", PowerSource::Unknown, false, 0xFF, 0xFF));
}

#[test]
fn discover_attributes_lists_exactly_the_basic_attributes_the_device_has() {
    let mut rig = Rig::joined(Sensor::on(PowerSource::Battery, false));
    let answers = rig.asked(EP, BASIC, 0x00, 0x0C, &[0x00, 0x00, 40]);
    let mut listed = vec![0x18, 0x0D, 0x01];
    for (id, ty) in basic::ATTRIBUTES {
        listed.extend_from_slice(&id.to_le_bytes());
        listed.push(ty);
    }
    assert_eq!(answers, [(EP, listed)]);
    let ids: Vec<u16> = basic::ATTRIBUTES.iter().map(|a| a.0).collect();
    assert_eq!(ids, [0x0000, 0x0001, 0x0002, 0x0003, 0x0004, 0x0005, 0x0006, 0x0007, 0x0008, 0x0009, 0x000A, 0x000B, 0x0012, 0x4000, 0xFFFD]);
    assert_eq!(rig.asked(EP, BASIC, 0x00, 0x02, &[0x07, 0x00, 0x30, 0x01]), [(EP, vec![0x18, 0x04, 0x88, 0x07, 0x00])], "read-only");
}

#[test]
fn reset_to_factory_defaults_reaches_the_application_once() {
    let mut rig = Rig::joined(Sensor::on(PowerSource::Battery, false));
    assert_eq!(rig.asked(EP, BASIC, 0x01, 0x00, &[]), [(EP, vec![0x18, 0x0B, 0x00, 0x00])]);
    assert_eq!((rig.stack.app().resets, rig.stack.app().commands.clone()), (1, vec![]), "the hook, not command");
    assert_eq!(rig.asked(EP, BASIC, 0x11, 0x00, &[]), []);
    assert_eq!(rig.stack.app().resets, 2);
    assert_eq!(rig.asked(EP, BASIC, 0x01, 0x01, &[]), [(EP, vec![0x18, 0x0B, 0x01, 0x00])], "another command of Basic is the application's");
    let seq = rig.send(EP, BASIC, &[0x05, 0x34, 0x12], 0x00, &[]);
    rig.run(100);
    assert_eq!(rig.answers(BASIC, 3, seq), [(EP, vec![0x1C, 0x34, 0x12, seq, 0x0B, 0x00, 0x00])], "under a manufacturer code it is not the reset");
    assert_eq!(rig.asked(6, BASIC, 0x01, 0x00, &[]), [(6, vec![0x18, 0x0B, 0x00, 0xC3])], "an endpoint without Basic");
    assert_eq!(rig.asked(6, BASIC, 0x09, 0x00, &[]), [(6, vec![0x10, 0x0B, 0x00, 0x00])], "nor is a command of a server to the client of Basic");
    assert_eq!((rig.stack.app().resets, rig.stack.app().commands.clone()), (2, vec![(BASIC, 0x01), (BASIC, 0x00), (BASIC, 0x00)]));
}

#[test]
fn the_answer_to_reset_to_factory_defaults_waits_while_the_application_holds_it() {
    let mut rig = Rig::joined(Sensor { holds: true, busy: true, ..Sensor::on(PowerSource::Battery, false) });
    let seq = rig.send(EP, BASIC, &[0x01], 0x00, &[]);
    rig.run(500);
    assert_eq!((rig.stack.app().resets, rig.stack.app().busy), (1, true));
    assert_eq!(rig.answers(BASIC, 1, seq), [], "held while the application has not settled (Cx::hold_reply)");
    rig.stack.app_mut().busy = false;
    rig.run(100);
    assert_eq!(rig.answers(BASIC, 1, seq), [(EP, vec![0x18, seq, 0x0B, 0x00, 0x00])], "the Default Response once it has (ZCL8 3.2.2.3.1, 2.5.12)");
}

#[test]
fn reset_to_factory_defaults_brings_back_the_default_reports_of_any_application() {
    let mut rig = Rig::joined(Sensor::on(PowerSource::Battery, false));
    rig.stack.with_app(|_, cx| cx.tables_changed());
    rig.run(10);
    let before = rig.tables();
    rig.net.air.borrow_mut().ports[rig.port].nv.remove(&(zigbee::hal::NvItem::Tables as u8));
    assert_eq!(rig.asked(EP, BASIC, 0x01, 0x00, &[]), [(EP, vec![0x18, 0x0B, 0x00, 0x00])]);
    assert_eq!(rig.tables(), before, "the Tables record is stored again");
}
