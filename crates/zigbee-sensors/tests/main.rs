#![forbid(unsafe_code)]

mod humidity;
#[cfg(all(feature = "ias-zone", feature = "sleepy"))]
mod ias_zone;
mod illuminance;
mod occupancy;
mod temperature;

use zigbee::hal::Hal;
use zigbee::stack::basic::{self, BasicInfo};
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, ReportDefault, Status, ZclCommand};
use zigbee::util::Long;
use zigbee_sensors::occupancy::Kind;
use zigbee_sensors::{Humidity, Illuminance, Occupancy, Temperature};
use zigbee_sim::plain::Plain;

pub const EP: u8 = 1;
pub const TEMPERATURE: u16 = Temperature::CLUSTER;
pub const HUMIDITY: u16 = Humidity::CLUSTER;
pub const ILLUMINANCE: u16 = Illuminance::CLUSTER;
pub const OCCUPANCY: u16 = Occupancy::CLUSTER;
const ENDPOINTS: [Endpoint; 1] =
    [Endpoint { id: EP, profile: 0x0104, device_id: 0x0302, device_version: 0, in_clusters: &[basic::CLUSTER, ILLUMINANCE, TEMPERATURE, HUMIDITY, OCCUPANCY], out_clusters: &[] }];

pub struct Sensors {
    pub temperature: Temperature,
    pub humidity: Humidity,
    pub illuminance: Illuminance,
    pub occupancy: Occupancy,
    pub defaults: &'static [ReportDefault],
}

impl Sensors {
    pub fn new(defaults: &'static [ReportDefault]) -> Sensors {
        Sensors {
            temperature: Temperature::new(EP, -4000, 8500),
            humidity: Humidity::new(EP, 0, 10_000),
            illuminance: Illuminance::new(EP, 1, 50_001),
            occupancy: Occupancy::new(EP, Kind::Pir),
            defaults,
        }
    }
}

impl Application for Sensors {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        match (ep, cluster, mfr) {
            (EP, basic::CLUSTER, None) => basic::attributes(each),
            (EP, TEMPERATURE, None) => self.temperature.attributes(each),
            (EP, HUMIDITY, None) => self.humidity.attributes(each),
            (EP, ILLUMINANCE, None) => self.illuminance.attributes(each),
            (EP, OCCUPANCY, None) => self.occupancy.attributes(each),
            _ => {}
        }
    }

    fn read<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        let status = match at.cluster {
            TEMPERATURE => self.temperature.read(at.id, out),
            HUMIDITY => self.humidity.read(at.id, out),
            ILLUMINANCE => self.illuminance.read(at.id, out),
            OCCUPANCY => self.occupancy.read(at.id, out),
            _ => basic::read(&BasicInfo::new(cx.node()), at.id, out),
        };
        assert_eq!(status, Status::SUCCESS, "{at:?}");
    }

    fn check(&self, at: Attr, value: &[u8]) -> Status {
        match at.cluster {
            OCCUPANCY => self.occupancy.check(at.id, value),
            _ => Status::READ_ONLY,
        }
    }

    fn write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, value: &[u8]) {
        if at.cluster == OCCUPANCY {
            self.occupancy.write(cx, at.id, value);
        }
    }

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }

    fn tick<H: Hal>(&mut self, cx: &mut Cx<'_, H>, now: u32) {
        self.occupancy.tick(cx, now);
    }

    fn next_deadline(&self, _now: u32, _joined: bool) -> Option<u32> {
        self.occupancy.next_deadline()
    }

    fn announces(&self, at: Attr) -> bool {
        self.temperature.announces(at) || self.humidity.announces(at) || self.illuminance.announces(at) || self.occupancy.announces(at)
    }

    fn spreads_reports(&self) -> bool {
        false
    }

    fn default_reports(&self) -> &'static [ReportDefault] {
        self.defaults
    }

    fn basic(&self, node: &zigbee::stack::NodeInfo) -> Option<BasicInfo> {
        Some(BasicInfo::new(node))
    }
}

pub type Rig = zigbee_sim::rig::Rig<Plain, Sensors>;

