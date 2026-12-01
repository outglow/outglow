use crate::sim::*;
use zigbee::hal::Hal;
use zigbee::mac::{self, Role};
use zigbee::nwk;
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, NodeInfo, PollRate, PowerDescriptor, Stack, State, Status, ZclCommand};
use zigbee::util::Long;

const EXT: u64 = 0x00124B00_0000_ED12;
const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };
const AWAKE: Role = Role::EndDevice { rx_on_when_idle: true };
const POLLS: PollRate = PollRate { long_ms: 1_000, short_ms: 250 };
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: 1, profile: 0x0104, device_id: 0x0302, device_version: 0, in_clusters: &[0x0000, 0x0402], out_clusters: &[] }];
const NWK_ADDR_REQ: u16 = 0x0000;
const IEEE_ADDR_REQ: u16 = 0x0001;
const NODE_DESC_REQ: u16 = 0x0002;
const POWER_DESC_REQ: u16 = 0x0003;
const DEVICE_ANNCE: u16 = 0x0013;
const PARENT_ANNCE: u16 = 0x001F;
const BIND_REQ: u16 = 0x0021;
const UNBIND_REQ: u16 = 0x0022;
const MGMT_RTG_REQ: u16 = 0x0032;
const MGMT_BIND_REQ: u16 = 0x0033;
const MGMT_LEAVE_REQ: u16 = 0x0034;
const MGMT_PERMIT_JOINING_REQ: u16 = 0x0036;
const MGMT_NWK_UPDATE_REQ: u16 = 0x0038;
const INVALID_REQUEST: u8 = 0x80;
const NOT_SUPPORTED: u8 = 0x84;
const UNKNOWN_DEVICE: u8 = 0xC8;

struct Device {
    source: u8,
    percentage_x2: u8,
}

impl Application for Device {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, _ep: u8, _cluster: u16, _mfr: Option<u16>, _each: &mut dyn FnMut(u16, AttrInfo)) {}

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _out: &mut Long) {}

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }

    fn restore<H: Hal>(&mut self, cx: &mut Cx<'_, H>, _joined: bool) {
        cx.set_poll(POLLS);
    }

    fn power_descriptor(&self, node: &NodeInfo) -> PowerDescriptor {
        match node.mains_powered {
            true => PowerDescriptor::of(node),
            false => PowerDescriptor::battery(self.source, self.percentage_x2),
        }
    }
}

struct Rig {
    net: Net,
    port: usize,
    stack: Stack<SimHal, Device>,
}

impl Rig {
    fn joined(role: Role, mains_powered: bool) -> Rig {
        let mut net = Net::new();
        net.coord.holds_for_sleepy = cfg!(feature = "sleepy");
        let port = net.air.borrow_mut().add_port(EXT);
        let hal = SimHal { air: net.air.clone(), id: port, bx: Box::new(zigbee::BlackBox::EMPTY) };
        let node = NodeInfo { role, mains_powered, ..IDENTITY };
        let stack = Stack::with(hal, node, |_| Device { source: PowerDescriptor::DISPOSABLE, percentage_x2: 0xFF });
        let mut rig = Rig { net, port, stack };
        for _ in 0..30_000 {
            rig.run(1);
            if rig.stack.state() == State::Up && rig.net.coord.devices.iter().any(|d| d.ext == EXT && d.announced && d.verified) {
                rig.run(5_000);
                return rig;
            }
        }
        panic!("the end device did not join");
    }

    fn run(&mut self, ms: u32) {
        for _ in 0..ms {
            self.net.run(1);
            self.stack.step();
        }
    }

    fn short(&self) -> u16 {
        self.stack.short_address()
    }

    fn ask(&mut self, dst: u16, cluster: u16, payload: &[u8]) -> Option<Vec<u8>> {
        let short = self.short();
        self.net.coord.zdo_rx.clear();
        let seq = self.net.coord.zdo(dst, cluster, payload);
        for _ in 0..3_000 {
            self.run(1);
            if self.net.coord.last_zdo(short, cluster | 0x8000).is_some() {
                break;
            }
        }
        self.run(10);
        let rsp = self.net.coord.last_zdo(short, cluster | 0x8000)?;
        assert_eq!(rsp[0], seq, "the response carries the request's sequence number");
        Some(rsp[1..].to_vec())
    }

