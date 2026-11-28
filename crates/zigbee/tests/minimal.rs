use crate::sim::*;
use zigbee::hal::{trace, NvItem};
use zigbee::mac::{self, Addr, Role};
use zigbee::nwk;
use zigbee::stack::{limits, State};

const AWAKE: Role = Role::EndDevice { rx_on_when_idle: true };
const NODE_DESC_REQ: u16 = 0x0002;
const SIMPLE_DESC_REQ: u16 = 0x0004;
const ACTIVE_EP_REQ: u16 = 0x0005;
const MGMT_RTG_REQ: u16 = 0x0032;
const SUCCESS: u8 = 0x00;
const NOT_ACTIVE: u8 = 0x83;
const NOT_SUPPORTED: u8 = 0x84;
const DIAGNOSTICS: u16 = 0x0B05;
const MFR: u16 = 0x1141;
const UNSUPPORTED_ATTRIBUTE: u8 = 0x86;
const UNSUP_COMMAND: u8 = 0x81;
const BASIC: u16 = 0x0000;
const READ_ATTRIBUTES: u8 = 0x00;
const READ_ATTRIBUTES_RSP: u8 = 0x01;

fn end_device_of_the_coordinator(net: &mut Net) -> usize {
    let n = net.add_end_device(AWAKE);
    let (id, coord) = (net.nodes[n].id, net.coord.id);
    net.link(id, coord, 255);
    let ext = net.air.borrow().ports[id].ext;
    net.run_until(20_000, "end device joined the coordinator", |net| {
        net.nodes[n].stack.state() == State::Up && net.coord.devices.iter().any(|d| d.ext == ext && d.announced && d.verified)
    });
    n
}

fn nwk_commands_by(net: &Net, port: usize, since: u32) -> Vec<(nwk::Header, Vec<u8>)> {
    net.nwk_sent_by(port, since).into_iter().filter(|(_, h, _)| h.frame_type == nwk::FRAME_CMD).map(|(_, h, p)| (h, p)).collect()
}

fn ask(net: &mut Net, short: u16, cluster: u16, payload: &[u8]) -> Vec<u8> {
    net.coord.zdo_rx.clear();
    let seq = net.coord.zdo(short, cluster, payload);
    net.run(300);
    let rsp = net.coord.last_zdo(short, cluster | 0x8000).expect("an answer");
    assert_eq!(rsp[0], seq);
    rsp[1..].to_vec()
}

#[test]
fn a_stack_without_the_feature_router_has_no_tables_of_a_router_or_a_parent() {
    let router = cfg!(feature = "router");
    let parent = cfg!(feature = "parent");
    assert_eq!(Role::ROUTER.is_some(), router);
    assert_eq!([limits::ROUTES, limits::DISCOVERIES, limits::HELD, limits::BCAST].iter().all(|&n| n == 0), !router);
    assert_eq!(limits::CHILDREN + limits::INDIRECT + limits::PENDING_SHORTS == 0, !parent);
    if !router {
        assert_eq!((limits::NEIGHBORS, limits::HEARD, limits::APS_DUPS, limits::ADDR_MAP, limits::BTT), (0, 4, 4, 2, 9), "the sizes of an end device");
    }
}

#[test]
fn an_end_device_sends_no_link_status_and_answers_no_beacon_request() {
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let ed = net.nodes[n].id;
    let t = net.now();
    net.run(60_000);
    let stranger = net.air.borrow_mut().add_port(0x00124B00_0000_5555);
    let mut f = zigbee::util::Buf::new();
    mac::Header { frame_type: mac::FRAME_CMD, security: false, pending: false, ack_request: false, seq: 0x31, dst_pan: 0xFFFF, dst: Addr::Short(0xFFFF), src_pan: 0xFFFF, src: Addr::None }
        .write(&mut f);
    f.u8(mac::CMD_BEACON_REQ);
    net.air.borrow_mut().transmit(stranger, f.as_slice());
    net.run(1_000);
    let beacons = net.sent_by(ed, t).iter().filter(|f| mac::Header::parse(f).is_some_and(|(h, _)| h.frame_type == mac::FRAME_BEACON)).count();
    let link_status = nwk_commands_by(&net, ed, t).iter().filter(|(_, p)| p.first() == Some(&nwk::CMD_LINK_STATUS)).count();
    assert_eq!((beacons, link_status), (0, 0));
    assert_eq!(net.air.borrow().ports[ed].poll_children, None, "no children handed to the radio");
}

