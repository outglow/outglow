use crate::sim::*;
use zigbee::hal::NvItem;
use zigbee::mac::Role;
use zigbee::stack::{counter_step, State, LIFETIME_COLD_STARTS};

const BASIC: u16 = 0x0000;
const READ: u8 = 0x00;
const READ_RESPONSE: u8 = 0x01;
const COUNTERS: u8 = NvItem::Counters as u8;
const SECURED_A_DAY: u64 = 1_000;
const COLD_STARTS_A_YEAR: u64 = 12;
const WRITES_A_YEAR_MAX: u64 = 1_000;

fn nwk_counters(net: &Net, n: usize, since: u32) -> Vec<u32> {
    let sent = net.sent_by(net.nodes[n].id, since);
    sent.iter()
        .filter_map(|mpdu| {
            let (mh, off) = zigbee::mac::Header::parse(mpdu)?;
            let payload = &mpdu[off..];
            let (h, hl) = zigbee::nwk::Header::parse(payload).filter(|_| mh.frame_type == zigbee::mac::FRAME_DATA)?;
            zigbee::nwk::parse_aux(payload, hl).filter(|_| h.security).map(|aux| aux.counter)
        })
        .collect()
}

fn aps_counters(net: &Net, n: usize, since: u32) -> Vec<u32> {
    net.nwk_sent_by(net.nodes[n].id, since)
        .into_iter()
        .filter(|(_, h, p)| h.dst == 0x0000 && p[0] & 0x20 != 0 && p[0] & 1 == 0)
        .map(|(_, _, p)| u32::from_le_bytes([p[9], p[10], p[11], p[12]]))
        .collect()
}

fn set_counters(net: &mut Net, n: usize, nwk: u32, aps: u32) {
    let id = net.nodes[n].id;
    let mut record = nwk.to_le_bytes().to_vec();
    record.extend_from_slice(&aps.to_le_bytes());
    net.air.borrow_mut().ports[id].nv.insert(COUNTERS, record);
    net.power_cycle(n);
    net.run_until(10_000, "back on its network", |net| net.nodes[n].stack.state() == State::Up);
    net.run(1_000);
}

fn read_basic(net: &mut Net, short: u16, aps_secured: bool) -> bool {
    let seq = match aps_secured {
        true => net.coord.zcl_encrypted(short, BASIC, 0x00, READ, &[0x00, 0x00]),
        false => net.coord.zcl(short, BASIC, 0x00, READ, &[0x00, 0x00]),
    };
    net.run(200);
    net.coord.last_zcl(short, BASIC, READ_RESPONSE).is_some_and(|f| f[1] == seq)
}

#[test]
fn a_frame_with_the_last_counter_value_is_refused() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    net.coord.fc = 0xFFFF_FFFE;
    assert!(read_basic(&mut net, short, false), "R22 4.3.1.2: 2^32 - 2 is a counter like any other");
    assert_eq!(net.coord.fc, u32::MAX);
    assert!(!read_basic(&mut net, short, false), "R22 4.3.1.2 step 1: a received NWK frame counter of 2^32 - 1 fails");
    net.coord.fc = 0;
    assert!(!read_basic(&mut net, short, false), "and the floor did not wrap to 0 on it");
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    net.coord.aps_fc = 0xFFFF_FFFE;
    assert!(read_basic(&mut net, short, true), "the APS counter 2^32 - 2 of the Trust Center is taken");
    assert!(!read_basic(&mut net, short, true), "R22 4.4.1.2 with 4.3.1.2 step 1: the APS frame counter 2^32 - 1 fails");
    net.coord.aps_fc = 0;
    assert!(!read_basic(&mut net, short, true), "and the floor did not wrap to 0 on it");
}

#[test]
fn an_aps_command_of_the_trust_center_with_the_last_counter_value_is_refused() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    let ext = net.air.borrow().ports[net.nodes[n].id].ext;
    let link = net.coord.device(short).unwrap().tclk;
    let mut remove = vec![0x07];
    remove.extend_from_slice(&ext.to_le_bytes());
    net.coord.permit_join = false;
    net.coord.aps_fc = u32::MAX;
    let aps = net.coord.aps_command(&link, 0, &remove);
    net.coord.nwk_data(short, &aps);
    net.run(2_000);
    assert_eq!(net.nodes[n].stack.state(), State::Up, "R22 4.4.1.2 with 4.3.1.2 step 1: a Remove Device under the APS frame counter 2^32 - 1 fails");
    net.coord.aps_fc = 0xFFFF_FFFE;
    let aps = net.coord.aps_command(&link, 0, &remove);
    net.coord.nwk_data(short, &aps);
    net.run(2_000);
    assert_ne!(net.nodes[n].stack.state(), State::Up, "the same command under 2^32 - 2 is taken");
}

#[test]
fn the_bound_reserved_at_a_start_within_a_step_of_the_end_is_the_end_and_does_not_wrap() {
    let mut net = Net::new();
    let n = net.join_node();
    let id = net.nodes[n].id;
    let step = counter_step(IDENTITY.role);
    let (nwk, aps) = (u32::MAX - step + 1, u32::MAX - 1);
    net.air.borrow_mut().ports[id].nv.insert(COUNTERS, [nwk.to_le_bytes(), aps.to_le_bytes()].concat());
    net.power_cycle(n);
    let stored = net.air.borrow().ports[id].nv[&COUNTERS].clone();
    let bound = |at: usize| u32::from_le_bytes(stored[at..at + 4].try_into().unwrap());
    assert_eq!((bound(0), bound(4)), (u32::MAX, u32::MAX), "R22 4.3.1.1: the bound written at the start saturates for both counters, so no counter after a power cut can be one used before");
}

