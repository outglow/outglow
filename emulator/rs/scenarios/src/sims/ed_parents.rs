use super::addr_conflict::{bulb_node, Net, Node0};
use super::{node_of, Firmware, SimCtx, SimDef};
use crate::air::NodeId;
use crate::coord::{Coord, NWK_KEY};
use crate::image::Image;
use crate::session::{CapFrame, R};

pub fn defs() -> Vec<SimDef> {
    vec![
        SimDef { name: "ed_join", doc: "the sensor image joins through a bulb (Rust, or the C or stock firmware with --firmware): association, the network key, Device_annce through its parent, the Trust Center link key and its End Device Timeout Request", run: ed_join },
        SimDef { name: "ed_poll", doc: "the sensor image polls a bulb for a frame the coordinator sends it: the ACK with frame pending, how long after it the bulb hands the frame over (the receive window of ED-08), and the answer back", run: ed_poll },
        SimDef { name: "ed_parent_lost", doc: "the sensor image's parent bulb loses its power: three unanswered polls, a Rejoin Request to the other bulb (with or without its IEEE address, ED-09), and the sensor reached through it", run: ed_parent_lost },
        SimDef { name: "ed_forgotten", doc: "the sensor image's parent bulb restarts from the flash it had before the sensor joined: how it treats a poll from a child it does not know (ED-10), and the sensor back under it", run: ed_forgotten },
    ]
}

const PARENT: &str = "stock/stock-dimm.bin";
const P1_EXT: u64 = 0xa4c1380000000e11;
const P2_EXT: u64 = 0xa4c1380000000e12;
const SENSOR_AFTER_MS: f64 = 20_000.0;
const POLL_MS: f64 = 5_000.0;
const JOIN_MS: f64 = 120_000.0;
const BASIC: u16 = 0x0000;
const READ_RSP: u8 = 0x01;
const DATA_REQUEST: u8 = 0x04;
const TIMEOUT_REQUEST: u8 = 0x0B;
const TIMEOUT_RESPONSE: u8 = 0x0C;
const REJOIN_REQUEST: u8 = 0x06;
const REJOIN_RESPONSE: u8 = 0x07;
const LEAVE: u8 = 0x04;
const DEVICE_ANNCE: u16 = 0x0013;
const MGMT_LEAVE: u16 = 0x0034;
const LOST_MS: f64 = 60_000.0;
const BACK_MS: f64 = 180_000.0;

struct Pair {
    net: Net,
    sensor: NodeId,
    parents: Vec<(NodeId, String)>,
    fw: &'static str,
}

fn parent_image(cx: &SimCtx) -> Image {
    cx.image("parent", PARENT)
}

fn sensor_image(cx: &SimCtx) -> Image {
    cx.image("sensor", super::sleepy_sensor::IMAGE)
}

fn mac_dst(f: &CapFrame) -> Option<u64> {
    f.mac.as_ref().and_then(|m| m.dst)
}

fn from(f: &CapFrame, who: NodeId) -> bool {
    f.who == who
}

fn the_pair(cx: &mut SimCtx, parents: usize) -> R<Option<Pair>> {
    let img = parent_image(cx);
    let sensor = sensor_image(cx);
    if !img.path.exists() || !sensor.path.exists() {
        cx.say(&format!("missing: {} or {}", super::util::rel(&img), super::util::rel(&sensor)));
        return Ok(None);
    }
    let fw = Firmware::of(&img);
    cx.say(&format!("== parent: {fw} ({}); end device: the sensor image ({})", super::util::rel(&img), super::util::rel(&sensor)));
    let first = bulb_node(&img, cx.cpi, "P1", P1_EXT)?;
    let mut net = Net::new(first, Coord::new(11, NWK_KEY), cx.verbose > 1);
    let mut ids = vec![(NodeId::Dut, "P1".to_string())];
    if parents > 1 {
        let id = net.add_bulb(bulb_node(&img, cx.cpi, "P2", P2_EXT)?, 1_500.0);
        ids.push((id, "P2".into()));
    }
    let node = node_of(&sensor, cx.cpi)?;
    let sid = net.add_bulb(Node0 { node, name: "S".into(), ext: 0 }, SENSOR_AFTER_MS);
    net.out_of_range(sid, NodeId::Coord, true);
    let ok = net.run_until(SENSOR_AFTER_MS - 1_000.0, |n| n.bulbs.iter().take(parents).all(|b| n.short_of_bulb(&b.name).is_some()))?;
    cx.check(net.now(), &format!("the {fw} bulbs join the coordinator before the sensor starts"), ok, "");
    if !ok {
        return Ok(None);
    }
    net.s.w.coord.permit_joining(&mut net.s.w.air, 254);
    Ok(Some(Pair { net, sensor: sid, parents: ids, fw }))
}

