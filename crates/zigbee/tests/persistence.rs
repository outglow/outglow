use crate::sim::*;
use zigbee::stack::State;

const BASIC: u16 = 0x0000;

fn frame_counter(net: &Net, n: usize) -> u32 {
    let sent = net.sent_by(net.nodes[n].id, 0);
    let counters = sent.iter().filter_map(|mpdu| {
        let (mh, off) = zigbee::mac::Header::parse(mpdu)?;
        let payload = &mpdu[off..];
        let (h, hl) = zigbee::nwk::Header::parse(payload).filter(|_| mh.frame_type == zigbee::mac::FRAME_DATA)?;
        zigbee::nwk::parse_aux(payload, hl).filter(|_| h.security).map(|aux| aux.counter)
    });
    counters.max().expect("a secured frame sent")
}

fn aps_counters(net: &Net, n: usize, since: u32) -> Vec<u32> {
    net.nwk_sent_by(net.nodes[n].id, since)
        .into_iter()
        .filter(|(_, h, p)| h.dst == 0x0000 && p[0] & 0x20 != 0 && p[0] & 3 == 0)
        .map(|(_, _, p)| u32::from_le_bytes([p[9], p[10], p[11], p[12]]))
        .collect()
}

#[test]
fn frame_counters_used_past_the_stored_step_are_never_used_again_after_a_power_cut() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let t = net.now();
    for _ in 0..1100 {
        net.coord.zcl_encrypted(short, BASIC, 0x00, 0x00, &[0x00, 0x00]);
        net.run(4);
    }
    net.run(500);
    let before = aps_counters(&net, n, t);
    assert!(before.len() >= 1050, "{} secured answers", before.len());
    let last_aps = *before.last().unwrap();
    assert!(last_aps > 1024);
    let last_nwk = frame_counter(&net, n);
    assert!(last_nwk > 1100);
    net.power_cycle(n);
    net.run(3_000);
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    let t = net.now();
    net.coord.zcl_encrypted(short, BASIC, 0x00, 0x00, &[0x00, 0x00]);
    net.run(200);
    let after = aps_counters(&net, n, t);
    assert!(after[0] > last_aps, "APS frame counter {} after {last_aps}", after[0]);
    assert!(frame_counter(&net, n) > last_nwk);
}

#[cfg(feature = "router")]
#[test]
fn a_stack_made_in_place_comes_back_up_like_one_made_by_value() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let id = net.nodes[n].id;
    let mut slot = None;
    let made = zigbee::stack::Stack::new_in(&mut slot, SimHal { air: net.air.clone(), id, bx: Box::new(zigbee::BlackBox::EMPTY) }, IDENTITY);
    assert_eq!((made.state(), made.short_address(), made.pan_id()), (State::Up, short, PAN));
    net.nodes[n].stack = slot.take().unwrap();
    net.run(1_000);
    let seq = net.coord.zcl(short, BASIC, 0x00, 0x00, &[0x00, 0x00]);
    net.run(100);
    assert_eq!(net.coord.last_zcl(short, BASIC, 0x01).unwrap()[..3], [0x18, seq, 0x01]);
}

#[test]
fn a_stored_scene_with_the_light_off_comes_back_off_after_a_power_cycle() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    net.coord.zcl(short, 0x0006, 0x01, 0x01, &[]);
    net.run(100);
    net.coord.zcl(short, 0x0005, 0x01, 0x04, &[0x00, 0x00, 1]);
    net.run(100);
    net.coord.zcl(short, 0x0006, 0x01, 0x00, &[]);
    net.run(100);
    net.coord.zcl(short, 0x0005, 0x01, 0x04, &[0x00, 0x00, 2]);
    net.run(11_000);
    net.power_cycle(n);
    net.run(500);
    net.coord.zcl(short, 0x0005, 0x01, 0x05, &[0x00, 0x00, 1]);
    net.run(500);
    assert!(net.nodes[n].on);
    net.coord.zcl(short, 0x0005, 0x01, 0x05, &[0x00, 0x00, 2]);
    net.run(500);
    assert!(!net.nodes[n].on);
}
