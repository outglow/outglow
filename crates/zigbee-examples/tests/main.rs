use memcap as _;

#[cfg(any(feature = "thermometer", feature = "switch"))]
#[path = "../../zigbee-light/tests/sim.rs"]
mod sim;

mod binding;
#[cfg(feature = "thermometer")]
mod climate;
mod control;
#[cfg(any(feature = "thermometer", feature = "switch"))]
mod home;
mod join;
mod memory;
mod nv;
mod ota;
mod reset;
#[cfg(feature = "switch")]
mod switch;

use zigbee::mac::Role;
use zigbee::stack::{NodeInfo, State};
use zigbee_examples::plug::{ELECTRICAL_MEASUREMENT, ENDPOINT};
use zigbee_examples::{Plug, Reading};
use zigbee_sim::{Model, COORD_EXT};

pub const NODE: NodeInfo = NodeInfo {
    manufacturer: "Outglow",
    model: "example-plug",
    sw_build: "test",
    manufacturer_code: 0x1141,
    app_version: 1,
    hw_version: 1,
    image_type: 0x0400,
    file_version: 0x0001_0000,
    touchlink_master_key: None,
    install_code: None,
    role: Role::Router,
    mains_powered: true,
};

pub const KETTLE: Reading = Reading { volts: 230, milliamps: 8_700, deciwatts: 20_000 };

pub struct PlugModel;

impl Model for PlugModel {
    type App = Plug;
    type Identity = NodeInfo;

    const IDENTITY: NodeInfo = NODE;

    fn node(identity: &NodeInfo) -> NodeInfo {
        *identity
    }

    fn app(_now: u32, _identity: &NodeInfo) -> Plug {
        Plug::new()
    }

    fn as_end_device(identity: NodeInfo, role: Role, mains_powered: bool) -> NodeInfo {
        NodeInfo { role, mains_powered, ..identity }
    }

    fn new() -> PlugModel {
        PlugModel
    }
}

pub type Net = zigbee_sim::Net<PlugModel>;

pub const ZCL_GLOBAL: u8 = 0x00;
pub const ZCL_SPECIFIC: u8 = 0x01;
pub const READ_ATTRIBUTES: u8 = 0x00;
pub const READ_ATTRIBUTES_RSP: u8 = 0x01;
pub const WRITE_ATTRIBUTES: u8 = 0x02;
pub const WRITE_ATTRIBUTES_RSP: u8 = 0x04;
pub const REPORT_ATTRIBUTES: u8 = 0x0A;
pub const DEFAULT_RSP: u8 = 0x0B;
pub const BIND_REQ: u16 = 0x0021;
pub const UNBIND_REQ: u16 = 0x0022;

pub fn joined() -> (Net, usize, u16) {
    let mut net = Net::new();
    let n = net.join_node();
    net.run(5_000);
    let short = net.nodes[n].short();
    (net, n, short)
}

pub fn measure(net: &mut Net, n: usize, reading: Reading) {
    net.nodes[n].stack.with_app(|plug, cx| plug.measured(cx, reading));
}

pub fn ext(net: &Net, n: usize) -> u64 {
    net.air.borrow().ports[net.nodes[n].id].ext
}

pub fn up(net: &Net, n: usize) -> bool {
    net.nodes[n].stack.state() == State::Up
}

pub fn zdo(net: &mut Net, short: u16, cluster: u16, payload: &[u8]) -> Vec<u8> {
    net.coord.zdo_rx.clear();
    let seq = net.coord.zdo(short, cluster, payload);
    net.run(300);
    let rsp = net.coord.last_zdo(short, cluster | 0x8000).expect("a ZDO answer");
    assert_eq!(rsp[0], seq);
    rsp[1..].to_vec()
}

pub fn ask(net: &mut Net, short: u16, cluster: u16, fc: u8, cmd: u8, payload: &[u8]) -> Vec<u8> {
    net.coord.zcl_rx.clear();
    let seq = net.coord.zcl(short, cluster, fc, cmd, payload);
    net.run(200);
    let rsp = net.coord.zcl_rx.iter().find(|(s, c, f)| *s == short && *c == cluster && f.get(1) == Some(&seq) && f[2] != REPORT_ATTRIBUTES).map(|e| e.2.clone()).expect("an answer");
    [&rsp[..1], &rsp[2..]].concat()
}

pub fn read(net: &mut Net, short: u16, cluster: u16, ids: &[u16]) -> Vec<u8> {
    let p: Vec<u8> = ids.iter().flat_map(|id| id.to_le_bytes()).collect();
    let rsp = ask(net, short, cluster, ZCL_GLOBAL, READ_ATTRIBUTES, &p);
    assert_eq!(rsp[..2], [0x18, READ_ATTRIBUTES_RSP]);
    rsp[2..].to_vec()
}

pub fn bind_payload(plug: u64, cluster: u16) -> Vec<u8> {
    let mut p = plug.to_le_bytes().to_vec();
    p.push(ENDPOINT);
    p.extend_from_slice(&cluster.to_le_bytes());
    p.push(3);
    p.extend_from_slice(&COORD_EXT.to_le_bytes());
    p.push(1);
    p
}

pub fn bind(net: &mut Net, n: usize, cluster: u16) -> u8 {
    let (short, plug) = (net.nodes[n].short(), ext(net, n));
    zdo(net, short, BIND_REQ, &bind_payload(plug, cluster))[0]
}

pub fn reports(net: &Net, short: u16, cluster: u16, since: usize) -> Vec<Vec<u8>> {
    net.coord.zcl_rx[since..].iter().filter(|(s, c, f)| *s == short && *c == cluster && f.get(2) == Some(&REPORT_ATTRIBUTES)).map(|e| e.2[3..].to_vec()).collect()
}

pub fn power_reports(net: &Net, short: u16, since: usize) -> Vec<Vec<u8>> {
    reports(net, short, ELECTRICAL_MEASUREMENT, since)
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

#[test]
fn the_plug_is_a_few_octets_next_to_the_core() {
    use zigbee::stack::Stack;
    use zigbee_sim::SimHal;
    let (plug, stack) = (std::mem::size_of::<Plug>(), std::mem::size_of::<Stack<SimHal, Plug>>());
    assert!(plug <= 12, "the plug's state is {plug} octets");
    assert!(stack <= std::mem::size_of::<Stack<SimHal, zigbee_sim::plain::PlainApp>>(), "{stack} octets");
}