impl Pair {
    fn sensor_ext(&self) -> Option<u64> {
        self.net.bulb("S").ext
    }

    fn sensor_short(&self) -> Option<u16> {
        self.net.short_of_bulb("S")
    }

    fn joined(&mut self) -> R<bool> {
        let s = self.sensor;
        self.net.run_until(JOIN_MS, |n| {
            let ext = n.bulb("S").ext;
            ext.is_some_and(|e| n.s.w.coord.devices.iter().any(|d| d.ext == e && d.announced)) && n.s.w.coord.has_event("verify-key") && n.cap.iter().any(|f| from(f, s) && f.mac_cmd() == Some(DATA_REQUEST))
        })
    }

    fn parent_now(&self, since: usize) -> Option<(NodeId, String)> {
        let polls: Vec<&CapFrame> = self.net.cap[since..].iter().filter(|f| from(f, self.sensor) && f.mac_cmd() == Some(DATA_REQUEST)).collect();
        let to = polls.last().and_then(|f| mac_dst(f))?;
        self.parents.iter().find(|(id, name)| self.net.short_of_bulb(name).map(|s| s as u64) == Some(to) && *id != self.sensor).cloned()
    }

    fn read_basic(&mut self, within: f64) -> R<Option<f64>> {
        let Some(short) = self.sensor_short() else { return Ok(None) };
        let n0 = self.net.s.w.coord.zcl_rsp.len();
        let t0 = self.net.now();
        let w = &mut self.net.s.w;
        w.coord.read_attrs(&mut w.air, short, 1, BASIC, &[0x0000]);
        let ok = self.net.run_until(within, |n| n.s.w.coord.zcl_rsp[n0..].iter().any(|r| r.src == short && r.cluster == BASIC && r.cmd == Some(READ_RSP)))?;
        Ok(ok.then(|| self.net.now() - t0))
    }
}

fn dump(cx: &mut SimCtx, net: &Net, mark: usize) {
    for f in net.cap[mark..].iter().filter(|f| f.mac.as_ref().is_some_and(|m| m.ty != 2) && f.nwk_cmd() != Some(0x08)).take(80) {
        cx.say(&format!("   {:9.3} {}", f.t0 / 1000.0, f.brief()));
    }
}

fn nwk_cmds(net: &Net, since: usize, who: NodeId, cmd: u8) -> Vec<CapFrame> {
    net.cap[since..].iter().filter(|f| from(f, who) && f.nwk_cmd() == Some(cmd)).cloned().collect()
}

fn payload(f: &CapFrame) -> Vec<u8> {
    f.nwk.as_ref().and_then(|n| n.payload.clone()).unwrap_or_default()
}

