use std::path::PathBuf;

use webemu::*;

const AWOX_MAC: usize = 0xF_F000;
const AWOX_COUNTER: usize = 0xC_F000;
const BARE_MAC: usize = 0x7_6000;
const POWER_CONFIG: u16 = 0x0001;

fn read(dir: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target").join(dir);
    Some((std::fs::read(dir.join("bulb-tc32.bin")).ok()?, std::fs::read(dir.join("bulb-tc32.elf")).ok()?))
}

fn bulb() -> Option<(Vec<u8>, Vec<u8>)> {
    let b = read("tc32");
    if b.is_none() {
        eprintln!("skipped: no bulb image, cargo xtask build");
    }
    b
}

fn sensor() -> Option<(Vec<u8>, Vec<u8>)> {
    let s = read("tc32-lilygo_t_zigbee-1.00-sensor");
    if s.is_none() {
        eprintln!("skipped: no sensor image, cargo xtask build --profile sensor");
    }
    s
}

fn added((bin, elf): &(Vec<u8>, Vec<u8>), mac_at: usize, counter_at: Option<usize>) -> (Vec<u8>, Added) {
    (bin.clone(), Added { shift: elf_shift(elf), idle: elf_idle(elf), counter_at, mac_at: Some(mac_at), fwlog: None })
}

fn world((bin, elf): &(Vec<u8>, Vec<u8>), mac_at: usize, at: (f64, f64)) -> Sim {
    let mut s = Sim::new(bin, Options { shift: elf_shift(elf), idle: elf_idle(elf), log_frames: false, ..Options::default() }).unwrap();
    s.set_mac(mac_at).unwrap();
    s.place(0, at.0, at.1).unwrap();
    s
}

fn add(s: &mut Sim, img: &(Vec<u8>, Vec<u8>), mac_at: usize, counter_at: Option<usize>, name: &str, at: (f64, f64)) -> usize {
    let (bin, a) = added(img, mac_at, counter_at);
    let i = s.add_device(&bin, name, a).unwrap();
    s.place(i, at.0, at.1).unwrap();
    i
}

fn node(s: &mut Sim, i: usize) -> [f64; NODE_STRIDE] {
    s.nodes_table()[i * NODE_STRIDE..(i + 1) * NODE_STRIDE].try_into().unwrap()
}

fn link(s: &mut Sim, a: usize, b: usize) -> [f64; LINK_STRIDE] {
    let t = s.links_table();
    (0..t[0] as usize).map(|k| &t[1 + k * LINK_STRIDE..1 + (k + 1) * LINK_STRIDE]).find(|l| l[0] == a as f64 && l[1] == b as f64).unwrap().try_into().unwrap()
}

fn until(s: &mut Sim, max_ms: f64, what: &str, cond: impl Fn(&Sim) -> bool) {
    let end = s.now() + max_ms;
    while !cond(s) && s.now() < end {
        s.run(100.0).unwrap();
    }
    assert!(cond(s), "{what} by {:.1} s", s.now() / 1000.0);
}

fn short(s: &Sim, i: usize) -> u16 {
    s.joined_of(i).unwrap().0
}

fn zcl_records(s: &mut Sim) -> Vec<(u8, Vec<u8>)> {
    let mut buf = Vec::new();
    s.take_records(&mut buf);
    let mut out = Vec::new();
    let mut at = BUF_HEAD_LEN;
    while at < buf.len() {
        let len = u16::from_le_bytes([buf[at + 2], buf[at + 3]]) as usize;
        if buf[at] == K_ZCL {
            out.push((buf[at + 1], buf[at + REC_HEAD_LEN..at + REC_HEAD_LEN + len].to_vec()));
        }
        at += REC_HEAD_LEN + len;
    }
    out
}

fn duty0(s: &mut Sim, i: usize) -> f64 {
    s.select(i).unwrap();
    s.observe()[O_DUTY]
}