    fn ext_payload(&self, extra: &[u8]) -> Vec<u8> {
        [&EXT.to_le_bytes()[..], extra].concat()
    }
}

fn node_descriptor(short: u16, logical_type: u8, capability: u8) -> Vec<u8> {
    let s = short.to_le_bytes();
    let transfer = if cfg!(feature = "fragmentation") { 250u8 } else { 80 };
    vec![0x00, s[0], s[1], logical_type, 0x40, capability, 0x41, 0x11, 82, transfer, 0x00, 0x00, 22 << 1, transfer, 0x00, 0x00]
}

#[test]
fn the_node_descriptor_of_a_sleepy_end_device() {
    let mut rig = Rig::joined(SLEEPY, false);
    let short = rig.short();
    assert_eq!(
        rig.ask(short, NODE_DESC_REQ, &short.to_le_bytes()),
        Some(node_descriptor(short, 0x02, 0x80)),
        "R22 2.3.2.3: logical type 0b010, the MAC flags without FFD, mains power or receiver on when idle, but allocate address; stack revision 22"
    );
}

#[test]
fn the_node_descriptor_of_a_mains_powered_end_device_keeps_its_receiver_on() {
    let mut rig = Rig::joined(AWAKE, true);
    let short = rig.short();
    assert_eq!(rig.ask(short, NODE_DESC_REQ, &short.to_le_bytes()), Some(node_descriptor(short, 0x02, 0x8C)), "mains power and receiver on when idle");
    let s = short.to_le_bytes();
    assert_eq!(rig.ask(short, POWER_DESC_REQ, &s), Some(vec![0x00, s[0], s[1], 0x10, 0xC1]), "mains powered, the bulb's 0xC110");
}

#[test]
fn the_power_descriptor_follows_the_battery() {
    let mut rig = Rig::joined(SLEEPY, false);
    let short = rig.short();
    let s = short.to_le_bytes();
    for (source, percentage_x2, level) in [
        (PowerDescriptor::DISPOSABLE, 0xFF, 0b1100),
        (PowerDescriptor::DISPOSABLE, 200, 0b1100),
        (PowerDescriptor::DISPOSABLE, 166, 0b1100),
        (PowerDescriptor::DISPOSABLE, 165, 0b1000),
        (PowerDescriptor::RECHARGEABLE, 100, 0b1000),
        (PowerDescriptor::RECHARGEABLE, 99, 0b0100),
        (PowerDescriptor::RECHARGEABLE, 33, 0b0100),
        (PowerDescriptor::DISPOSABLE, 32, 0b0000),
        (PowerDescriptor::DISPOSABLE, 0, 0b0000),
    ] {
        rig.stack.app_mut().source = source;
        rig.stack.app_mut().percentage_x2 = percentage_x2;
        let descriptor = (level as u16) << 12 | (source as u16) << 8 | (source as u16) << 4;
        let d = descriptor.to_le_bytes();
        assert_eq!(rig.ask(short, POWER_DESC_REQ, &s), Some(vec![0x00, s[0], s[1], d[0], d[1]]), "R22 2.3.2.4: {percentage_x2} half percent of a battery {source}, asked at the request");
    }
    let default = PowerDescriptor::of(&NodeInfo { mains_powered: false, ..IDENTITY });
    assert_eq!(default.encode(), 0xC440, "a battery node without a descriptor of its own: one disposable battery, full");
    assert_eq!(PowerDescriptor::of(&IDENTITY).encode(), 0xC110);
}

#[test]
fn the_announce_the_association_and_the_descriptor_carry_the_same_capability() {
    for (role, mains_powered, capability) in [(SLEEPY, false, 0x80u8), (AWAKE, false, 0x88), (AWAKE, true, 0x8C)] {
        let mut rig = Rig::joined(role, mains_powered);
        let short = rig.short();
        let sent = rig.net.sent_by(rig.port, 0);
        let association = sent.iter().find_map(|m| {
            let (h, at) = mac::Header::parse(m)?;
            (h.frame_type == mac::FRAME_CMD && m.get(at) == Some(&mac::CMD_ASSOC_REQ)).then(|| m[at + 1])
        });
        let announce = rig.net.timed_nwk_sent_by(rig.port, 0).into_iter().find(|e| e.2.frame_type == nwk::FRAME_DATA && e.3.get(2..4) == Some(&DEVICE_ANNCE.to_le_bytes()[..])).map(|e| e.3[19]);
        let descriptor = rig.ask(short, NODE_DESC_REQ, &short.to_le_bytes()).map(|d| d[5]);
        assert_eq!((association, announce, descriptor), (Some(capability), Some(capability), Some(capability)), "{role:?} mains {mains_powered}");
    }
}