fn ed_join(cx: &mut SimCtx) -> R<()> {
    let Some(mut p) = the_pair(cx, 1)? else { return Ok(()) };
    let joined = p.joined()?;
    let s = p.sensor;
    let assoc = p.net.cap.iter().filter(|f| from(f, s) && f.mac_cmd() == Some(0x01)).count();
    cx.check(p.net.now(), "ED-JOIN: the sensor, out of the coordinator's range, associates with the bulb, gets the network key, announces itself and verifies its Trust Center link key (R22 3.6.1.4.1, BDB 3.0.1 10.2)", joined,
             &format!("{assoc} Association Requests, the sensor {:x?} at {:x?}", p.sensor_ext(), p.sensor_short()));
    if !joined {
        return Ok(());
    }
    let annced = p.net.cap.iter().any(|f| f.who == NodeId::Dut && f.zdo().is_some_and(|z| z.cluster == DEVICE_ANNCE && z.payload.get(..2) == p.sensor_short().map(|s| s.to_le_bytes().to_vec()).as_deref()));
    cx.check(p.net.now(), "ED-BCAST: the bulb passes the sensor's Device_annce on (R22 3.6.5: a broadcast an end device hands its parent)", annced, "");
    p.net.run(10_000.0)?;
    let asked = nwk_cmds(&p.net, 0, s, TIMEOUT_REQUEST);
    let answered = nwk_cmds(&p.net, 0, NodeId::Dut, TIMEOUT_RESPONSE);
    let info = answered.last().map(payload);
    cx.say(&format!("measured: {} End Device Timeout Requests ({:x?}), answers {:x?}", asked.len(), asked.iter().map(payload).collect::<Vec<_>>(), answered.iter().map(payload).collect::<Vec<_>>()));
    let ok = !asked.is_empty() && info.as_ref().is_some_and(|i| i.len() >= 3 && i[1] == 0x00);
    let detail = match &info {
        Some(i) => format!("status {:#04x}, Parent Information {:#04x}", i.get(1).copied().unwrap_or(0xFF), i.get(2).copied().unwrap_or(0xFF)),
        None => "no answer".to_string(),
    };
    cx.check(p.net.now(), "ED-TMO: the sensor asks its parent for its timeout and the parent answers SUCCESS (R22 3.4.11, 3.4.12, 3.6.10.2)", ok, &detail);
    let reached = p.read_basic(POLL_MS + 3_000.0)?;
    cx.check(p.net.now(), "ED-POLL: the coordinator reaches the sleeping sensor through the bulb", reached.is_some(), &format!("answered after {:?} ms", reached.map(|t| t.round())));
    Ok(())
}

fn ed_poll(cx: &mut SimCtx) -> R<()> {
    let Some(mut p) = the_pair(cx, 1)? else { return Ok(()) };
    if !p.joined()? {
        cx.check(p.net.now(), "the sensor joins through the bulb", false, "");
        return Ok(());
    }
    p.net.run(30_000.0)?;
    let s = p.sensor;
    let mut gaps = vec![];
    let mut answered = 0;
    for _ in 0..5 {
        let mark = p.net.cap.len();
        if p.read_basic(POLL_MS + 3_000.0)?.is_some() {
            answered += 1;
        }
        let cap = &p.net.cap[mark..];
        let short = p.sensor_short().unwrap_or(0xFFFF) as u64;
        for (k, f) in cap.iter().enumerate().filter(|(_, f)| from(f, s) && f.mac_cmd() == Some(DATA_REQUEST)) {
            let seq = f.mac.as_ref().map(|m| m.seq);
            let ack = cap[k + 1..].iter().find(|a| a.who == NodeId::Dut && a.mac.as_ref().is_some_and(|m| m.ty == 2 && Some(m.seq) == seq));
            let Some(ack) = ack.filter(|a| a.mac.as_ref().is_some_and(|m| m.pending)) else { continue };
            let data = cap[k + 1..].iter().find(|d| d.who == NodeId::Dut && d.mac.as_ref().is_some_and(|m| m.ty == 1 && m.dst == Some(short)));
            if let Some(d) = data {
                gaps.push(d.t0 - ack.t1);
            }
        }
        p.net.run(2_000.0)?;
    }
    let worst = gaps.iter().copied().fold(0.0, f64::max);
    cx.say(&format!("measured: from the end of the ACK with frame pending to the start of the bulb's frame {:.3?} ms", gaps));
    cx.check(p.net.now(), "ED-POLL: every read reaches the sensor at its poll and is answered (IEEE 802.15.4 7.5.6.3, R22 3.6.2)", answered == 5, &format!("{answered} of 5"));
    cx.check(p.net.now(), "ED-POLL: the bulb hands the frame over inside the sensor's receive window of 50 ms (ED-08)", !gaps.is_empty() && worst < 50.0, &format!("the longest {worst:.3} ms"));
    Ok(())
}

