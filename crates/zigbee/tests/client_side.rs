use crate::application::Rig;
use zigbee::hal::Hal;
use zigbee::nwk;
#[cfg(feature = "zcl-client")]
use zigbee::stack::{Dest, Handle, SendOptions};
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, Event, Status, ZclCommand};
use zigbee::util::Long;

const EP: u8 = 5;
const ON_OFF: u16 = 0x0006;
const LEVEL: u16 = 0x0008;
const SCENES: u16 = 0x0005;
const T_BOOL: u8 = 0x10;
const T_U16: u8 = 0x21;
const ENDPOINTS: [Endpoint; 1] = [Endpoint { id: EP, profile: 0x0104, device_id: 0x0103, device_version: 1, in_clusters: &[ON_OFF], out_clusters: &[ON_OFF, LEVEL] }];

const READ_ATTRIBUTES: u8 = 0x00;
const READ_ATTRIBUTES_RSP: u8 = 0x01;
const WRITE_ATTRIBUTES: u8 = 0x02;
const WRITE_ATTRIBUTES_UNDIVIDED: u8 = 0x03;
const WRITE_ATTRIBUTES_RSP: u8 = 0x04;
const WRITE_ATTRIBUTES_NO_RSP: u8 = 0x05;
const CONFIGURE_REPORTING: u8 = 0x06;
const CONFIGURE_REPORTING_RSP: u8 = 0x07;
const READ_REPORTING_CONFIG: u8 = 0x08;
const READ_REPORTING_CONFIG_RSP: u8 = 0x09;
const REPORT_ATTRIBUTES: u8 = 0x0A;
const DEFAULT_RSP: u8 = 0x0B;
const DISCOVER_ATTRIBUTES: u8 = 0x0C;
const DISCOVER_ATTRIBUTES_RSP: u8 = 0x0D;
const DISCOVER_COMMANDS_RECEIVED: u8 = 0x11;
const DISCOVER_COMMANDS_RECEIVED_RSP: u8 = 0x12;
const DISCOVER_COMMANDS_GENERATED: u8 = 0x13;
const DISCOVER_COMMANDS_GENERATED_RSP: u8 = 0x14;
const DISCOVER_ATTRIBUTES_EXTENDED: u8 = 0x15;
const DISCOVER_ATTRIBUTES_EXTENDED_RSP: u8 = 0x16;

const UNSUP_COMMAND: u8 = 0x81;
const UNSUPPORTED_CLUSTER: u8 = 0xC3;

const REQUESTS: [(u8, &[u8], &str); 9] = [
    (READ_ATTRIBUTES, &[0xFD, 0xFF], "Read Attributes of ClusterRevision"),
    (WRITE_ATTRIBUTES, &[0x00, 0x00, T_BOOL, 0x01], "Write Attributes"),
    (WRITE_ATTRIBUTES_UNDIVIDED, &[0x00, 0x00, T_BOOL, 0x01], "Write Attributes Undivided"),
    (CONFIGURE_REPORTING, &[0x00, 0x00, 0x00, T_BOOL, 0x01, 0x00, 0x10, 0x0E], "Configure Reporting"),
    (READ_REPORTING_CONFIG, &[0x00, 0x00, 0x00], "Read Reporting Configuration"),
    (DISCOVER_ATTRIBUTES, &[0x00, 0x00, 0x08], "Discover Attributes"),
    (DISCOVER_COMMANDS_RECEIVED, &[0x00, 0x08], "Discover Commands Received"),
    (DISCOVER_COMMANDS_GENERATED, &[0x00, 0x08], "Discover Commands Generated"),
    (DISCOVER_ATTRIBUTES_EXTENDED, &[0x00, 0x00, 0x08], "Discover Attributes Extended"),
];