#[test]
fn an_extended_address_request_lists_no_associated_devices() {
    let mut rig = Rig::joined(AWAKE, false);
    let short = rig.short();
    let s = short.to_le_bytes();
    let own = [&[0x00][..], &EXT.to_le_bytes(), &s].concat();
    assert_eq!(rig.ask(short, NWK_ADDR_REQ, &rig.ext_payload(&[1, 0])), Some([&own[..], &[0]].concat()), "R22 2.4.4.2.1: NumAssocDev 0 and no StartIndex");
    assert_eq!(rig.ask(short, IEEE_ADDR_REQ, &[s[0], s[1], 1, 0]), Some([&own[..], &[0]].concat()));
    assert_eq!(rig.ask(short, NWK_ADDR_REQ, &rig.ext_payload(&[0, 0])), Some(own));
}

#[test]
fn mgmt_rtg_is_not_supported_and_a_broadcast_one_gets_no_answer() {
    let mut rig = Rig::joined(AWAKE, false);
    let short = rig.short();
    assert_eq!(rig.ask(short, MGMT_RTG_REQ, &[0]), Some(vec![NOT_SUPPORTED]), "an end device has no routing table");
    assert_eq!(rig.ask(0xFFFD, MGMT_RTG_REQ, &[0]), None);
}

#[test]
fn a_unicast_permit_joining_request_is_an_invalid_request_and_opens_nothing() {
    let mut rig = Rig::joined(AWAKE, false);
    let short = rig.short();
    assert_eq!(rig.ask(short, MGMT_PERMIT_JOINING_REQ, &[60, 0]), Some(vec![INVALID_REQUEST]), "R22 2.4.4.4.7, 3.2.2.7.3: NLME-PERMIT-JOINING.confirm of an end device");
    assert_eq!(rig.ask(0xFFFD, MGMT_PERMIT_JOINING_REQ, &[60, 0]), None);
    assert_eq!(rig.ask(0xFFFC, MGMT_PERMIT_JOINING_REQ, &[60, 0]), None);
}

#[test]
fn a_parent_announce_is_dropped_by_an_end_device() {
    let mut rig = Rig::joined(AWAKE, false);
    let short = rig.short();
    let t = rig.net.now();
    let mut p = vec![1];
    p.extend_from_slice(&0x00124B00_0000_0BADu64.to_le_bytes());
    for dst in [short, 0xFFFD] {
        assert_eq!(rig.ask(dst, PARENT_ANNCE, &p), None, "R22 2.4.3.1.12: dropped without further processing");
    }
    let mut own = vec![1];
    own.extend_from_slice(&EXT.to_le_bytes());
    assert_eq!(rig.ask(short, PARENT_ANNCE, &own), None);
    assert!(rig.net.timed_nwk_sent_by(rig.port, t).iter().all(|e| e.3.get(2..4) != Some(&[0x1F, 0x80][..])), "no Parent_annce_rsp");
}

#[test]
fn mgmt_leave_for_another_device_is_refused() {
    let mut rig = Rig::joined(AWAKE, false);
    let short = rig.short();
    let mut p = 0x00124B00_0000_00F2u64.to_le_bytes().to_vec();
    p.push(0);
    assert_eq!(rig.ask(short, MGMT_LEAVE_REQ, &p), Some(vec![UNKNOWN_DEVICE]));
    rig.run(2_000);
    assert_eq!(rig.stack.state(), State::Up);
}

