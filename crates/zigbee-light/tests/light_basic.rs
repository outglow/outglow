use crate::sim::*;
use zigbee::stack::basic::PowerSource;

const BASIC: u16 = 0x0000;

#[test]
fn the_bulb_still_reads_as_mains_powered() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let seq = net.coord.zcl(short, BASIC, 0x00, 0x00, &[0x07, 0x00, 0x08, 0x00, 0x09, 0x00]);
    net.run(100);
    assert_eq!(net.coord.last_zcl(short, BASIC, 0x01), Some(vec![0x18, seq, 0x01, 0x07, 0x00, 0x00, 0x30, 0x01, 0x08, 0x00, 0x00, 0x30, 0x00, 0x09, 0x00, 0x00, 0x30, 0x05]));
    let info = net.nodes[n].stack.basic().unwrap();
    assert_eq!((info.power_source, info.backup_battery, info.device_class, info.device_type), (PowerSource::Mains, false, 0x00, 0x05));
}