#[test]
fn an_end_device_neither_answers_nor_passes_on_a_route_request() {
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let (ed, se) = (net.nodes[n].id, net.nodes[n].short());
    let t = net.now();
    let a = se.to_le_bytes();
    net.coord.nwk_command(0xFFFC, 30, &[nwk::CMD_ROUTE_REQUEST, 0x00, 0x77, a[0], a[1], 0]);
    net.coord.nwk_command(0xFFFC, 30, &[nwk::CMD_ROUTE_REQUEST, 0x00, 0x78, 0x89, 0x67, 0]);
    net.run(2_000);
    assert_eq!(nwk_commands_by(&net, ed, t), []);
}

#[test]
fn an_end_device_does_not_repeat_a_broadcast() {
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let ed = net.nodes[n].id;
    let t = net.now();
    for dst in [0xFFFF, 0xFFFD, 0xFFFC] {
        net.coord.zcl(dst, 0x0006, 0x01, 0x02, &[]);
        net.run(1_000);
    }
    let repeated: Vec<_> = net.nwk_sent_by(ed, t).into_iter().filter(|(_, h, _)| h.src == 0x0000).collect();
    assert_eq!(repeated, []);
}

#[test]
fn a_unicast_for_another_address_is_dropped() {
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let (ed, se) = (net.nodes[n].id, net.nodes[n].short());
    let t = net.now();
    let traced = net.air.borrow().ports[ed].traces.len();
    let aps = net.coord.aps_frame(0x40, 1, 0x0006, 0x0104, 1, &[0x00, 0x56, 0x00, 0x00, 0x00]);
    let h = net.coord.header(nwk::FRAME_DATA, 0x6789, 30);
    net.coord.nwk_send(h, &aps, Some(se));
    net.run(2_000);
    assert_eq!(net.nwk_sent_by(ed, t).into_iter().filter(|(_, h, _)| !nwk::is_broadcast(h.dst)).count(), 0, "nothing passed on");
    let dropped = net.air.borrow().ports[ed].traces[traced..].iter().filter(|e| (e.kind, e.detail) == (trace::RX_DROP, trace::RX_FOR_ANOTHER)).count();
    assert_eq!(dropped, 1);
}

#[test]
fn the_node_descriptor_of_an_end_device_is_no_router_s_and_its_routing_table_is_answered_by_the_feature() {
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let se = net.nodes[n].short();
    let a = se.to_le_bytes();
    let desc = ask(&mut net, se, NODE_DESC_REQ, &a);
    assert_eq!((desc[0], desc[3] & 0x07, desc[5] & mac::CAP_FFD), (SUCCESS, 0x02, 0), "logical type end device, no FFD bit");
    let transfer = if cfg!(feature = "fragmentation") { 250 } else { 80 };
    assert_eq!((u16::from_le_bytes([desc[9], desc[10]]), u16::from_le_bytes([desc[13], desc[14]])), (transfer, transfer), "the largest ASDU in and out");
    let rtg = ask(&mut net, se, MGMT_RTG_REQ, &[0]);
    match cfg!(feature = "router") {
        true => assert_eq!(rtg, [SUCCESS, 0, 0, 0]),
        false => assert_eq!(rtg, [NOT_SUPPORTED]),
    }
}