#[test]
fn in_a_chain_the_far_bulb_joins_through_the_near_one_and_is_cut_off_while_it_has_no_power() {
    let Some(img) = bulb() else { return };
    let mut s = world(&img, AWOX_MAC, (10.0, 0.0));
    s.select(0).unwrap();
    s.set_counter_at(Some(AWOX_COUNTER)).unwrap();
    let b = add(&mut s, &img, AWOX_MAC, Some(AWOX_COUNTER), "B", (22.0, 0.0));
    assert_eq!(b, 2);
    assert_eq!(link(&mut s, 0, 1)[LINK[4].index], 2.0, "A is in the coordinator's reach");
    assert_eq!(link(&mut s, 0, 2)[LINK[4].index], 2.0, "B in A's");
    assert_eq!(link(&mut s, 1, 2)[LINK[4].index], 0.0, "B out of the coordinator's");

    until(&mut s, 20_000.0, "A joins the coordinator", |s| s.joined_of(0).is_some());
    let a_short = short(&s, 0);
    until(&mut s, 60_000.0, "B joins through A", |s| s.joined_of(b).is_some());
    let n = node(&mut s, b);
    assert_eq!(n[7], f64::from(a_short), "B's parent is A ({a_short:#06x})");
    assert_eq!((n[5], n[8]), (1.0, 1.0), "joined, a router");
    assert_eq!(node(&mut s, 0)[7], 0.0, "A's parent is the coordinator");
    let l = link(&mut s, 1, 2);
    assert_eq!((l[8], l[9]), (0.0, 0.0), "the coordinator and B never heard each other");
    assert!(link(&mut s, 0, 2)[8] > 0.0 && link(&mut s, 0, 2)[9] > 0.0, "A and B hear each other");

    s.run(3000.0).unwrap();
    s.select(b).unwrap();
    assert!(s.zcl(0x0006, 0x00, &[]));
    s.run(2000.0).unwrap();
    assert_eq!(duty0(&mut s, b), 0.0, "Off reaches B through A");
    assert!(duty0(&mut s, 0) > 0.5, "A stays on");
    s.select(b).unwrap();
    assert!(s.zcl(0x0006, 0x01, &[]));
    s.run(2000.0).unwrap();
    assert!(duty0(&mut s, b) > 0.5, "and On");
    zcl_records(&mut s);

    s.select(0).unwrap();
    s.power(false).unwrap();
    let sent = node(&mut s, b)[10];
    s.run(30_000.0).unwrap();
    assert!(node(&mut s, b)[10] > sent, "B goes on sending");
    assert_eq!(node(&mut s, b)[5], 1.0, "B keeps its network");
    s.select(b).unwrap();
    assert!(s.zcl(0x0006, 0x00, &[]));
    s.run(3000.0).unwrap();
    assert!(duty0(&mut s, b) > 0.5, "Off does not reach B without A");
    let l = link(&mut s, 1, 2);
    assert_eq!((l[8], l[9]), (0.0, 0.0), "nothing of B's reached the coordinator");

    s.select(0).unwrap();
    s.power(true).unwrap();
    s.run(15_000.0).unwrap();
    assert_eq!(s.joined_of(0).map(|j| j.0), Some(a_short), "A is back with its address");
    s.select(b).unwrap();
    for _ in 0..3 {
        assert!(s.zcl(0x0006, 0x00, &[]));
        s.run(3000.0).unwrap();
        if duty0(&mut s, b) == 0.0 {
            break;
        }
    }
    assert_eq!(duty0(&mut s, b), 0.0, "Off reaches B through A again");
}

