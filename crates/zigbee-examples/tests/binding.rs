use crate::*;
use zigbee_examples::plug::*;
use zigbee_sim::COORD_EXT;

const MGMT_BIND_REQ: u16 = 0x0033;
const CONFIGURE_REPORTING: u8 = 0x06;
const CONFIGURE_REPORTING_RSP: u8 = 0x07;
const SUCCESS: u8 = 0x00;
const T_U16: u8 = 0x21;

fn table(net: &mut Net, short: u16) -> Vec<(u64, u8, u16, u64)> {
    let rsp = zdo(net, short, MGMT_BIND_REQ, &[0]);
    assert_eq!(rsp[0], SUCCESS);
    rsp[4..]
        .chunks(21)
        .take(rsp[3] as usize)
        .map(|e| (u64::from_le_bytes(e[..8].try_into().unwrap()), e[8], u16::from_le_bytes([e[9], e[10]]), u64::from_le_bytes(e[12..20].try_into().unwrap())))
        .collect()
}

#[test]
fn bindings_of_the_plugs_clusters_are_kept_and_listed() {
    let (mut net, n, short) = joined();
    let plug = ext(&net, n);
    assert_eq!(bind(&mut net, n, ON_OFF), SUCCESS);
    assert_eq!(bind(&mut net, n, ELECTRICAL_MEASUREMENT), SUCCESS);
    assert_eq!(table(&mut net, short), [(plug, ENDPOINT, ON_OFF, COORD_EXT), (plug, ENDPOINT, ELECTRICAL_MEASUREMENT, COORD_EXT)]);
    let unbound = zdo(&mut net, short, UNBIND_REQ, &bind_payload(plug, ON_OFF));
    assert_eq!(unbound, [SUCCESS]);
    assert_eq!(table(&mut net, short), [(plug, ENDPOINT, ELECTRICAL_MEASUREMENT, COORD_EXT)]);
}

#[test]
fn a_report_goes_to_the_bindings_of_its_cluster_only_while_there_is_one() {
    let (mut net, n, short) = joined();
    let plug = ext(&net, n);
    assert_eq!(bind(&mut net, n, ON_OFF), SUCCESS);
    let since = net.coord.zcl_rx.len();
    net.nodes[n].stack.with_app(|plug, cx| plug.switch(cx, true));
    net.run(500);
    assert_eq!(reports(&net, short, ON_OFF, since).len(), 1);
    zdo(&mut net, short, UNBIND_REQ, &bind_payload(plug, ON_OFF));
    let since = net.coord.zcl_rx.len();
    net.nodes[n].stack.with_app(|plug, cx| plug.switch(cx, false));
    net.run(5_000);
    assert!(reports(&net, short, ON_OFF, since).is_empty(), "no binding, no report (ZCL8 2.5.11.2)");
}

#[test]
fn a_measurement_without_a_default_report_is_reported_once_configured() {
    let (mut net, n, short) = joined();
    net.nodes[n].stack.with_app(|plug, cx| plug.switch(cx, true));
    measure(&mut net, n, KETTLE);
    assert_eq!(bind(&mut net, n, ELECTRICAL_MEASUREMENT), SUCCESS);
    let config = [0x00, 0x05, 0x05, T_U16, 5, 0, 60, 0, 3, 0];
    let rsp = ask(&mut net, short, ELECTRICAL_MEASUREMENT, ZCL_GLOBAL, CONFIGURE_REPORTING, &config);
    assert_eq!(rsp, [0x18, CONFIGURE_REPORTING_RSP, SUCCESS], "RMSVoltage, 5 s to 60 s, by 3 V");
    net.run(10_000);
    let since = net.coord.zcl_rx.len();
    let voltage = |net: &Net, since| power_reports(net, short, since).into_iter().filter(|r| r[..2] == [0x05, 0x05]).collect::<Vec<_>>();
    measure(&mut net, n, Reading { volts: 232, ..KETTLE });
    net.run(6_000);
    assert!(voltage(&net, since).is_empty(), "2 V is below the change configured");
    measure(&mut net, n, Reading { volts: 226, ..KETTLE });
    net.run(6_000);
    assert_eq!(voltage(&net, since), [vec![0x05, 0x05, T_U16, 226, 0]]);
}