#[test]
fn an_end_device_has_endpoint_242_and_keeps_pairings_exactly_with_the_feature_and_takes_no_device_frame_either_way() {
    let proxy = cfg!(feature = "green-power-proxy");
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let (ed, se) = (net.nodes[n].id, net.nodes[n].short());
    let a = se.to_le_bytes();
    let active = ask(&mut net, se, ACTIVE_EP_REQ, &a);
    assert_eq!(active[3..].contains(&242), proxy, "Active_EP_rsp {active:02X?}");
    let simple = ask(&mut net, se, SIMPLE_DESC_REQ, &[a[0], a[1], 242]);
    assert_eq!(simple[0], if proxy { SUCCESS } else { NOT_ACTIVE }, "Simple_Desc_rsp {simple:02X?}");
    net.coord.gp_pairing(0x0171_2345, true, 2, 0x4321, 0, None, 0);
    net.run(500);
    let records = |net: &Net| {
        let gp: Vec<u8> = (0..5).map(|i| NvItem::proxy(i) as u8).chain([NvItem::GpKeys as u8]).collect();
        net.air.borrow().ports[ed].nv.keys().filter(|k| gp.contains(k)).count()
    };
    assert_eq!(records(&net) > 0, proxy, "the records of the proxy");
    net.coord.zcl_rx.clear();
    net.coord.gp_unicast(se, 0x19, 0x0B, &[0x08, 0]);
    net.run(300);
    let answered = net.coord.zcl_rx.iter().any(|(s, c, _)| *s == se && *c == 0x0021);
    assert_eq!(answered, proxy, "a Proxy Table Request to endpoint 242");
    net.coord.gp_commissioning_mode(true, true);
    net.run(100);
    let t = net.now();
    let mut gpd = Gpd::new(&net.air, 0x0171_2345, None);
    gpd.send(0xE0, &[0x02, 0x81, 0x00]);
    net.run(1_000);
    assert_eq!(net.sent_by(ed, t), Vec::<Vec<u8>>::new(), "nothing sent for a device frame");
    assert!(net.air.borrow().timed.iter().all(|f| f.0 != ed), "nothing sent at a time for a device");
}

#[test]
fn the_pages_of_the_black_box_are_attributes_of_the_diagnostics_exactly_with_the_feature() {
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let short = net.nodes[n].short();
    let seq = net.coord.zcl_mfr(short, DIAGNOSTICS, 0x00, MFR, 0x00, &[0x00, 0x60]);
    net.run(300);
    if !cfg!(feature = "diagnostics") {
        let rsp = net.coord.last_zcl_mfr(short, DIAGNOSTICS, 0x0B).expect("a Default Response");
        assert_eq!((rsp[3], &rsp[5..]), (seq, &[0x00, UNSUP_COMMAND][..]), "no Diagnostics cluster, so no command of its manufacturer, without the feature diagnostics");
        return;
    }
    let rsp = net.coord.last_zcl_mfr(short, DIAGNOSTICS, 0x01).expect("a Read Attributes Response");
    assert_eq!((rsp[3], &rsp[5..7]), (seq, &[0x00, 0x60][..]));
    match cfg!(feature = "blackbox") {
        true => assert_eq!((rsp[7], rsp[8]), (SUCCESS, 0x41), "the first page, an octet string"),
        false => assert_eq!(&rsp[7..], [UNSUPPORTED_ATTRIBUTE], "no page without the feature"),
    }
}

fn zcl_versions(n: usize) -> Vec<u8> {
    std::iter::repeat_n(0x0000u16.to_le_bytes(), n).flatten().collect()
}