fn ed_parent_lost(cx: &mut SimCtx) -> R<()> {
    let Some(mut p) = the_pair(cx, 2)? else { return Ok(()) };
    if !p.joined()? {
        cx.check(p.net.now(), "the sensor joins through a bulb", false, "");
        return Ok(());
    }
    p.net.run(30_000.0)?;
    let Some((pid, pname)) = p.parent_now(0) else {
        cx.check(p.net.now(), "the sensor polls one of the bulbs", false, "");
        return Ok(());
    };
    let other = p.parents.iter().find(|q| q.0 != pid).cloned().unwrap();
    cx.say(&format!("-- the sensor's parent is {pname}; {pname} loses its power"));
    let mark = p.net.cap.len();
    p.net.power_off(&pname);
    let s = p.sensor;
    let moved = p.net.run_until(LOST_MS + BACK_MS, |n| {
        let polls: Vec<&CapFrame> = n.cap[mark..].iter().filter(|f| from(f, s) && f.mac_cmd() == Some(DATA_REQUEST)).collect();
        polls.last().is_some_and(|f| mac_dst(f) == n.short_of_bulb(&other.1).map(|x| x as u64)) && n.cap[mark..].iter().any(|f| f.who == other.0 && f.nwk_cmd() == Some(REJOIN_RESPONSE))
    })?;
    let rejoins = nwk_cmds(&p.net, mark, s, REJOIN_REQUEST);
    let with_ieee: Vec<bool> = rejoins.iter().map(|f| f.nwk.as_ref().is_some_and(|n| n.dst_ieee.is_some())).collect();
    cx.say(&format!("measured: {} Rejoin Requests, with the destination's IEEE address {with_ieee:?}", rejoins.len()));
    cx.check(p.net.now(), &format!("ED-REJOIN: after its polls go unanswered the sensor rejoins through {} (R22 3.6.1.4.2, 3.6.2.3)", other.1), moved, "");
    if let (Some(short), Some(via)) = (p.sensor_short(), p.net.short_of_bulb(&other.1)) {
        p.net.s.w.coord.st.via.insert(short, via);
    }
    let mark = p.net.cap.len();
    let reached = p.read_basic(POLL_MS + 5_000.0)?;
    if !cx.check(p.net.now(), &format!("ED-REJOIN: the coordinator reaches the sensor through {}", other.1), reached.is_some(), "") {
        dump(cx, &p.net, mark);
    }
    Ok(())
}

fn ed_forgotten(cx: &mut SimCtx) -> R<()> {
    let Some(mut p) = the_pair(cx, 1)? else { return Ok(()) };
    let wait = SENSOR_AFTER_MS - 200.0 - p.net.now();
    p.net.run(wait)?;
    let before = p.net.s.w.node(NodeId::Dut).m.flash.mem.to_vec();
    if !p.joined()? {
        cx.check(p.net.now(), "the sensor joins through the bulb", false, "");
        return Ok(());
    }
    p.net.run(30_000.0)?;
    cx.say("-- the bulb restarts from the flash it had before the sensor joined");
    p.net.power_off("P1");
    p.net.bulbs[0].off = Some(before);
    p.net.power_on("P1")?;
    let mark = p.net.cap.len();
    let s = p.sensor;
    let back = p.net.run_until(BACK_MS, |n| n.cap[mark..].iter().any(|f| f.who == NodeId::Dut && f.nwk_cmd() == Some(REJOIN_RESPONSE)))?;
    if p.net.cap[mark..].iter().any(|f| f.who == NodeId::Dut && f.mac_cmd() == Some(0x01)) {
        cx.say("note: the bulb associated anew after the restart: the flash of the time did not hold its network yet");
    }
    let leaves: Vec<String> = p.net.cap[mark..].iter().filter(|f| f.who == NodeId::Dut && (f.nwk_cmd() == Some(LEAVE) || f.zdo().is_some_and(|z| z.cluster == MGMT_LEAVE))).map(|f| f.brief()).collect();
    let rejoins = nwk_cmds(&p.net, mark, s, REJOIN_REQUEST).len();
    cx.say(&format!("measured: the bulb told the sensor {leaves:?}; {rejoins} Rejoin Requests"));
    let detail = if leaves.is_empty() { "the bulb sent no Leave".to_string() } else { leaves.join("; ") };
    cx.check(p.net.now(), "ED-LEAVE: a parent that does not know the sensor tells it to rejoin at its poll, and the sensor rejoins (R22 3.6.10.4, 3.6.1.10.3)", back && rejoins > 0, &detail);
    let reached = p.read_basic(POLL_MS + 5_000.0)?;
    if !cx.check(p.net.now(), "ED-LEAVE: the coordinator reaches the sensor again", reached.is_some(), "") || cx.verbose > 0 {
        dump(cx, &p.net, mark);
    }
    Ok(())
}