const RESPONSES: [(u8, &[u8], &str); 10] = [
    (READ_ATTRIBUTES_RSP, &[0x00, 0x00, 0x00, T_BOOL, 0x01], "Read Attributes Response"),
    (WRITE_ATTRIBUTES_RSP, &[0x00], "Write Attributes Response"),
    (CONFIGURE_REPORTING_RSP, &[0x00], "Configure Reporting Response"),
    (READ_REPORTING_CONFIG_RSP, &[0x86, 0x00, 0x00, 0x00], "Read Reporting Configuration Response"),
    (REPORT_ATTRIBUTES, &[0x00, 0x00, T_BOOL, 0x01], "Report Attributes"),
    (DISCOVER_ATTRIBUTES_RSP, &[0x01, 0x00, 0x00, T_BOOL], "Discover Attributes Response"),
    (0x10, &[0x00], "Write Attributes Structured Response"),
    (DISCOVER_COMMANDS_RECEIVED_RSP, &[0x01, 0x00], "Discover Commands Received Response"),
    (DISCOVER_COMMANDS_GENERATED_RSP, &[0x01], "Discover Commands Generated Response"),
    (DISCOVER_ATTRIBUTES_EXTENDED_RSP, &[0x01, 0x00, 0x00, T_BOOL, 0x01], "Discover Attributes Extended Response"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Heard {
    Sent,
    DefaultResponse(u8, u8, Status),
    Response(u8, u16, u8, bool, Vec<u8>),
    Unanswered(u8),
}

#[derive(Default)]
struct Remote {
    commands: Vec<(u16, u8, bool)>,
    heard: Vec<Heard>,
}

impl Application for Remote {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, _mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if (ep, cluster) == (EP, ON_OFF) {
            each(0x0000, AttrInfo { ty: T_BOOL, writable: true, reportable: true });
            each(0xFFFD, AttrInfo { ty: T_U16, writable: false, reportable: false });
        }
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, at: Attr, out: &mut Long) {
        match at.id {
            0xFFFD => out.u16(3),
            _ => out.u8(0),
        }
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        self.commands.push((c.cluster, c.id, c.to_client));
        Some(Status::SUCCESS)
    }

    fn event<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, event: Event<'_>) {
        let heard = match event {
            Event::Sent { .. } => Heard::Sent,
            Event::DefaultResponse { handle, command, status } => Heard::DefaultResponse(handle.seq(), command, status),
            Event::Response { handle, frame } => Heard::Response(handle.seq(), frame.cluster, frame.id, frame.global, frame.payload.to_vec()),
            Event::Unanswered { handle } => Heard::Unanswered(handle.seq()),
            _ => return,
        };
        self.heard.push(heard);
    }
}

fn from(rig: &mut Rig<Remote>, broadcast: bool, cluster: u16, zcl: &[u8]) {
    let aps = rig.net.coord.aps_frame(if broadcast { 0x08 } else { 0x40 }, EP, cluster, 0x0104, 1, zcl);
    let dst = if broadcast { nwk::BROADCAST_RX_ON } else { rig.short() };
    let h = rig.net.coord.header(nwk::FRAME_DATA, dst, 30);
    rig.net.coord.nwk_send(h, &aps, None);
    rig.run(100);
}

fn replies(rig: &Rig<Remote>, cluster: u16, seq: u8) -> Vec<Vec<u8>> {
    rig.answers(cluster, 1, seq).into_iter().map(|(_, f)| f).filter(|f| f[0] & 0x03 == 0).collect()
}

#[test]
fn a_global_request_to_a_listed_client_side_is_unsup_command_client_to_server() {
    let mut rig = Rig::joined(Remote::default());
    for (cmd, payload, case) in REQUESTS {
        for (fc, bit) in [(0x08, "Disable Default Response clear"), (0x18, "Disable Default Response set")] {
            let seq = rig.send(EP, ON_OFF, &[fc], cmd, payload);
            rig.run(100);
            assert_eq!(replies(&rig, ON_OFF, seq), [vec![0x10, seq, DEFAULT_RSP, cmd, UNSUP_COMMAND]], "{case}, {bit}: a Default Response UNSUP_COMMAND, client to server (ZCL8 2.5.12.2, 2.4.1.1.3)");
        }
    }
    assert_eq!(rig.asked(EP, LEVEL, 0x08, 0x7F, &[]), [(EP, vec![0x10, DEFAULT_RSP, 0x7F, UNSUP_COMMAND])], "a global command of no number of ZCL8 Table 2-3");
    assert_eq!(rig.asked(EP, ON_OFF, 0x00, READ_ATTRIBUTES, &[0xFD, 0xFF]), [(EP, vec![0x18, READ_ATTRIBUTES_RSP, 0xFD, 0xFF, 0x00, T_U16, 3, 0])], "the server side of the same cluster is served as before");
    assert_eq!(rig.stack.app().commands, [], "the application is not called");
}

#[test]
fn write_attributes_no_response_to_a_client_side_gets_nothing() {
    let mut rig = Rig::joined(Remote::default());
    for (cluster, case) in [(ON_OFF, "a listed client"), (SCENES, "a cluster without a client")] {
        for fc in [0x08, 0x18] {
            assert_eq!(rig.asked(EP, cluster, fc, WRITE_ATTRIBUTES_NO_RSP, &[0x00, 0x00, T_BOOL, 0x01]), [], "{case}: no response of any kind (ZCL8 2.5.6.3)");
        }
    }
}

#[test]
fn a_global_request_to_a_client_side_the_endpoint_does_not_list_is_unsupported_cluster() {
    let mut rig = Rig::joined(Remote::default());
    for (cmd, payload, case) in REQUESTS {
        for fc in [0x08, 0x18] {
            assert_eq!(rig.asked(EP, SCENES, fc, cmd, payload), [(EP, vec![0x10, DEFAULT_RSP, cmd, UNSUPPORTED_CLUSTER])], "{case} (ZCL8 2.5.12.2)");
        }
    }
}