#[test]
fn an_energy_scan_request_is_not_supported_by_an_end_device() {
    let mut rig = Rig::joined(AWAKE, false);
    let short = rig.short();
    let channel = rig.stack.channel();
    let mut p = 0x0000_1800u32.to_le_bytes().to_vec();
    p.push(3);
    assert_eq!(rig.ask(short, MGMT_NWK_UPDATE_REQ, &p), Some(vec![NOT_SUPPORTED]), "a scan would keep the receiver on, off its channel");
    assert_eq!(rig.ask(0xFFFD, MGMT_NWK_UPDATE_REQ, &p), None);
    assert_eq!(rig.stack.channel(), channel);
}

#[test]
fn a_channel_change_request_is_followed() {
    let mut rig = Rig::joined(AWAKE, false);
    let channel = rig.stack.channel();
    let to = if channel == 20 { 25 } else { 20 };
    let mut p = (1u32 << to).to_le_bytes().to_vec();
    p.extend_from_slice(&[0xFE, 7]);
    assert_eq!(rig.ask(0xFFFD, MGMT_NWK_UPDATE_REQ, &p), None, "no answer to a channel change");
    rig.run(10_000);
    assert_eq!(rig.stack.channel(), to, "R22 2.4.3.3.9: the channel taken after the wait");
}

#[test]
fn bind_unbind_and_mgmt_bind_work_as_on_a_router() {
    let mut rig = Rig::joined(SLEEPY, false);
    let short = rig.short();
    let mut entry = EXT.to_le_bytes().to_vec();
    entry.push(1);
    entry.extend_from_slice(&0x0402u16.to_le_bytes());
    entry.push(3);
    entry.extend_from_slice(&COORD_EXT.to_le_bytes());
    entry.push(1);
    assert_eq!(rig.ask(short, BIND_REQ, &entry), Some(vec![0x00]));
    assert_eq!(rig.ask(short, BIND_REQ, &entry), Some(vec![0x00]), "already bound is a success");
    assert_eq!(rig.ask(short, MGMT_BIND_REQ, &[0]), Some([&[0x00, 1, 0, 1][..], &entry].concat()));
    assert_eq!(rig.ask(short, UNBIND_REQ, &entry), Some(vec![0x00]));
    assert_eq!(rig.ask(short, UNBIND_REQ, &entry), Some(vec![0x88]), "NO_ENTRY");
    assert_eq!(rig.ask(short, MGMT_BIND_REQ, &[0]), Some(vec![0x00, 0, 0, 0]));
}

#[test]
fn an_unknown_request_gets_not_supported_only_when_unicast() {
    let mut rig = Rig::joined(AWAKE, false);
    let short = rig.short();
    for cluster in [0x0010u16, 0x0030, 0x0035] {
        assert_eq!(rig.ask(short, cluster, &[0, 0]), Some(vec![NOT_SUPPORTED]));
        assert_eq!(rig.ask(0xFFFD, cluster, &[0, 0]), None);
    }
}

#[test]
fn an_end_device_describes_only_its_own_endpoints_and_no_green_power_proxy() {
    for role in [SLEEPY, AWAKE] {
        let mut rig = Rig::joined(role, false);
        let me = rig.short().to_le_bytes();
        let short = rig.short();
        assert_eq!(rig.ask(short, 0x0005, &me), Some(vec![0x00, me[0], me[1], 1, 1]), "Active_EP_rsp of {role:?}: endpoint 1, not 242 (BDB 3.0.1 6.10 asks a proxy of routers only)");
        assert_eq!(rig.ask(short, 0x0004, &[me[0], me[1], 242]), Some(vec![0x83, me[0], me[1], 0]), "Simple_Desc_req for 242: NOT_ACTIVE");
        let gp = [me[0], me[1], 0xE0, 0xA1, 0, 1, 0x21, 0x00];
        assert_eq!(rig.ask(short, 0x0006, &gp), Some(vec![0x00, me[0], me[1], 0]), "Match_Desc_req for the Green Power cluster finds nothing");
        rig.net.coord.gp_unicast(short, 0x19, 0x0B, &[0x00, 0x78, 0x56, 0x34, 0x12]);
        rig.run(3_000);
        assert_eq!(rig.net.coord.last_zcl(short, 0x0021, 0x0B), None, "a Proxy Table Request to endpoint 242 is dropped, as to an endpoint it does not have");
    }
}