#[test]
fn a_fragmented_request_is_neither_delivered_nor_acknowledged_without_the_feature() {
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let short = net.nodes[n].short();
    let acks = net.coord.fragment_acks;
    net.coord.zcl_rx.clear();
    net.coord.zcl_fragmented(short, BASIC, 0x00, READ_ATTRIBUTES, &zcl_versions(60), 50);
    net.run(5_000);
    let answered = net.coord.last_zcl(short, BASIC, READ_ATTRIBUTES_RSP).is_some();
    match cfg!(feature = "fragmentation") {
        true => assert_eq!((net.coord.fragment_acks - acks, answered), (3, true), "every block acknowledged and the request answered"),
        false => assert_eq!((net.coord.fragment_acks - acks, answered), (0, false), "no block acknowledged, nothing delivered"),
    }
}

#[test]
fn a_read_of_thirty_attributes_is_answered_in_full_with_fragments_and_in_one_frame_as_far_as_it_fits_without() {
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let short = net.nodes[n].short();
    let seq = net.coord.zcl(short, BASIC, 0x00, READ_ATTRIBUTES, &zcl_versions(30));
    net.run(1_000);
    let rsp = net.coord.last_zcl(short, BASIC, READ_ATTRIBUTES_RSP).expect("a Read Attributes Response");
    assert_eq!(&rsp[..3], &[0x18, seq, READ_ATTRIBUTES_RSP]);
    let records: Vec<&[u8]> = rsp[3..].chunks(5).collect();
    assert!(records.iter().all(|r| r[..4] == [0x00, 0x00, SUCCESS, 0x20]), "whole records of ZCLVersion: {rsp:02x?}");
    match cfg!(feature = "fragmentation") {
        true => assert_eq!(records.len(), 30),
        false => assert_eq!((records.len(), rsp.len()), (15, 78), "as many whole records as the 80 octets of one frame hold"),
    }
}

#[test]
fn a_start_and_an_hour_write_the_records_of_the_diagnostics_exactly_with_the_feature() {
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let id = net.nodes[n].id;
    net.air.borrow_mut().ports[id].nv_written.clear();
    net.power_cycle(n);
    net.run(3_000);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    let started: Vec<u8> = net.air.borrow().ports[id].nv_written.iter().copied().filter(|&r| r == NvItem::Counters as u8 || r == NvItem::Boot as u8 || r == NvItem::Diagnostics as u8).collect();
    match cfg!(feature = "diagnostics") {
        true => assert_eq!(started, [NvItem::Counters as u8, NvItem::Boot as u8], "the counters with the Boot record"),
        false => assert_eq!(started, [NvItem::Counters as u8], "the counters alone"),
    }
    net.air.borrow_mut().ports[id].nv_written.clear();
    net.run(3_600_000);
    let snapshots = net.air.borrow().ports[id].nv_written.iter().filter(|&&r| r == NvItem::Diagnostics as u8).count();
    assert_eq!(snapshots > 0, cfg!(feature = "diagnostics"), "the hourly snapshot of a device that listens");
}

#[test]
fn the_simple_descriptor_lists_the_diagnostics_exactly_with_the_feature() {
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let se = net.nodes[n].short();
    let a = se.to_le_bytes();
    let desc = ask(&mut net, se, SIMPLE_DESC_REQ, &[a[0], a[1], 1]);
    let inputs = desc[10] as usize;
    let clusters: Vec<u16> = desc[11..11 + 2 * inputs].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    assert_eq!(clusters.contains(&DIAGNOSTICS), cfg!(feature = "diagnostics"), "{clusters:04x?}");
}

#[cfg(not(feature = "parent"))]
#[test]
fn the_tables_of_a_device_without_children_say_they_would_be_allowed_as_a_parent_takes_by_default() {
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let (short, id) = (net.nodes[n].short(), net.nodes[n].id);
    let ext = net.air.borrow().ports[id].ext;
    let mut p = ext.to_le_bytes().to_vec();
    p.push(1);
    p.extend_from_slice(&0x0006u16.to_le_bytes());
    p.push(3);
    p.extend_from_slice(&COORD_EXT.to_le_bytes());
    p.push(1);
    assert_eq!(ask(&mut net, short, 0x0021, &p), [SUCCESS], "bound");
    net.run(100);
    assert_eq!(net.air.borrow().ports[id].nv[&(NvItem::Tables as u8)].last(), Some(&1), "the last octet of Tables, children allowed");
    assert_eq!(net.air.borrow().ports[id].nv[&(NvItem::Tables as u8)].len(), 135, "8 groups, empty without the feature groups, 8 bindings, 3 default reports");
}