#[test]
fn a_manufacturer_specific_global_request_to_a_client_side_is_unsup_command() {
    let mut rig = Rig::joined(Remote::default());
    for (cluster, case) in [(ON_OFF, "a listed client"), (SCENES, "a cluster without a client")] {
        let seq = rig.send(EP, cluster, &[0x1C, 0x34, 0x12], READ_ATTRIBUTES, &[0x00, 0x00]);
        rig.run(100);
        assert_eq!(rig.answers(cluster, 3, seq), [(EP, vec![0x14, 0x34, 0x12, seq, DEFAULT_RSP, READ_ATTRIBUTES, UNSUP_COMMAND])], "{case}: a code the application does not take, as on the server side");
    }
}

#[test]
fn a_broadcast_global_request_to_a_client_side_gets_nothing() {
    let mut rig = Rig::joined(Remote::default());
    let mut seq = 0x40;
    for (cluster, case) in [(ON_OFF, "a listed client"), (SCENES, "a cluster without a client")] {
        for (cmd, payload, name) in REQUESTS {
            seq += 1;
            from(&mut rig, true, cluster, &[[0x08, seq, cmd].as_slice(), payload].concat());
            assert_eq!(replies(&rig, cluster, seq), Vec::<Vec<u8>>::new(), "{case}, {name}: discarded without a Default Response (ZCL8 2.5.12.2)");
        }
    }
    let seq = rig.send(0xFF, ON_OFF, &[0x08], WRITE_ATTRIBUTES, &[0x00, 0x00, T_BOOL, 0x01]);
    rig.run(100);
    assert_eq!(replies(&rig, ON_OFF, seq), [vec![0x10, seq, DEFAULT_RSP, WRITE_ATTRIBUTES, UNSUP_COMMAND]], "to the broadcast endpoint in a unicast frame it is answered (ZCL8 2.3.2.1)");
}

#[test]
fn a_response_outside_a_transaction_gets_a_default_response_only_when_it_asks_for_one() {
    let mut rig = Rig::joined(Remote::default());
    for (cluster, case) in [(ON_OFF, "a listed client"), (SCENES, "a cluster without a client")] {
        for (cmd, payload, name) in RESPONSES {
            assert_eq!(rig.asked(EP, cluster, 0x18, cmd, payload), [], "{case}, {name}: Disable Default Response set, nothing (ZCL8 2.4.1.1.4)");
            assert_eq!(rig.asked(EP, cluster, 0x08, cmd, payload), [(EP, vec![0x10, DEFAULT_RSP, cmd, 0x00])], "{case}, {name}: asked for, SUCCESS (ZCL8 2.5.12.2: also to a response)");
        }
        let seq = rig.send(EP, cluster, &[0x0C, 0x34, 0x12], REPORT_ATTRIBUTES, &[0x00, 0x00, T_BOOL, 0x01]);
        rig.run(100);
        assert_eq!(rig.answers(cluster, 3, seq), [(EP, vec![0x14, 0x34, 0x12, seq, DEFAULT_RSP, REPORT_ATTRIBUTES, 0x00])], "{case}: with a manufacturer code too, never UNSUP_COMMAND");
    }
    assert_eq!(rig.stack.app().commands, [], "the application is not called");
    assert_eq!(rig.stack.app().heard, [], "nor told");
}

#[test]
fn no_default_response_answers_a_default_response_to_a_client_side() {
    let mut rig = Rig::joined(Remote::default());
    for (cluster, case) in [(ON_OFF, "a listed client"), (SCENES, "a cluster without a client")] {
        for fc in [0x08, 0x18, 0x0C] {
            let header: &[u8] = if fc & 0x04 != 0 { &[fc, 0x34, 0x12] } else { &[fc] };
            let seq = rig.send(EP, cluster, header, DEFAULT_RSP, &[0x02, 0x81]);
            rig.run(100);
            assert_eq!(rig.answers(cluster, header.len(), seq), [], "{case}, frame control {fc:#04x} (ZCL8 2.5.12.2)");
        }
    }
    let seq = 0x33;
    from(&mut rig, true, ON_OFF, &[0x08, seq, DEFAULT_RSP, 0x02, 0x00]);
    assert_eq!(replies(&rig, ON_OFF, seq), Vec::<Vec<u8>>::new(), "nor a broadcast one");
}

#[test]
fn a_frame_of_a_reserved_type_to_a_client_side_is_dropped() {
    let mut rig = Rig::joined(Remote::default());
    for fc in [0x0A, 0x0B, 0x1A] {
        assert_eq!(rig.asked(EP, ON_OFF, fc, READ_ATTRIBUTES, &[0x00, 0x00]), [], "frame control {fc:#04x}");
    }
    assert_eq!(rig.stack.app().commands, []);
}