pub fn joined(defaults: &'static [ReportDefault]) -> Rig {
    Rig::joined(Sensors::new(defaults))
}

pub fn read(rig: &mut Rig, cluster: u16, id: u16) -> Vec<u8> {
    let answers = rig.asked(EP, cluster, 0x00, 0x00, &id.to_le_bytes());
    assert_eq!(answers.len(), 1, "{cluster:#06x}/{id:#06x}");
    let f = &answers[0].1;
    assert_eq!(f[..5], [0x18, 0x01, id as u8, (id >> 8) as u8, 0x00], "{cluster:#06x}/{id:#06x}");
    f[6..].to_vec()
}

pub fn discover(rig: &mut Rig, cluster: u16) -> Vec<(u16, u8)> {
    let answers = rig.asked(EP, cluster, 0x00, 0x0C, &[0x00, 0x00, 40]);
    assert_eq!(answers.len(), 1);
    let f = &answers[0].1;
    assert_eq!(f[..3], [0x18, 0x0D, 0x01], "the whole list in one response");
    f[3..].chunks(3).map(|c| (u16::from_le_bytes([c[0], c[1]]), c[2])).collect()
}

pub fn write(rig: &mut Rig, cluster: u16, id: u16, ty: u8, value: &[u8]) -> Vec<u8> {
    let p = [&id.to_le_bytes()[..], &[ty], value].concat();
    let answers = rig.asked(EP, cluster, 0x00, 0x02, &p);
    assert_eq!(answers.len(), 1);
    answers[0].1[2..].to_vec()
}

pub fn configure(rig: &mut Rig, cluster: u16, id: u16, ty: u8, min_s: u16, max_s: u16, change: &[u8]) {
    let p = [&[0x00][..], &id.to_le_bytes(), &[ty], &min_s.to_le_bytes(), &max_s.to_le_bytes(), change].concat();
    let answers = rig.asked(EP, cluster, 0x00, 0x06, &p);
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].1[2..], [0x00], "configured");
}

pub fn reported(rig: &Rig, cluster: u16) -> Vec<Vec<u8>> {
    rig.reports_of(cluster).into_iter().map(|(_, f)| f).collect()
}

pub fn bound(defaults: &'static [ReportDefault], cluster: u16) -> Rig {
    let mut rig = joined(defaults);
    assert_eq!(rig.bind_to(EP, cluster), 0x00);
    rig
}

pub fn default_report_starts_on_the_binding_alone(defaults: &'static [ReportDefault], cluster: u16, set: impl Fn(&mut Sensors, &mut Cx<'_, zigbee_sim::SimHal>, bool)) {
    let mut rig = joined(defaults);
    rig.stack.with_app(|app, cx| set(app, cx, false));
    rig.run(12_000);
    assert!(reported(&rig, cluster).is_empty(), "nothing is reported before a binding");
    assert_eq!(rig.bind_to(EP, cluster), 0x00);
    rig.run(12_000);
    rig.stack.with_app(|app, cx| set(app, cx, true));
    rig.run(1_000);
    assert_eq!(reported(&rig, cluster).len(), 1, "the default report of {cluster:#06x} after the binding alone, without Configure Reporting");
}

pub fn read_only(rig: &mut Rig, cluster: u16, ids: &[(u16, u8)]) {
    for &(id, ty) in ids {
        let value = vec![0u8; if ty == 0x18 || ty == 0x30 { 1 } else { 2 }];
        assert_eq!(write(rig, cluster, id, ty, &value), [0x88, id as u8, (id >> 8) as u8], "{cluster:#06x}/{id:#06x} is read-only");
    }
}

#[test]
fn every_file_of_tests_is_a_module_of_this_binary() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let main = std::fs::read_to_string(dir.join("main.rs")).unwrap();
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.unwrap().file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".rs").map(str::to_string))
        .filter(|n| n != "main")
        .collect();
    files.sort();
    let missing: Vec<&String> = files.iter().filter(|n| !main.lines().any(|l| l == format!("mod {n};"))).collect();
    assert!(missing.is_empty(), "tests/main.rs does not declare {missing:?}: autotests is off, so they would not be built");
}