#[cfg(not(feature = "router"))]
#[test]
fn an_end_device_sends_a_network_status_through_its_parent_whoever_it_is_for() {
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let (short, id) = (net.nodes[n].short(), net.nodes[n].id);
    net.coord.nwk_cmd_rx.clear();
    net.coord.nwk_command(short, 1, &[0x2E, 0x00]);
    net.run(200);
    assert!(net.coord.nwk_cmd_rx.iter().any(|(s, p)| *s == short && p[..] == [nwk::CMD_NETWORK_STATUS, nwk::STATUS_UNKNOWN_COMMAND, 0x2E]), "{:x?}", net.coord.nwk_cmd_rx);
    let t = net.now();
    let mut h = net.coord.header(nwk::FRAME_CMD, short, 1);
    h.src = 0x5151;
    h.src_ext = None;
    net.coord.nwk_send(h, &[0x2F], None);
    net.run(200);
    let status: Vec<Addr> = net.nwk_sent_by(id, t).into_iter().filter(|(_, h, p)| h.dst == 0x5151 && p.first() == Some(&nwk::CMD_NETWORK_STATUS)).map(|(mh, _, _)| mh.dst).collect();
    assert_eq!(status, [Addr::Short(0x0000)], "to 0x5151 through the parent, the one way an end device knows");
}

#[cfg(not(feature = "fragmentation"))]
struct Many;

#[cfg(not(feature = "fragmentation"))]
const MANY_CLUSTER: u16 = 0xFC00;

#[cfg(not(feature = "fragmentation"))]
impl zigbee::stack::Application for Many {
    fn endpoint(&self, index: usize) -> Option<zigbee::stack::Endpoint> {
        (index == 0).then_some(zigbee::stack::Endpoint { id: 1, profile: 0x0104, device_id: 0x0100, device_version: 1, in_clusters: &[BASIC, MANY_CLUSTER], out_clusters: &[] })
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, zigbee::stack::AttrInfo)) {
        if (ep, cluster, mfr) == (1, MANY_CLUSTER, None) {
            for id in 0..20 {
                each(id, zigbee::stack::AttrInfo { ty: 0x20, writable: false, reportable: false });
            }
        }
    }

    fn read<H: zigbee::hal::Hal>(&mut self, _cx: &mut zigbee::stack::Cx<'_, H>, _at: zigbee::stack::Attr, out: &mut zigbee::util::Long) {
        out.u8(0);
    }

    fn write<H: zigbee::hal::Hal>(&mut self, _cx: &mut zigbee::stack::Cx<'_, H>, _at: zigbee::stack::Attr, _value: &[u8]) {}

    fn command<H: zigbee::hal::Hal>(&mut self, _cx: &mut zigbee::stack::Cx<'_, H>, _c: &zigbee::stack::ZclCommand<'_>, _rsp: &mut zigbee::util::Long) -> Option<zigbee::stack::Status> {
        Some(zigbee::stack::Status::UNSUP_COMMAND)
    }
}

#[cfg(not(feature = "fragmentation"))]
#[test]
fn a_discovery_of_attributes_fills_its_one_frame_to_the_last_octet() {
    const DISCOVER_EXTENDED: u8 = 0x15;
    let mut rig = crate::application::Rig::joined(Many);
    let answer = rig.asked(1, MANY_CLUSTER, 0x00, DISCOVER_EXTENDED, &[0x00, 0x00, 0xFF]);
    let f = &answer[0].1;
    assert_eq!((f[1], f[2], (f.len() - 3) / 4, (f.len() - 3) % 4), (DISCOVER_EXTENDED + 1, 0, 19, 0), "nineteen of the twenty records of four octets after the four of the header, the 80 octets of one frame full, the list not complete");
}