#[cfg(feature = "zcl-client")]
fn send(rig: &mut Rig<Remote>, cluster: u16, command: u8, payload: &[u8]) -> Handle {
    let options = SendOptions { await_ms: 2_000, ..SendOptions::default() };
    let handle = rig.stack.with_app(|_, cx| cx.send(EP, Dest::Node { short: 0x0000, ep: 1 }, cluster, command, payload, options)).expect("sent");
    rig.run(50);
    handle
}

#[cfg(feature = "zcl-client")]
#[test]
fn the_responses_of_the_application_s_transactions_still_reach_it() {
    let mut rig = Rig::joined(Remote::default());
    let read = send(&mut rig, ON_OFF, 0x40, &[0x00, 0x00]).seq();
    from(&mut rig, false, ON_OFF, &[0x18, read, READ_ATTRIBUTES_RSP, 0x00, 0x00, 0x00, T_BOOL, 0x01]);
    assert_eq!(rig.stack.app().heard, [Heard::Sent, Heard::Response(read, ON_OFF, READ_ATTRIBUTES_RSP, true, vec![0x00, 0x00, 0x00, T_BOOL, 0x01])], "a Read Attributes Response of the transaction (ZCL8 2.5.2)");
    assert_eq!(replies(&rig, ON_OFF, read), Vec::<Vec<u8>>::new(), "with Disable Default Response set, no Default Response");
    rig.stack.app_mut().heard.clear();
    let toggle = send(&mut rig, LEVEL, 0x02, &[0x00, 0x00, 0x00, 0x00]).seq();
    from(&mut rig, false, LEVEL, &[0x08, toggle, DEFAULT_RSP, 0x02, UNSUP_COMMAND]);
    assert_eq!(rig.stack.app().heard, [Heard::Sent, Heard::DefaultResponse(toggle, 0x02, Status::UNSUP_COMMAND)], "a Default Response of the transaction");
    assert_eq!(replies(&rig, LEVEL, toggle), Vec::<Vec<u8>>::new(), "answers no Default Response");
    rig.stack.app_mut().heard.clear();
    let write = send(&mut rig, ON_OFF, 0x41, &[]).seq();
    from(&mut rig, false, ON_OFF, &[0x08, write, WRITE_ATTRIBUTES_RSP, 0x00]);
    assert_eq!(rig.stack.app().heard, [Heard::Sent, Heard::Response(write, ON_OFF, WRITE_ATTRIBUTES_RSP, true, vec![0x00])]);
    assert_eq!(replies(&rig, ON_OFF, write), [vec![0x10, write, DEFAULT_RSP, WRITE_ATTRIBUTES_RSP, 0x00]], "one that asks for a Default Response gets SUCCESS, as one outside a transaction");
    from(&mut rig, false, ON_OFF, &[0x08, write, WRITE_ATTRIBUTES_RSP, 0x00]);
    assert_eq!(rig.stack.app().heard.len(), 2, "the same response again ends nothing more");
    assert_eq!(rig.stack.app().commands, [], "an answer is not a command");
}

#[cfg(feature = "zcl-client")]
#[test]
fn a_request_with_the_number_of_an_open_transaction_is_no_answer_to_it() {
    let mut rig = Rig::joined(Remote::default());
    let read = send(&mut rig, ON_OFF, 0x40, &[0x00, 0x00]).seq();
    for (cmd, payload, case) in REQUESTS {
        from(&mut rig, false, ON_OFF, &[[0x08, read, cmd].as_slice(), payload].concat());
        assert_eq!(replies(&rig, ON_OFF, read).last(), Some(&vec![0x10, read, DEFAULT_RSP, cmd, UNSUP_COMMAND]), "{case}: UNSUP_COMMAND, not SUCCESS");
    }
    for (cmd, payload) in [(REPORT_ATTRIBUTES, [0x00, 0x00, T_BOOL, 0x01].as_slice()), (WRITE_ATTRIBUTES_NO_RSP, &[0x00, 0x00, T_BOOL, 0x01])] {
        from(&mut rig, false, ON_OFF, &[[0x18, read, cmd].as_slice(), payload].concat());
    }
    assert_eq!(rig.stack.app().heard, [Heard::Sent], "nor a report or a write without response: the transaction stays open");
    from(&mut rig, false, ON_OFF, &[0x18, read, READ_ATTRIBUTES_RSP, 0x00, 0x00, 0x00, T_BOOL, 0x01]);
    assert_eq!(rig.stack.app().heard, [Heard::Sent, Heard::Response(read, ON_OFF, READ_ATTRIBUTES_RSP, true, vec![0x00, 0x00, 0x00, T_BOOL, 0x01])], "the real response still ends it");
}