#[test]
fn the_counter_stops_before_wrapping() {
    let mut net = Net::new();
    let n = net.join_node();
    let t = net.now();
    set_counters(&mut net, n, 0xFFFF_FFF0, 0x10);
    let short = net.nodes[n].short();
    for _ in 0..20 {
        read_basic(&mut net, short, false);
    }
    let sent: Vec<u32> = nwk_counters(&net, n, t).into_iter().skip_while(|c| *c < 0x8000_0000).collect();
    assert_eq!(sent.first(), Some(&0xFFFF_FFF0), "the stored bound is the next counter after a start");
    assert_eq!(sent.last(), Some(&0xFFFF_FFFE), "R22 4.3.1.1 step 1: 2^32 - 1 is never sent");
    assert!(sent.windows(2).all(|w| w[1] == w[0] + 1), "each used once: {sent:x?}");
    assert!(net.nodes[n].stack.counters_held(), "the application can tell that the node sends no secured frame any more");
    let stored = u32::from_le_bytes(net.air.borrow().ports[net.nodes[n].id].nv[&COUNTERS][..4].try_into().unwrap());
    assert_eq!(stored, u32::MAX, "the bound saturates instead of wrapping to a small number");
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    set_counters(&mut net, n, 0x10_0000, 0xFFFF_FFFC);
    let t = net.now();
    for _ in 0..6 {
        net.coord.zcl_encrypted(short, BASIC, 0x00, READ, &[0x00, 0x00]);
        net.run(200);
    }
    assert_eq!(aps_counters(&net, n, t), [0xFFFF_FFFC, 0xFFFF_FFFD, 0xFFFF_FFFE], "the APS acknowledgement and the answer of the first read, the acknowledgement of the second, then no APS-secured frame");
    assert!(net.nodes[n].stack.counters_held());
    assert!(read_basic(&mut net, short, false), "frames without APS security still go out");
}

#[test]
fn leaving_and_joining_another_network_keeps_counting_up() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    for _ in 0..20 {
        read_basic(&mut net, short, true);
    }
    let (nwk, aps) = (*nwk_counters(&net, n, 0).last().unwrap(), *aps_counters(&net, n, 0).last().unwrap());
    net.nodes[n].stack.leave();
    net.run(10);
    assert_eq!(net.nodes[n].stack.state(), State::Down);
    assert!(net.air.borrow().ports[net.nodes[n].id].nv.contains_key(&COUNTERS), "R22 4.3.4, BDB 9: the counters survive the reset");
    net.coord.set_pan(0x2B3C);
    let t = net.now();
    net.run_until(60_000, "joined again", |net| net.nodes[n].stack.state() == State::Up && net.nodes[n].stack.pan_id() == 0x2B3C);
    let short = net.nodes[n].short();
    read_basic(&mut net, short, true);
    assert!(nwk_counters(&net, n, t).first().is_some_and(|c| *c > nwk), "the NWK counter goes on in the other network");
    assert!(aps_counters(&net, n, t).first().is_some_and(|c| *c > aps), "the APS one too");
}

#[test]
fn a_switch_key_above_half_the_range_does_not_set_the_counter_back() {
    let mut net = Net::new();
    let n = net.join_node();
    let short = net.nodes[n].short();
    set_counters(&mut net, n, 0x8000_1000, 0x10);
    let before = nwk_counters(&net, n, 0).into_iter().max().unwrap();
    assert!(before > 0x8000_0000);
    let key = [0x5A; 16];
    let ext = net.air.borrow().ports[net.nodes[n].id].ext;
    net.coord.transport_network_key(short, ext, &key, 1, true);
    net.run(100);
    net.coord.switch_key(1);
    net.coord.use_key(&key, 1, true);
    net.run(100);
    let t = net.now();
    assert!(read_basic(&mut net, short, false), "the new key in use");
    let after = nwk_counters(&net, n, t);
    assert!(after.first().is_some_and(|c| *c > before), "R22 4.3.4 allows a reset here, the stack keeps counting (one counter for every key): {after:x?}");
}

#[test]
fn the_budget_for_the_reference_profile_holds() {
    let sleepy = Role::EndDevice { rx_on_when_idle: false };
    let step = counter_step(sleepy) as u64;
    let spent_by_starts = step * LIFETIME_COLD_STARTS as u64;
    let a_year = SECURED_A_DAY * 365 + COLD_STARTS_A_YEAR * step;
    let years = ((1u64 << 32) - 1 - spent_by_starts) / a_year;
    assert!(years > 10, "a sensor of {SECURED_A_DAY} secured frames a day and {COLD_STARTS_A_YEAR} cold starts a year wraps its counter after {years} years");
    let writes = SECURED_A_DAY * 365 / step + 1 + COLD_STARTS_A_YEAR;
    assert!(writes < WRITES_A_YEAR_MAX, "{writes} writes of the record Counters a year");
}