#[cfg(not(feature = "diagnostics"))]
#[test]
fn the_uptime_without_diagnostics_is_counted_in_seconds_from_the_start() {
    let mut net = Net::new();
    let started = net.now();
    let n = net.add_end_device(AWAKE);
    net.run(12_345);
    assert_eq!(net.nodes[n].stack.uptime_s(), (net.now() - started) / 1000);
}

#[cfg(not(feature = "zcl-client"))]
#[test]
fn without_the_client_every_send_of_the_application_is_refused_as_busy() {
    use zigbee::stack::{Dest, SendError, SendOptions};
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let refused = net.nodes[n].stack.with_app(|_, cx| cx.send(1, Dest::Node { short: 0x0000, ep: 1 }, 0x0006, 0x02, &[], SendOptions::default()));
    assert_eq!(refused, Err(SendError::Busy));
}

const GROUPS: u16 = 0x0004;
const ON_OFF: u16 = 0x0006;
const OTA: u16 = 0x0019;
const TOUCHLINK: u16 = 0x1000;
const UNSUPPORTED_CLUSTER: u8 = 0xC3;
const DEFAULT_RESPONSE: u8 = 0x0B;

#[test]
fn the_simple_descriptor_lists_groups_touchlink_and_the_ota_client_exactly_with_their_features() {
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let se = net.nodes[n].short();
    let a = se.to_le_bytes();
    let desc = ask(&mut net, se, SIMPLE_DESC_REQ, &[a[0], a[1], 1]);
    let list = |at: usize| -> Vec<u16> { desc[at + 1..at + 1 + 2 * desc[at] as usize].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect() };
    let inputs = list(10);
    let outputs = list(11 + 2 * inputs.len());
    assert_eq!(inputs.contains(&GROUPS), cfg!(feature = "groups"), "{inputs:04x?}");
    assert_eq!(inputs.contains(&TOUCHLINK), cfg!(feature = "touchlink-target"), "{inputs:04x?}");
    assert_eq!(outputs, if cfg!(feature = "ota-client") { vec![OTA] } else { vec![] });
}

#[test]
fn an_image_notify_starts_a_download_exactly_with_the_feature_ota_client() {
    let ota = cfg!(feature = "ota-client");
    let mut net = Net::new();
    let n = if Role::ROUTER.is_some() { net.join_node() } else { end_device_of_the_coordinator(&mut net) };
    net.run(10_000);
    let (id, short) = (net.nodes[n].id, net.nodes[n].short());
    let image = make_image(3_000, 7);
    let image_type = IDENTITY.image_type;
    net.coord.ota_file = Some(OtaFile { manufacturer: MFR, image_type, version: 0x0002_0000, data: make_ota_file(&image, MFR, image_type, 0x0002_0000, 0, false) });
    net.coord.ota_drop_blocks = 2;
    net.coord.ota_notify(short);
    net.run(1_500);
    assert_eq!(net.nodes[n].stack.ota_state() == zigbee::stack::OtaState::Downloading, ota);
    assert_eq!(net.coord.ota_queries > 0, ota, "Query Next Image Request");
    assert_eq!(!net.air.borrow().ports[id].staging.is_empty(), ota, "Hal::ota_begin");
    if !ota {
        assert!(!net.coord.zcl_rx.iter().any(|(s, c, _)| *s == short && *c == OTA), "no frame of the OTA cluster for the Image Notify, not even a Default Response");
    }
    net.run(60_000);
    assert_eq!(net.air.borrow().ports[id].activated, ota, "the new image activated");
    if !ota {
        assert_eq!(net.nodes[n].stack.ota_state(), zigbee::stack::OtaState::Idle);
        assert!(!net.air.borrow().ports[id].nv.contains_key(&(NvItem::OtaProgress as u8)), "no progress record");
    }
}