#[test]
fn the_sensor_out_of_the_coordinators_reach_has_a_bulb_for_parent_and_moves_to_the_other_when_it_goes() {
    let (Some(bulb), Some(sensor)) = (bulb(), sensor()) else { return };
    let mut s = world(&bulb, AWOX_MAC, (10.0, 0.0));
    let b = add(&mut s, &bulb, AWOX_MAC, None, "B", (8.0, -7.0));
    until(&mut s, 30_000.0, "both bulbs join", |s| s.joined_of(0).is_some() && s.joined_of(b).is_some());
    let sn = add(&mut s, &sensor, BARE_MAC, None, "sensor", (16.0, 0.0));
    assert_eq!(link(&mut s, 1, sn)[4], 0.0, "the sensor is out of the coordinator's reach");
    until(&mut s, 60_000.0, "the sensor joins", |s| s.joined_of(sn).is_some());
    s.run(5000.0).unwrap();
    let parent = node(&mut s, sn)[7];
    let bulbs = [f64::from(short(&s, 0)), f64::from(short(&s, b))];
    assert!(bulbs.contains(&parent), "the sensor's parent {parent} is a bulb {bulbs:?}");
    assert_eq!(node(&mut s, sn)[8], 0.0, "the sensor is an end device");
    let (p, other) = if parent == bulbs[0] { (0, b) } else { (b, 0) };

    zcl_records(&mut s);
    s.select(sn).unwrap();
    assert!(s.zcl_to(To::Endpoint(1), POWER_CONFIG, 0x00, &[0x21, 0x00], None, true).is_some());
    s.run(8000.0).unwrap();
    let answers: Vec<Vec<u8>> = zcl_records(&mut s)
        .into_iter()
        .filter(|(i, z)| *i as usize == sn && u16::from_le_bytes([z[4], z[5]]) == POWER_CONFIG && z[10] == 0x01)
        .map(|(_, z)| z[ZCL_LEN..].to_vec())
        .collect();
    assert_eq!(answers, [vec![0x21, 0x00, 0x00, 0x20, 200]], "BatteryPercentageRemaining 100 %, the 3.3 V its ADC reads");

    s.select(p).unwrap();
    s.power(false).unwrap();
    let to = f64::from(short(&s, other));
    let to = to as u16;
    until(&mut s, 120_000.0, "the sensor moves to the other bulb", |s| s.joined_of(sn).is_some() && s.parent(sn) == Some(to));
}

#[test]
fn scripted_nodes_are_in_the_network_poll_and_send_their_link_status() {
    let Some(img) = bulb() else { return };
    let mut s = world(&img, AWOX_MAC, (5.0, 0.0));
    let r = s.add_scripted(N_ROUTER, "router").unwrap();
    let e = s.add_scripted(N_SLEEPY, "sleeper").unwrap();
    let far = s.add_scripted(N_END_DEVICE, "far").unwrap();
    s.place(r, 3.0, 3.0).unwrap();
    s.place(e, -3.0, 2.0).unwrap();
    s.place(far, 60.0, 0.0).unwrap();
    until(&mut s, 20_000.0, "the bulb joins", |s| s.joined_of(0).is_some());
    s.run(40_000.0 - s.now()).unwrap();
    let (nr, ne) = (node(&mut s, r), node(&mut s, e));
    assert_eq!((nr[1], nr[5], nr[6], nr[8]), (f64::from(N_ROUTER), 1.0, f64::from(SCRIPTED_SHORT), 1.0));
    assert_eq!((ne[1], ne[6], ne[7], ne[8]), (f64::from(N_SLEEPY), f64::from(SCRIPTED_SHORT + 1), 0.0, 0.0));
    assert!(nr[10] >= 2.0, "the router sent its Link Status: {}", nr[10]);
    assert!(ne[10] >= 5.0, "the sleepy end device polls every 7.5 s: {}", ne[10]);
    assert!(link(&mut s, 1, e)[8] >= 5.0, "and the coordinator hears it");
    assert!(link(&mut s, 0, r)[8] >= 2.0, "the bulb hears the router");
    assert_eq!(link(&mut s, 1, far)[8], 0.0, "nobody hears the far one");
    s.remove(r).unwrap();
    let sent = node(&mut s, r)[10];
    s.run(31_000.0).unwrap();
    assert_eq!(node(&mut s, r)[0], 0.0);
    assert!(node(&mut s, r)[10] - sent <= 2.0, "a removed router sends no more Link Status that anyone hears");
    assert!(s.remove(1).is_err(), "the coordinator stays");
    assert!(s.select(r).is_err(), "only a chip is selected");
}

fn chain_frames(seed: u32) -> Vec<u8> {
    let img = bulb().unwrap();
    let mut s = world(&img, AWOX_MAC, (10.0, 0.0));
    s.set_walls(3.0).unwrap();
    add(&mut s, &img, AWOX_MAC, None, "B", (19.0, 0.0));
    s.set_seed(seed);
    s.run(15_000.0).unwrap();
    let mut out = Vec::new();
    s.pcap.pcap_into(&mut out);
    out
}

#[test]
fn the_same_world_from_the_same_seed_sends_the_same_frames() {
    if bulb().is_none() {
        return;
    }
    let a = chain_frames(7);
    assert!(a.len() > 2000, "{} B of frames", a.len());
    assert_eq!(a, chain_frames(7), "the same frames from the same seed");
}