fn touchlink_scan_request(net: &mut Net, port: usize, seq: u8) {
    let mut f = zigbee::util::Buf::new();
    mac::Header {
        frame_type: mac::FRAME_DATA,
        security: false,
        pending: false,
        ack_request: false,
        seq,
        dst_pan: 0xFFFF,
        dst: Addr::Short(0xFFFF),
        src_pan: 0x1234,
        src: Addr::Ext(0x00AA_BBCC_DDEE_FF01),
    }
    .write(&mut f);
    f.u16(0x000B);
    f.u8(0x0B);
    f.u16(TOUCHLINK);
    f.u16(0xC05E);
    f.bytes(&[0x11, seq, 0x00, 0x78, 0x56, 0x34, seq, 0x05, 0x12]);
    for channel in 11..=26 {
        net.air.borrow_mut().ports[port].channel = channel;
        net.air.borrow_mut().transmit(port, f.as_slice());
        net.run(40);
    }
}

#[test]
fn a_touchlink_scan_request_is_answered_exactly_with_the_feature_on_the_network_and_off_it() {
    for joined in [true, false] {
        let mut net = Net::new();
        let n = match (joined, Role::ROUTER.is_some()) {
            (true, true) => net.join_node(),
            (true, false) => end_device_of_the_coordinator(&mut net),
            (false, router) => {
                net.coord.permit_join = false;
                let n = if router { net.add_node() } else { net.add_end_device(AWAKE) };
                net.run(500);
                n
            }
        };
        assert_eq!(net.nodes[n].stack.state() == State::Up, joined);
        let port = net.air.borrow_mut().add_port(0x00AA_BBCC_DDEE_FF01);
        let t = net.now();
        touchlink_scan_request(&mut net, port, 1);
        net.run(9_000);
        touchlink_scan_request(&mut net, port, 2);
        let answers = net.sent_by(net.nodes[n].id, t).iter().filter(|f| f.len() > 23 && f[0] & 7 == 1 && f[23] & 3 == 3).count();
        assert_eq!(answers > 0, cfg!(feature = "touchlink-target"), "joined {joined}: a Scan Response");
    }
}

#[test]
fn a_group_is_added_and_a_frame_to_it_delivered_exactly_with_the_feature_groups() {
    let groups = cfg!(feature = "groups");
    let mut net = Net::new();
    let n = end_device_of_the_coordinator(&mut net);
    let (id, short) = (net.nodes[n].id, net.nodes[n].short());
    let seq = net.coord.zcl(short, GROUPS, 0x01, 0x00, &[0x34, 0x12, 0]);
    net.run(300);
    match groups {
        true => assert_eq!(net.coord.last_zcl(short, GROUPS, 0x00).unwrap(), vec![0x19, seq, 0x00, SUCCESS, 0x34, 0x12], "Add Group Response"),
        false => assert_eq!(net.coord.last_zcl(short, GROUPS, DEFAULT_RESPONSE).unwrap(), vec![0x18, seq, DEFAULT_RESPONSE, 0x00, UNSUPPORTED_CLUSTER], "no Groups cluster"),
    }
    net.run(2_000);
    let tables = net.air.borrow().ports[id].nv.get(&(NvItem::Tables as u8)).cloned();
    if let Some(tables) = tables {
        assert_eq!(tables.len(), 135, "the record keeps its layout of 8 groups with the feature or without");
        assert_eq!(tables[1..3], if groups { [0x34, 0x12] } else { [0, 0] });
    }
    let before = net.nodes[n].commands.len();
    net.coord.zcl_group(0x1234, ON_OFF, 0x01, &[]);
    net.run(300);
    assert_eq!(net.nodes[n].commands.len() > before, groups, "On to the group");
}
