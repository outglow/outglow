use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write as _;
use std::rc::Rc;

use bulb_core::reset::{WordStore, COMMIT_MS, LONG_MS, SEQUENCE};

use scenarios::air::{AirFrame, Log, NodeId, World};
use scenarios::coord::{Coord, Device, NWK_KEY, TCLK_DEFAULT};
use scenarios::frames::{aps_parse, mac_build, mac_parse, nwk_parse, Keys, APS_CMD, APS_DATA, NWK_CMD, NWK_DATA};
use scenarios::peer::Peer;
use scenarios::session::CapFrame;
use scenarios::sims::mixed::{ieee_of, mac_record, Fw};
use scenarios::station::{Station, Tx, MAC_RETRIES};
use tc32emu::{PinFunction, Range, Sleep};
use zbnode::{Node, Pin, Port};

pub mod ble;
pub mod exports;
pub mod fwlog;
pub mod layout;
pub mod meter;
pub mod net;
pub mod records;
pub mod zcl;

pub use layout::*;
use meter::Meter;
use net::RangeRef;
use records::{FrameRing, Ring, RING_BYTES};

pub const AIR_KEEP: usize = 8;
pub const LOG_KEEP: usize = 8;
pub const TEXT_BYTES: usize = 64 * 1024;
pub const FWLOG_STEP_MS: f64 = 50.0;
pub const QUANTUM_MS: f64 = 0.05;
pub const SCRIPTED_SHORT: u16 = 0x5C01;
pub const START_STAGGER_MS: f64 = 37.0;
pub const SLEEPY_POLL_MS: f64 = 7500.0;
pub const KEEP_ALIVE_MS: f64 = 60_000.0;
pub const LINK_STATUS_MS: f64 = 15_000.0;
const RECENT_APS: usize = 32;
const PERMIT_S: u8 = 254;
const PERMIT_AGAIN_MS: f64 = 200_000.0;

pub const CUT_MS: f64 = 1000.0;
pub const SHORT_ON_MS: f64 = LONG_MS as f64 / 6.0;
pub const LONG_ON_MS: f64 = LONG_MS as f64 + 1500.0;
pub const SETTLE_MS: f64 = COMMIT_MS as f64 + 500.0;
const _: () = assert!(SHORT_ON_MS < LONG_MS as f64 && LONG_ON_MS < COMMIT_MS as f64);
pub const PLAN_MS: f64 = {
    let mut t = CUT_MS;
    let mut i = 0;
    while i < SEQUENCE.len() {
        t += CUT_MS + if SEQUENCE[i] { LONG_ON_MS } else { SHORT_ON_MS };
        i += 1;
    }
    t
};
pub const PLAN_ONS: usize = SEQUENCE.len() + 1;
const WAIT_POLL_MS: f64 = 100.0;
const COUNTED_MS: f64 = 50.0;
const SECTOR: usize = 0x1000;
const HELD_FROM: f64 = -1.0e300;
pub const SENSOR_BINDS: [(u8, u16); 2] = [(1, 0x0402), (1, 0x0001)];

pub struct Options {
    pub shift: Option<i64>,
    pub cpi: i64,
    pub idle: Option<(u32, u32)>,
    pub channel: i64,
    pub log_frames: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { shift: None, cpi: 3, idle: None, channel: 11, log_frames: true }
    }
}

#[derive(Default)]
pub struct Added {
    pub shift: Option<i64>,
    pub idle: Option<(u32, u32)>,
    pub counter_at: Option<usize>,
    pub mac_at: Option<usize>,
    pub fwlog: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    Endpoint(u8),
    Group(u16),
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Restart(f64),
    Wait,
    Run,
}

struct Plan {
    phase: Phase,
    t0: f64,
    steps: Vec<(f64, bool)>,
    next: usize,
}

impl Plan {
    fn ons_done(&self) -> usize {
        self.steps[..self.next].iter().filter(|s| s.1).count()
    }
}

struct Flash<'a>(&'a [u8], usize);

impl WordStore for Flash<'_> {
    fn slots(&self) -> usize {
        SECTOR / 2
    }
    fn read(&self, slot: usize) -> u16 {
        let a = self.1 + slot * 2;
        u16::from_le_bytes([self.0[a], self.0[a + 1]])
    }
    fn write(&mut self, _: usize, _: u16) {}
    fn erase(&mut self) {}
}

struct Dev {
    img: Vec<u8>,
    shift: usize,
    ext: Option<u64>,
    joined: Option<(u16, u64)>,
    resets: u64,
    world_resets: u32,
    powered: bool,
    cause: u8,
    started_at: f64,
    unlogged: Option<(f64, u8)>,
    counter_at: Option<usize>,
    plan: Option<Plan>,
    fw: Option<fwlog::Reader>,
    fw_resets: i64,
    meter: Meter,
    wakes: u64,
    last_wake: Option<(f64, u8)>,
    poll_dst: Option<u16>,
}

impl Dev {
    fn new(img: &[u8], shift: usize, now: f64) -> Dev {
        Dev {
            img: img.to_vec(),
            shift,
            ext: None,
            joined: None,
            resets: 0,
            world_resets: 0,
            powered: true,
            cause: C_POWER_ON,
            started_at: now,
            unlogged: Some((now, C_POWER_ON)),
            counter_at: None,
            plan: None,
            fw: None,
            fw_resets: 0,
            meter: Meter::new(now),
            wakes: 0,
            last_wake: None,
            poll_dst: None,
        }
    }
}

struct Member {
    id: NodeId,
    kind: u8,
    name: String,
    present: bool,
    dev: Option<Box<Dev>>,
    short: Option<u16>,
    poll: Option<(f64, f64)>,
    sent: u64,
    last_sent: f64,
}

impl Member {
    fn new(id: NodeId, kind: u8, name: &str, dev: Option<Dev>) -> Member {
        Member { id, kind, name: name.to_string(), present: true, dev: dev.map(Box::new), short: None, poll: None, sent: 0, last_sent: -1.0 }
    }
}

pub struct Sim {
    pub w: World,
    pub range: Rc<RefCell<net::Range>>,
    nodes: Vec<Member>,
    sel: usize,
    cpi: i64,
    world_lines: Rc<RefCell<Vec<String>>>,
    text: String,
    text_dropped: u64,
    seen: usize,
    frames: u64,
    pub ring: Ring,
    pub pcap: FrameRing,
    recent_aps: VecDeque<(u16, u8)>,
    pub log_frames: bool,
    pub obs: [f64; OBS_LEN],
    nodes_out: [f64; NODES_LEN],
    links_out: Vec<f64>,
    permit_until: f64,
    ble: Option<ble::App>,
    adverts: BTreeMap<usize, ble::Advert>,
    ble_out: [f64; BLE_OBS_LEN],
}

pub fn elf_idle(elf: &[u8]) -> Option<(u32, u32)> {
    scenarios::image::elf_symbol_sized(elf, "bulb_idle")
}

pub fn elf_shift(elf: &[u8]) -> Option<i64> {
    ["FW_OFFSET", "__FW_OFFSET"].iter().find_map(|n| scenarios::image::elf_symbol(elf, n)).map(|v| v as i64)
}

fn who_code(who: NodeId) -> (u8, u8) {
    match who {
        NodeId::Dut => (0, 0),
        NodeId::Coord => (1, 0),
        NodeId::Peer(i) => (2, i),
        NodeId::Bulb(i) => (3, i),
        NodeId::Coord2(i) => (4, i),
    }
}

fn split_time(line: &str) -> Option<(f64, &str)> {
    let rest = line.strip_prefix('[')?;
    let (t, rest) = rest.split_once(" ms] ")?;
    Some((t.trim().parse().ok()?, rest))
}

fn keep_last<T>(v: &mut Vec<T>) {
    if v.len() > 2 * LOG_KEEP {
        v.drain(..v.len() - LOG_KEEP);
    }
}

fn put_u8(b: &mut [u8], at: usize, v: u8) {
    b[at] = v;
}

fn put_u16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn put_u64(b: &mut [u8], at: usize, v: u64) {
    b[at..at + 8].copy_from_slice(&v.to_le_bytes());
}

fn short_len(n: usize) -> u8 {
    n.min(u8::MAX as usize) as u8
}

pub fn layers_body(frame_seq: u32, c: &CapFrame) -> Vec<u8> {
    let mut b = vec![0u8; LAYERS_LEN];
    b[0..4].copy_from_slice(&frame_seq.to_le_bytes());
    let mut layers = 0u8;
    let mut payload: &[u8] = &[];
    if let Some(m) = &c.mac {
        layers |= L_MAC;
        put_u8(&mut b, 5, m.ty);
        put_u8(&mut b, 6, m.seq);
        let flags = [(m.sec, MAC_SEC), (m.pending, MAC_PENDING), (m.ar, MAC_ACK_REQ), (m.panc, MAC_PAN_COMP)];
        put_u8(&mut b, 7, flags.iter().filter(|x| x.0).fold(0, |a, x| a | x.1));
        put_u8(&mut b, 8, m.dmode);
        put_u8(&mut b, 9, m.smode);
        put_u16(&mut b, 10, m.dpan.unwrap_or(0xFFFF));
        put_u64(&mut b, 12, m.dst.unwrap_or(0));
        put_u64(&mut b, 20, m.src.unwrap_or(0));
        put_u16(&mut b, 28, m.span.or(m.dpan).unwrap_or(0xFFFF));
        put_u8(&mut b, 57, short_len(m.payload.len()));
        payload = &m.payload;
    }
    if let Some(n) = &c.nwk {
        layers |= L_NWK;
        put_u8(&mut b, 30, n.ty);
        put_u16(&mut b, 32, n.dst);
        put_u16(&mut b, 34, n.src);
        put_u8(&mut b, 36, n.radius);
        put_u8(&mut b, 37, n.seq);
        let flags = [(n.secured, NWK_SECURED), (n.multicast, NWK_MULTICAST), (n.source_route, NWK_SOURCE_ROUTE)];
        put_u8(&mut b, 38, flags.iter().filter(|x| x.0).fold(0, |a, x| a | x.1));
        if let Some(p) = &n.payload {
            layers |= L_NWK_PLAIN;
            put_u8(&mut b, 58, short_len(p.len()));
            if n.ty == NWK_CMD {
                put_u8(&mut b, 31, p.first().copied().unwrap_or(0));
            }
            payload = p;
        }
    }
    if let Some(a) = &c.aps {
        layers |= L_APS;
        put_u8(&mut b, 39, a.ty);
        put_u8(&mut b, 40, a.counter.unwrap_or(0));
        put_u8(&mut b, 41, a.dst_ep.unwrap_or(0));
        put_u8(&mut b, 42, a.src_ep.unwrap_or(0));
        put_u8(&mut b, 43, a.cmd.unwrap_or(0));
        put_u16(&mut b, 44, a.cluster.unwrap_or(0xFFFF));
        put_u16(&mut b, 46, a.profile.unwrap_or(0xFFFF));
        put_u16(&mut b, 48, a.group.unwrap_or(0xFFFF));
        let flags = [(a.secured, APS_SECURED), (a.ack_req, APS_ACK_REQ), (a.frag.is_some_and(|f| f != 0), APS_FRAGMENT)];
        put_u8(&mut b, 50, flags.iter().filter(|x| x.0).fold(0, |a, x| a | x.1));
        if let Some(p) = &a.payload {
            layers |= L_APS_PLAIN;
            put_u8(&mut b, 59, short_len(p.len()));
            payload = p;
        }
    }
    let zcl = c.zcl();
    if let Some(z) = &zcl {
        layers |= L_ZCL;
        put_u8(&mut b, 51, z.fc);
        put_u8(&mut b, 52, z.seq);
        put_u8(&mut b, 53, z.cmd);
        put_u16(&mut b, 54, z.mfg.unwrap_or(0));
        payload = &z.payload;
    }
    put_u8(&mut b, 4, layers);
    let payload = &payload[..payload.len().min(u8::MAX as usize)];
    put_u8(&mut b, 56, payload.len() as u8);
    b.extend_from_slice(payload);
    b
}

pub fn zcl_body(src: u16, a: &scenarios::frames::Aps, c: &CapFrame) -> Option<Vec<u8>> {
    let payload = a.payload.as_ref()?;
    let mut b = vec![0u8; ZCL_LEN];
    put_u16(&mut b, 0, src);
    put_u8(&mut b, 2, a.src_ep.unwrap_or(0));
    put_u8(&mut b, 3, a.dst_ep.unwrap_or(0));
    put_u16(&mut b, 4, a.cluster.unwrap_or(0xFFFF));
    let profile = a.profile.unwrap_or(0xFFFF);
    put_u16(&mut b, 6, profile);
    if profile == 0 {
        b.extend_from_slice(payload);
        return Some(b);
    }
    let z = c.zcl()?;
    put_u8(&mut b, 8, z.fc);
    put_u8(&mut b, 9, z.seq);
    put_u8(&mut b, 10, z.cmd);
    put_u16(&mut b, 12, z.mfg.unwrap_or(0));
    b.extend_from_slice(&z.payload);
    Some(b)
}

pub fn frame_body(f: &AirFrame) -> Vec<u8> {
    let (who, idx) = who_code(f.who);
    let n = f.psdu.len().min(u8::MAX as usize);
    let mut b = Vec::with_capacity(FRAME_LEN + n);
    b.extend_from_slice(&f.t1.to_le_bytes());
    b.extend_from_slice(&[f.ch as u8, who, idx, n as u8]);
    b.extend_from_slice(&f.psdu[..n]);
    b
}

pub fn mac_of(n: u8) -> ([u8; 8], u64) {
    let rec = mac_record([n.wrapping_add(1), 0x0E, 0x57, 0x00, 0x00]);
    (rec, ieee_of(Fw::Rust, &rec))
}

fn node_of(img: &[u8], cpi: i64, shift: Option<i64>, idle: Option<(u32, u32)>) -> Result<(Node, i64), String> {
    let shift = shift.unwrap_or_else(|| scenarios::image::link_shift(img, None));
    let mut node = Node::new(img, cpi, shift)?;
    if let Some((at, size)) = idle {
        node.idle = vec![Range { lo: at & !1, hi: (at & !1) + size }];
    }
    Ok((node, shift))
}

fn soft_reset(w: &mut World, id: NodeId) -> Result<(), String> {
    match id {
        NodeId::Bulb(i) => {
            let b = &mut w.air.bulbs[i as usize];
            b.node.soft_reset(false)?;
            b.t_off = b.t;
            Ok(())
        }
        _ => w.soft_reset(false),
    }
}

impl Sim {
    pub fn new(img: &[u8], o: Options) -> Result<Sim, String> {
        let (node, shift) = node_of(img, o.cpi, o.shift, o.idle)?;
        let mut keys = Keys::default();
        keys.set_nwk(0, NWK_KEY);
        keys.add_link(TCLK_DEFAULT);
        let mut coord = Coord::new(o.channel, NWK_KEY);
        coord.holds_for_sleepy = true;
        coord.binds = SENSOR_BINDS.to_vec();
        let ext = coord.ext;
        let world_lines = Rc::new(RefCell::new(Vec::new()));
        let sink = world_lines.clone();
        let log: Log = Rc::new(move |s: &str| sink.borrow_mut().push(s.to_string()));
        let mut w = World::new(node, coord, keys, Some(log));
        w.air.keys.learn(Some(0x0000), Some(ext));
        w.coord.start(&mut w.air);
        let range = Rc::new(RefCell::new(net::Range::new(DEFAULT_WALLS, 1)));
        {
            let mut r = range.borrow_mut();
            r.pos.insert(NodeId::Coord, (0.0, 0.0));
            r.pos.insert(NodeId::Dut, (1.0, 0.0));
        }
        w.air.channel = Some(Box::new(RangeRef(range.clone())));
        let mut s = Sim {
            w,
            range,
            nodes: vec![
                Member::new(NodeId::Dut, N_DEVICE, "dut", Some(Dev::new(img, shift.max(0) as usize, 0.0))),
                Member::new(NodeId::Coord, N_COORD, "coord", None),
            ],
            sel: 0,
            cpi: o.cpi,
            world_lines,
            text: String::new(),
            text_dropped: 0,
            seen: 0,
            frames: 0,
            ring: Ring::new(RING_BYTES),
            pcap: FrameRing::new(PCAP_FRAMES),
            recent_aps: VecDeque::new(),
            log_frames: o.log_frames,
            obs: [0.0; OBS_LEN],
            nodes_out: [0.0; NODES_LEN],
            links_out: vec![0.0; LINKS_LEN],
            permit_until: f64::NEG_INFINITY,
            ble: None,
            adverts: BTreeMap::new(),
            ble_out: [0.0; BLE_OBS_LEN],
        };
        s.nodes[1].short = Some(0x0000);
        s.world_line(format!("image {} B, link offset {shift:#x}, cpi {}, idle loop {:?}", img.len(), o.cpi, o.idle));
        s.sync();
        Ok(s)
    }

    fn line(&mut self, s: &str) {
        self.text.push_str(s);
        self.text.push('\n');
        if self.text.len() > TEXT_BYTES {
            let cut = self.text.len() - TEXT_BYTES / 2;
            let cut = self.text[cut..].find('\n').map_or(self.text.len(), |i| cut + i + 1);
            self.text.drain(..cut);
            self.text_dropped += cut as u64;
        }
    }

    fn world_line(&mut self, s: String) {
        self.world_lines.borrow_mut().push(s);
    }

    pub fn now(&self) -> f64 {
        self.w.bulbs_now()
    }

    fn devs(&self) -> Vec<usize> {
        (0..self.nodes.len()).filter(|i| self.nodes[*i].dev.is_some()).collect()
    }

    fn dev(&self, i: usize) -> &Dev {
        self.nodes[i].dev.as_deref().expect("an emulated node")
    }

    fn dev_mut(&mut self, i: usize) -> &mut Dev {
        self.nodes[i].dev.as_deref_mut().expect("an emulated node")
    }

    fn node_index(&self, id: NodeId) -> Option<usize> {
        self.nodes.iter().position(|m| m.id == id)
    }

    fn sel_id(&self) -> NodeId {
        self.nodes[self.sel].id
    }

    fn node(&self, i: usize) -> &Node {
        self.w.node(self.nodes[i].id)
    }

    fn node_mut(&mut self, i: usize) -> &mut Node {
        let id = self.nodes[i].id;
        self.w.node_mut(id)
    }

    fn who(&self, i: usize) -> String {
        if i == 0 {
            String::new()
        } else {
            format!("{}: ", self.nodes[i].name)
        }
    }

    pub fn machine(&self) -> &tc32emu::Machine {
        &self.node(self.sel).m
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn selected(&self) -> usize {
        self.sel
    }

    pub fn select(&mut self, i: usize) -> Result<(), String> {
        match self.nodes.get(i) {
            Some(m) if m.dev.is_some() => {
                self.sel = i;
                Ok(())
            }
            Some(_) => Err(format!("node {i} is not an emulated chip")),
            None => Err(format!("node {i}: there are {}", self.nodes.len())),
        }
    }

    pub fn joined(&self) -> Option<(u16, u64)> {
        self.dev(self.sel).joined
    }

    pub fn joined_of(&self, i: usize) -> Option<(u16, u64)> {
        self.nodes.get(i)?.dev.as_ref()?.joined
    }

    pub fn set_coordinator(&mut self, present: bool) {
        let mut r = self.range.borrow_mut();
        if present {
            r.off_air.remove(&NodeId::Coord);
        } else {
            r.off_air.insert(NodeId::Coord);
        }
    }

    pub fn set_walls(&mut self, db_per_m: f64) -> Result<(), String> {
        if !(0.0..=MAX_WALLS).contains(&db_per_m) {
            return Err(format!("walls of {db_per_m} dB/m: 0..{MAX_WALLS}"));
        }
        self.range.borrow_mut().walls = db_per_m;
        Ok(())
    }

    pub fn set_seed(&mut self, seed: u32) {
        self.range.borrow_mut().reseed(seed);
    }

    pub fn place(&mut self, i: usize, x: f64, y: f64) -> Result<(), String> {
        let Some(m) = self.nodes.get(i) else { return Err(format!("node {i}: there are {}", self.nodes.len())) };
        if !(x.is_finite() && y.is_finite()) {
            return Err(format!("place ({x}, {y})"));
        }
        self.range.borrow_mut().pos.insert(m.id, (x, y));
        Ok(())
    }

    pub fn place_of(&self, i: usize) -> (f64, f64) {
        self.range.borrow().pos.get(&self.nodes[i].id).copied().unwrap_or_default()
    }

    pub fn set_mac(&mut self, at: usize) -> Result<(), String> {
        let i = self.sel;
        let size = self.node(i).m.flash.mem.len();
        if !at.is_multiple_of(SECTOR) || at + SECTOR > size {
            return Err(format!("MAC sector {at:#x}: a 4 KiB sector below {size:#x}"));
        }
        let (rec, ext) = mac_of(i as u8);
        self.node_mut(i).write_flash(at, &rec);
        self.dev_mut(i).ext = Some(ext);
        Ok(())
    }

    fn check_room(&self) -> Result<(), String> {
        if self.nodes.len() >= NODES_MAX {
            return Err(format!("the world has its {NODES_MAX} nodes"));
        }
        Ok(())
    }

    pub fn add_device(&mut self, img: &[u8], name: &str, a: Added) -> Result<usize, String> {
        self.check_room()?;
        let (mut node, shift) = node_of(img, self.cpi, a.shift, a.idle)?;
        let i = self.nodes.len();
        let mut ext = None;
        if let Some(at) = a.mac_at {
            if !at.is_multiple_of(SECTOR) || at + SECTOR > node.m.flash.mem.len() {
                return Err(format!("MAC sector {at:#x}: a 4 KiB sector of the flash"));
            }
            let (rec, e) = mac_of(i as u8);
            node.write_flash(at, &rec);
            ext = Some(e);
        }
        let now = self.now();
        let id = self.w.add_bulb(node, name);
        let NodeId::Bulb(b) = id else { unreachable!() };
        let b = &mut self.w.air.bulbs[b as usize];
        b.t = now;
        let start = now + START_STAGGER_MS * (i - 1) as f64;
        b.t_off = start;
        let mut d = Dev::new(img, shift.max(0) as usize, start);
        d.ext = ext;
        self.nodes.push(Member::new(id, N_DEVICE, name, Some(d)));
        let prev = std::mem::replace(&mut self.sel, i);
        let r = (|| {
            if let Some(at) = a.counter_at {
                self.set_counter_at(Some(at))?;
            }
            self.set_fwlog(a.fwlog);
            Ok::<(), String>(())
        })();
        self.sel = prev;
        r?;
        let (x, y) = self.place_of(0);
        self.range.borrow_mut().pos.insert(id, (x, y));
        self.note(format!("{name}: added, image {} B, link offset {shift:#x}", img.len()));
        Ok(i)
    }

    pub fn add_scripted(&mut self, kind: u8, name: &str) -> Result<usize, String> {
        self.check_room()?;
        if !matches!(kind, N_ROUTER | N_END_DEVICE | N_SLEEPY) {
            return Err(format!("node kind {kind}: a router ({N_ROUTER}) or an end device ({N_END_DEVICE}, sleepy {N_SLEEPY})"));
        }
        let i = self.nodes.len();
        let n = self.nodes.iter().filter(|m| m.short.is_some()).count() as u16 - 1;
        let short = SCRIPTED_SHORT + n;
        let ext = 0x00124B00_5C000000 | i as u64;
        let c = &self.w.coord.st;
        let mut st = Station::new(NodeId::Peer(0), c.channel, c.pan, Some(short), ext, c.nwk_key, (0x80, 0x60, 0x70, 0x90, 0xA0), 0x100, 0);
        st.key_seq = c.key_seq;
        st.ed_parent = (kind != N_ROUTER).then_some(0x0000);
        let id = self.w.add_peer_node(Peer::bare_ack(st, name));
        self.w.air.keys.learn(Some(short), Some(ext));
        let cap = match kind {
            N_ROUTER => 0x8E,
            N_END_DEVICE => 0x8C,
            _ => 0x80,
        };
        let c = &mut self.w.coord;
        c.devices.push(Device {
            ext,
            short,
            cap,
            fc_in: -1,
            aps_fc_in: -1,
            joined: true,
            announced: true,
            tclk: None,
            tclk_new: None,
            link_status: false,
            parent: None,
        });
        c.by_short.insert(short, ext);
        let mut m = Member::new(id, kind, name, None);
        m.short = Some(short);
        let now = self.now();
        let NodeId::Peer(p) = id else { unreachable!() };
        match kind {
            N_ROUTER => self.w.peers[p as usize].start_link_status(&mut self.w.air, LINK_STATUS_MS, Some(Vec::new())),
            N_SLEEPY => m.poll = Some((now + 100.0, SLEEPY_POLL_MS)),
            _ => m.poll = Some((now + 100.0, KEEP_ALIVE_MS)),
        }
        self.nodes.push(m);
        let (x, y) = self.place_of(1);
        self.range.borrow_mut().pos.insert(id, (x, y));
        self.note(format!("{name}: added, a scripted {} with the address {short:#06x}", ["", "", "router", "end device", "sleepy end device"][kind as usize]));
        Ok(i)
    }

    pub fn remove(&mut self, i: usize) -> Result<(), String> {
        let Some(m) = self.nodes.get(i) else { return Err(format!("node {i}: there are {}", self.nodes.len())) };
        if m.kind == N_COORD {
            return Err("the coordinator stays: take it off the air instead".into());
        }
        if !m.present {
            return Ok(());
        }
        let (id, has_dev) = (m.id, m.dev.is_some());
        if has_dev {
            self.set_power(i, false)?;
        }
        if let NodeId::Peer(p) = id {
            self.w.peers[p as usize].stop_link_status();
            self.w.peers[p as usize].auto_ack = false;
        }
        let m = &mut self.nodes[i];
        m.present = false;
        m.poll = None;
        self.range.borrow_mut().off_air.insert(id);
        let name = self.nodes[i].name.clone();
        self.note(format!("{name}: removed"));
        if self.sel == i {
            self.sel = self.devs().into_iter().find(|k| self.nodes[*k].present).unwrap_or(0);
        }
        Ok(())
    }

    pub fn set_fwlog(&mut self, addr: Option<u32>) {
        let i = self.sel;
        let resets = self.node(i).resets;
        let d = self.dev_mut(i);
        d.fw = addr.map(fwlog::Reader::new);
        d.fw_resets = resets;
        self.read_fwlog(i);
    }

    fn read_fwlog(&mut self, i: usize) {
        let Sim { w, nodes, ring, .. } = self;
        let m = &mut nodes[i];
        let Some(d) = m.dev.as_deref_mut() else { return };
        let Some(fw) = d.fw.as_mut() else { return };
        let off = w.t_off(m.id);
        let node = w.node(m.id);
        let mut out = Vec::new();
        if node.resets != d.fw_resets {
            let end = (node.resets - d.fw_resets == 1).then_some(off);
            d.fw_resets = node.resets;
            fw.restart(&node.m.sram, end, &mut out);
        }
        fw.read(&node.m.sram, node.m.ms() + off, node.m.stimer_now(), &mut out);
        for e in &out {
            ring.push(i as u8, K_FIRMWARE, e.t, fwlog::body(e));
        }
    }

    fn read_wakes(&mut self, i: usize) {
        let id = self.nodes[i].id;
        let off = self.w.t_off(id);
        let sleeps = Sleep::ALL;
        for w in std::mem::take(&mut self.w.node_mut(id).m.wakes) {
            let t = w.ms + off;
            let kind = sleeps.iter().position(|k| *k == w.sleep).unwrap_or(0) as u8;
            let mut b = vec![0u8; WAKE_LEN];
            b[0] = w.status;
            b[1] = kind;
            b[8..16].copy_from_slice(&(w.from_ms + off).to_le_bytes());
            self.ring.push(i as u8, K_WAKE, t, b);
            let d = self.dev_mut(i);
            d.wakes += 1;
            d.last_wake = Some((t, w.status));
        }
    }

    pub fn run(&mut self, ms: f64) -> Result<(), String> {
        let t = self.now() + ms;
        let r = self.run_to(t);
        for i in self.devs() {
            self.read_fwlog(i);
        }
        self.sync();
        if let Err(e) = &r {
            let now = self.now();
            self.line(&format!("[{now:9.3} ms] stopped: {e}"));
            self.ring.push(NODE_NONE, K_STOPPED, now, e.clone().into_bytes());
        }
        r
    }

    fn step_world(&mut self, to: f64) -> Result<(), String> {
        if self.w.air.bulbs.is_empty() {
            self.w.run_ms(to)
        } else {
            self.w.lockstep(to, QUANTUM_MS)
        }
    }

    fn run_to(&mut self, t: f64) -> Result<(), String> {
        let devs = self.devs();
        loop {
            for &i in &devs {
                self.plan_due(i)?;
            }
            let now = self.now();
            let mut to = t;
            for &i in &devs {
                to = to.min(self.plan_next(i).unwrap_or(t)).min(self.dev(i).meter.next());
                if self.dev(i).fw.is_some() {
                    to = to.min(now + FWLOG_STEP_MS);
                }
            }
            for m in &self.nodes {
                if let Some((at, _)) = m.poll {
                    to = to.min(at.max(now));
                }
            }
            self.step_world(to)?;
            for &i in &devs {
                self.read_fwlog(i);
                self.read_wakes(i);
                self.meter_step(i);
            }
            self.polls_due();
            if self.now() >= t {
                for &i in &devs {
                    self.plan_due(i)?;
                }
                return Ok(());
            }
        }
    }

    fn polls_due(&mut self) {
        let now = self.now();
        for k in 0..self.nodes.len() {
            let m = &mut self.nodes[k];
            let Some((at, every)) = m.poll else { continue };
            if at > now {
                continue;
            }
            m.poll = Some((at + every, every));
            let (Some(short), id) = (m.short, m.id) else { continue };
            let (st, air) = self.w.st(id);
            let pan = st.pan;
            let seq = scenarios::station::nx(&mut st.mac_seq);
            let parent = st.ed_parent.unwrap_or(0x0000);
            let mpdu = mac_build(3, seq, &[0x04], pan, parent as u64, 2, short as u64, 2, Some(pan), true, false);
            st.send_psdu(air, mpdu, 0.4, Some(MAC_RETRIES), None);
        }
    }

    pub fn powered(&self) -> bool {
        self.dev(self.sel).powered
    }

    pub fn set_counter_at(&mut self, at: Option<usize>) -> Result<(), String> {
        let i = self.sel;
        let size = self.node(i).m.flash.mem.len();
        match at {
            Some(a) if a % SECTOR != 0 || a + SECTOR > size => Err(format!("counter sector {a:#x}: a 4 KiB sector below {size:#x}")),
            _ => {
                self.dev_mut(i).counter_at = at;
                Ok(())
            }
        }
    }

    fn counter_of(&self, i: usize) -> Option<u8> {
        let at = self.dev(i).counter_at?;
        bulb_core::reset::count(&Flash(&self.node(i).m.flash.mem, at))
    }

    pub fn counter(&self) -> Option<u8> {
        self.counter_of(self.sel)
    }

    fn note(&mut self, text: String) {
        let now = self.now();
        self.world_line(format!("[{now:9.3} ms] {text}"));
    }

    fn note_of(&mut self, i: usize, text: &str) {
        let who = self.who(i);
        self.note(format!("{who}{text}"));
    }

    fn log_start(&mut self, i: usize) {
        let Some((t, cause)) = self.dev_mut(i).unlogged.take() else { return };
        let counter = self.counter_of(i);
        let n = self.dev(i).resets;
        let mut b = (n as u32).to_le_bytes().to_vec();
        b.extend_from_slice(&[cause, counter.unwrap_or(NO_COUNTER)]);
        self.ring.push(i as u8, K_RESET, t, b);
        let why = ["power-on", "RESETB", "watchdog", "software reset"].get(cause as usize).unwrap_or(&"?");
        let counter = counter.map_or(String::new(), |c| format!(", power-on counter {c}"));
        let start = if n == 0 { "start".to_string() } else { format!("restart #{n}") };
        let who = self.who(i);
        self.line(&format!("[{t:9.3} ms] {who}{start}: {why}{counter}"));
    }

    fn started(&mut self, i: usize, cause: u8, t: f64) {
        self.log_start(i);
        let d = self.dev_mut(i);
        d.resets += 1;
        d.cause = cause;
        d.started_at = t;
        d.unlogged = Some((t, cause));
    }

    pub fn power(&mut self, on: bool) -> Result<(), String> {
        let i = self.sel;
        if self.dev_mut(i).plan.take().is_some() {
            self.note_of(i, "factory reset: the sequence is broken off");
        }
        self.set_power(i, on)
    }

    fn set_power(&mut self, i: usize, on: bool) -> Result<(), String> {
        if on == self.dev(i).powered {
            return Ok(());
        }
        if on && !self.nodes[i].present {
            return Err(format!("{} was removed", self.nodes[i].name));
        }
        let now = self.now();
        let id = self.nodes[i].id;
        {
            let d = self.dev_mut(i);
            d.meter.integrate(now);
            d.meter.power(on, now);
        }
        self.log_start(i);
        if !on {
            self.w.power_off(id);
            let Sim { w, nodes, .. } = self;
            let d = nodes[i].dev.as_deref_mut().unwrap();
            d.powered = false;
            d.meter.resample(&mut w.node_mut(id).m, false);
            self.note_of(i, "power off");
            return Ok(());
        }
        self.w.node_mut(id).m.sram.fill(0);
        self.w.power_on(id)?;
        {
            let Sim { w, nodes, .. } = self;
            let d = nodes[i].dev.as_deref_mut().unwrap();
            d.powered = true;
            d.meter.resample(&mut w.node_mut(id).m, true);
            d.world_resets = w.bulb_resets(id);
        }
        self.note_of(i, "power on");
        let now = self.now();
        self.started(i, C_POWER_ON, now);
        Ok(())
    }

    pub fn reset(&mut self) -> Result<(), String> {
        let i = self.sel;
        if !self.dev(i).powered {
            return Err("the chip has no power: RESETB does nothing".into());
        }
        if self.dev_mut(i).plan.take().is_some() {
            self.note_of(i, "factory reset: the sequence is broken off");
        }
        let id = self.nodes[i].id;
        soft_reset(&mut self.w, id)?;
        self.note_of(i, "RESETB pulled low and let go");
        let now = self.now();
        self.started(i, C_RESETB, now);
        Ok(())
    }

    pub fn erase_nv(&mut self) -> Result<(), String> {
        let i = self.sel;
        self.dev_mut(i).plan = None;
        self.set_power(i, false)?;
        let (img, shift) = {
            let d = self.dev(i);
            (d.img.clone(), d.shift)
        };
        let f = &mut self.node_mut(i).m.flash.mem;
        f.fill(0xFF);
        for at in [0, shift] {
            let n = img.len().min(f.len().saturating_sub(at));
            f[at..at + n].copy_from_slice(&img[..n]);
        }
        self.note_of(i, "flash erased but for the image");
        self.set_power(i, true)
    }

    pub fn factory_reset(&mut self) -> Result<(), String> {
        let i = self.sel;
        self.dev_mut(i).plan = None;
        self.note_of(i, "factory reset: the stock power-on sequence");
        let now = self.now();
        let d = self.dev(i);
        let phase = if d.powered && self.counter_of(i) != Some(0) && d.cause != C_POWER_ON {
            self.set_power(i, false)?;
            Phase::Restart(now + CUT_MS)
        } else {
            self.set_power(i, true)?;
            Phase::Wait
        };
        self.dev_mut(i).plan = Some(Plan { phase, t0: now, steps: Vec::new(), next: 0 });
        self.plan_due(i)
    }

    fn plan_ready(&self, i: usize) -> bool {
        self.counter_of(i) == Some(0) || self.now() - self.dev(i).started_at >= SETTLE_MS
    }

    fn plan_due(&mut self, i: usize) -> Result<(), String> {
        loop {
            let now = self.now();
            let ready = self.dev(i).plan.as_ref().is_some_and(|p| p.phase == Phase::Wait) && self.plan_ready(i);
            let Some(p) = self.dev_mut(i).plan.as_mut() else { return Ok(()) };
            if let Phase::Restart(at) = p.phase {
                if at > now {
                    return Ok(());
                }
                p.phase = Phase::Wait;
                self.set_power(i, true)?;
                continue;
            }
            if p.phase == Phase::Wait {
                if !ready {
                    return Ok(());
                }
                let mut t = now;
                p.steps.push((t, false));
                for long in SEQUENCE {
                    t += CUT_MS;
                    p.steps.push((t, true));
                    t += if long { LONG_ON_MS } else { SHORT_ON_MS };
                    p.steps.push((t, false));
                }
                p.steps.push((t + CUT_MS, true));
                p.t0 = now;
                p.phase = Phase::Run;
            }
            let Some(&(at, on)) = p.steps.get(p.next) else {
                self.dev_mut(i).plan = None;
                return Ok(());
            };
            if at > now {
                return Ok(());
            }
            p.next += 1;
            let k = p.ons_done();
            if p.next == p.steps.len() {
                self.dev_mut(i).plan = None;
            }
            self.set_power(i, on)?;
            if on {
                self.note_of(i, &format!("factory reset: power-on {k} of {PLAN_ONS}{}", if k == PLAN_ONS { ", the one that resets" } else { "" }));
            }
        }
    }

    fn plan_next(&self, i: usize) -> Option<f64> {
        let p = self.dev(i).plan.as_ref()?;
        match p.phase {
            Phase::Restart(at) => Some(at),
            Phase::Wait => Some(self.now() + WAIT_POLL_MS),
            Phase::Run => p.steps.get(p.next).map(|s| s.0),
        }
    }

    fn can_forget_frames(&self) -> bool {
        !self.w.ble_retry && !self.w.busy_retry
    }

    fn forget_logs(&mut self) {
        let c = &mut self.w.coord;
        keep_last(&mut c.events);
        keep_last(&mut c.zcl_rsp);
        keep_last(&mut c.route_records);
        keep_last(&mut c.aps_cmds);
        keep_last(&mut c.ota_log);
        keep_last(&mut c.st.tx_log);
        keep_last(&mut c.st.no_ack);
        for p in &mut self.w.peers {
            keep_last(&mut p.st.tx_log);
            keep_last(&mut p.st.no_ack);
        }
        let ids: Vec<NodeId> = self.nodes.iter().filter(|m| m.dev.is_some()).map(|m| m.id).collect();
        for id in ids {
            let mut r = self.w.node(id).ble_radio.b();
            keep_last(&mut r.scan_reqs);
            keep_last(&mut r.adv_tx);
            keep_last(&mut r.cmds);
            keep_last(&mut r.misses);
            keep_last(&mut r.adv_fifo);
            keep_last(&mut r.fifo_log);
            keep_last(&mut r.leads);
            keep_last(&mut r.rx_on);
            keep_last(&mut r.tpll_tx);
            keep_last(&mut r.rf_refused);
            keep_last(&mut r.late_starts);
            keep_last(&mut r.air_rx_miss);
        }
    }

    fn short_node(&self, short: u16) -> Option<usize> {
        self.nodes.iter().position(|m| m.dev.as_ref().is_some_and(|d| d.joined.is_some_and(|j| j.0 == short)))
    }

    fn sync(&mut self) {
        let lines = std::mem::take(&mut *self.world_lines.borrow_mut());
        let mut restarts = VecDeque::new();
        for l in lines {
            let now = self.now();
            let (t, text) = split_time(&l).unwrap_or((now, &l));
            self.ring.push(NODE_NONE, K_WORLD, t, text.as_bytes().to_vec());
            self.line(&l);
            if let Some(cause) = text.strip_prefix("RESET firmware: ") {
                restarts.push_back((t, if cause.starts_with("watchdog") { C_WATCHDOG } else { C_SOFTWARE }));
            }
        }
        for i in self.devs() {
            let id = self.nodes[i].id;
            let n = self.w.bulb_resets(id);
            while self.dev(i).world_resets < n {
                self.dev_mut(i).world_resets += 1;
                let (t, cause) = restarts.pop_front().unwrap_or((self.now(), C_SOFTWARE));
                self.started(i, cause, t);
            }
        }
        let n = self.w.air.frames.len();
        for k in self.seen..n {
            let f = self.w.air.frames[k].clone();
            self.frames += 1;
            let who = self.node_index(f.who);
            if let Some(m) = who.map(|i| &mut self.nodes[i]) {
                m.sent += 1;
                m.last_sent = f.t0;
            }
            let node = who.map_or(NODE_NONE, |i| i as u8);
            let t0 = f.t0;
            self.pcap.push(t0, &f.psdu);
            let frame_seq = self.ring.push(node, K_FRAME, t0, frame_body(&f));
            let c = self.decode(f);
            self.ring.push(node, K_LAYERS, t0, layers_body(frame_seq, &c));
            if let Some(i) = who.filter(|i| self.nodes[*i].dev.is_some()) {
                if let Some(m) = c.mac.as_ref().filter(|m| m.ty == 3 && m.dmode == 2 && m.payload.first() == Some(&0x04)) {
                    self.dev_mut(i).poll_dst = m.dst.map(|d| d as u16);
                }
            }
            if let Some((i, b)) = self.zcl_record(who, &c) {
                self.ring.push(i as u8, K_ZCL, t0, b);
            }
            if let Some(b) = c.zcl().and_then(|z| zcl::attrs_body(frame_seq, &z)) {
                self.ring.push(node, K_ATTRS, t0, b);
            }
            if self.log_frames {
                let line = format!("[{:9.3} ms] ch{} {}", c.t0, c.ch, c.brief());
                self.line(&line);
            }
        }
        self.seen = n;
        if self.can_forget_frames() && n > AIR_KEEP {
            self.w.air.frames.drain(..n - AIR_KEEP);
            self.seen = AIR_KEEP;
        }
        self.ble_sync();
        self.forget_logs();
        for i in self.devs() {
            let d = self.dev(i);
            if d.unlogged.is_some_and(|(t, _)| !d.powered || self.now() - t >= COUNTED_MS) {
                self.log_start(i);
            }
            self.sync_joined(i);
        }
        self.open_network();
        self.link_status_neighbours();
    }

    fn open_network(&mut self) {
        let devs = self.devs();
        if devs.len() < 2 || self.now() < self.permit_until {
            return;
        }
        let some_in = devs.iter().any(|i| self.dev(*i).joined.is_some());
        let some_out = devs.iter().any(|i| self.nodes[*i].present && self.dev(*i).powered && self.dev(*i).joined.is_none());
        if some_in && some_out {
            self.permit_joining(PERMIT_S);
            self.permit_until = self.now() + PERMIT_AGAIN_MS;
            self.note(format!("coordinator: permit joining for {PERMIT_S} s, for the chips still out of the network"));
        }
    }

    fn sync_joined(&mut self, i: usize) {
        let ext = self.dev(i).ext;
        let others: Vec<u64> = (0..self.nodes.len())
            .filter(|k| *k != i)
            .filter_map(|k| {
                let m = &self.nodes[k];
                m.dev.as_ref().and_then(|d| d.ext.or(d.joined.map(|j| j.1))).or(m.short.and_then(|s| self.w.coord.by_short.get(&s).copied()))
            })
            .collect();
        let mut ours = self.w.coord.devices.iter().filter(|d| ext.map_or(!others.contains(&d.ext), |e| e == d.ext));
        let now_joined = ours.find(|d| d.announced).map(|d| (d.short, d.ext));
        let who = self.who(i);
        match (self.dev(i).joined, now_joined) {
            (None, Some((short, ext))) => {
                self.w.air.keys.learn(Some(short), Some(ext));
                let d = self.dev_mut(i);
                d.joined = Some((short, ext));
                d.ext = Some(ext);
                let now = self.now();
                self.line(&format!("[{now:9.3} ms] {who}joined as {short:#06x} ({ext:016x})"));
                let mut b = short.to_le_bytes().to_vec();
                b.extend_from_slice(&ext.to_le_bytes());
                self.ring.push(i as u8, K_JOINED, now, b);
            }
            (Some((short, _)), None) => {
                self.dev_mut(i).joined = None;
                let now = self.now();
                let text = format!("{who}left the network: {short:#06x} associates anew");
                self.line(&format!("[{now:9.3} ms] {text}"));
                self.ring.push(i as u8, K_WORLD, now, text.into_bytes());
            }
            _ => {}
        }
    }

    fn link_status_neighbours(&mut self) {
        let shorts: Vec<(NodeId, u16, bool)> = (0..self.nodes.len())
            .filter_map(|k| {
                let m = &self.nodes[k];
                let short = m.short.or(m.dev.as_ref().and_then(|d| d.joined.map(|j| j.0)))?;
                Some((m.id, short, m.present && self.router_of(k) == Some(true)))
            })
            .collect();
        let r = self.range.borrow();
        for m in self.nodes.iter().filter(|m| m.kind == N_ROUTER && m.present) {
            let NodeId::Peer(p) = m.id else { continue };
            let nb: Vec<u16> =
                shorts.iter().filter(|(id, _, router)| *router && *id != m.id && r.on_air(m.id, *id) && r.rssi(m.id, *id) >= RSSI_FLOOR).map(|x| x.1).collect();
            self.w.peers[p as usize].ls_neighbours = Some(nb);
        }
    }

    fn router_of(&self, i: usize) -> Option<bool> {
        let m = &self.nodes[i];
        match m.kind {
            N_COORD | N_ROUTER => Some(true),
            N_END_DEVICE | N_SLEEPY => Some(false),
            _ => {
                let (short, _) = m.dev.as_ref()?.joined?;
                self.w.coord.dev_by_short(short).filter(|d| d.cap != 0).map(|d| d.cap & 0x02 != 0)
            }
        }
    }

    pub fn parent(&self, i: usize) -> Option<u16> {
        let m = &self.nodes[i];
        match m.kind {
            N_COORD => None,
            N_ROUTER | N_END_DEVICE | N_SLEEPY => m.present.then_some(0x0000),
            _ => {
                let d = m.dev.as_ref()?;
                let (short, _) = d.joined?;
                if self.router_of(i) == Some(false) {
                    if let Some(p) = d.poll_dst {
                        return Some(p);
                    }
                }
                Some(self.w.coord.dev_by_short(short).and_then(|d| d.parent).unwrap_or(0x0000))
            }
        }
    }

    pub fn nodes_table(&mut self) -> &[f64; NODES_LEN] {
        let mut out = [0.0; NODES_LEN];
        for i in 0..self.nodes.len() {
            let o = &mut out[i * NODE_STRIDE..(i + 1) * NODE_STRIDE];
            let m = &self.nodes[i];
            let (x, y) = self.place_of(i);
            let joined = match &m.dev {
                Some(d) => d.joined.map(|j| j.0),
                None => m.short.filter(|_| m.present),
            };
            let powered = m.dev.as_ref().map_or(m.present && (m.kind != N_COORD || !self.range.borrow().off_air.contains(&m.id)), |d| d.powered);
            o[0] = m.present as u8 as f64;
            o[1] = f64::from(m.kind);
            o[2] = x;
            o[3] = y;
            o[4] = powered as u8 as f64;
            o[5] = joined.is_some() as u8 as f64;
            o[6] = joined.map_or(-1.0, f64::from);
            o[7] = self.parent(i).map_or(-1.0, f64::from);
            o[8] = self.router_of(i).map_or(-1.0, |r| r as u8 as f64);
            o[9] = match &m.dev {
                Some(d) if d.powered => self.w.node(m.id).m.sleeping().map_or(-1.0, |(k, _)| Sleep::ALL.iter().position(|x| *x == k).unwrap_or(0) as f64),
                _ => -1.0,
            };
            o[10] = m.sent as f64;
            o[11] = m.last_sent;
            o[12] = m.dev.as_ref().map_or(0.0, |d| d.resets as f64);
        }
        self.nodes_out = out;
        &self.nodes_out
    }

    pub fn links_table(&mut self) -> &[f64] {
        let out = &mut self.links_out;
        out.fill(0.0);
        let r = self.range.borrow();
        let mut n = 0;
        for a in 0..self.nodes.len() {
            for b in a + 1..self.nodes.len() {
                let (ma, mb) = (&self.nodes[a], &self.nodes[b]);
                if !(ma.present && mb.present) {
                    continue;
                }
                let rssi = r.rssi(ma.id, mb.id);
                let o = &mut out[1 + n * LINK_STRIDE..1 + (n + 1) * LINK_STRIDE];
                let (ab, ba) = (r.heard.get(&(ma.id, mb.id)).copied().unwrap_or_default(), r.heard.get(&(mb.id, ma.id)).copied().unwrap_or_default());
                let on = r.on_air(ma.id, mb.id);
                o[0] = a as f64;
                o[1] = b as f64;
                o[2] = rssi.round();
                o[3] = f64::from(net::lqi_of(rssi.round() as i64));
                o[4] = if !on || rssi < RSSI_FLOOR { 0.0 } else if net::loss_at(rssi) > 0.0 { 1.0 } else { 2.0 };
                o[5] = if rssi < RSSI_FLOOR { 1.0 } else { net::loss_at(rssi) };
                o[6] = if ab.count > 0 { ab.at } else { -1.0 };
                o[7] = if ba.count > 0 { ba.at } else { -1.0 };
                o[8] = ab.count as f64;
                o[9] = ba.count as f64;
                n += 1;
            }
        }
        out[0] = n as f64;
        &self.links_out
    }

    fn decode(&mut self, a: AirFrame) -> CapFrame {
        let AirFrame { t0, t1, ch, who, psdu } = a;
        let who_name = self.w.air.name_of(who);
        let mut f = CapFrame { i: self.frames as usize - 1, t0, t1, ch, who, who_name, psdu, mac: None, nwk: None, aps: None };
        let keys = &mut self.w.air.keys;
        let Some(m) = mac_parse(&f.psdu) else { return f };
        if m.ty == 3 && m.payload.first() == Some(&0x02) && m.payload.len() >= 4 && m.dmode == 3 {
            let short = u16::from_le_bytes([m.payload[1], m.payload[2]]);
            if m.payload[3] == 0 {
                keys.learn(Some(short), m.dst);
            }
        }
        let is_data = m.ty == 1 && !m.payload.is_empty();
        let (mac_src, smode, payload) = (m.src, m.smode, m.payload.clone());
        f.mac = Some(m);
        if !is_data {
            return f;
        }
        let Some(n) = nwk_parse(&payload, keys) else { return f };
        if n.ver != 2 || (n.ty != NWK_DATA && n.ty != NWK_CMD) {
            return f;
        }
        if n.sec_src.is_some() && smode == 2 {
            keys.learn(mac_src.map(|s| s as u16), n.sec_src);
        }
        let (src, ty, pl) = (n.src, n.ty, n.payload.clone());
        f.nwk = Some(n);
        let Some(pl) = pl else { return f };
        if ty != NWK_DATA {
            return f;
        }
        let a = aps_parse(&pl, keys, Some(src));
        if let Some(a) = &a {
            if let Some(p) = &a.payload {
                if a.ty == APS_CMD && a.cmd == Some(0x05) && p.len() >= 18 {
                    if (p[1] == 0x01 || p[1] == 0x05) && p.len() >= 19 {
                        keys.set_nwk(p[18], p[2..18].try_into().unwrap());
                    } else if p[1] == 0x03 || p[1] == 0x04 {
                        keys.add_link(p[2..18].try_into().unwrap());
                    }
                }
                if a.ty == APS_DATA && a.profile == Some(0) && a.cluster == Some(0x0013) && p.len() >= 11 {
                    let short = u16::from_le_bytes([p[1], p[2]]);
                    let ext = u64::from_le_bytes(p[3..11].try_into().unwrap());
                    keys.learn(Some(short), Some(ext));
                }
            }
        }
        f.aps = a;
        f
    }

    fn zcl_record(&mut self, who: Option<usize>, c: &CapFrame) -> Option<(usize, Vec<u8>)> {
        let a = c.aps.as_ref().filter(|a| a.ty == APS_DATA && a.frag.unwrap_or(0) == 0)?;
        let src = c.nwk.as_ref()?.src;
        let sender = who.filter(|i| self.nodes[*i].dev.is_some());
        if src == 0x0000 {
            return None;
        }
        let i = self.short_node(src).or(sender)?;
        let key = (src, a.counter?);
        if self.recent_aps.contains(&key) {
            return None;
        }
        let b = zcl_body(src, a, c)?;
        self.recent_aps.push_back(key);
        if self.recent_aps.len() > RECENT_APS {
            self.recent_aps.pop_front();
        }
        Some((i, b))
    }

    fn sleepy_child(&self, short: u16) -> bool {
        self.w.coord.dev_by_short(short).is_some_and(|d| d.cap & 0x08 == 0 && d.parent.is_none())
    }

    pub fn zcl_to(&mut self, to: To, cluster: u16, cmd: u8, payload: &[u8], mfg: Option<u16>, general: bool) -> Option<u8> {
        let (short, _) = self.joined()?;
        if let (To::Endpoint(ep), None, true) = (to, mfg, self.sleepy_child(short)) {
            let air = &mut self.w.air;
            return Some(self.w.coord.zcl_send_with(air, short, ep, cluster, cmd, payload, 0x0104, !general, false, None, false));
        }
        let mut o = Tx::new();
        if let Some(m) = mfg {
            o = o.mfg(m);
        }
        o.general = general;
        let dst = match to {
            To::Endpoint(ep) => {
                o = o.ep(ep);
                short
            }
            To::Group(g) => {
                o = o.group(g);
                0xFFFD
            }
        };
        let (st, air) = self.w.st(NodeId::Coord);
        st.tx_zcl(air, dst, cluster, cmd, payload, &o).zcl_seq
    }

    pub fn zdo(&mut self, cluster: u16, payload: &[u8]) -> Option<u8> {
        let (short, _) = self.joined()?;
        if self.sleepy_child(short) {
            let air = &mut self.w.air;
            return Some(self.w.coord.zdo_send(air, short, cluster, payload));
        }
        let (st, air) = self.w.st(NodeId::Coord);
        st.tx_zdo(air, short, cluster, payload, &Tx::new()).zdo_seq
    }

    pub fn zcl(&mut self, cluster: u16, cmd: u8, payload: &[u8]) -> bool {
        let Some((short, _)) = self.joined() else { return false };
        let (st, air) = self.w.st(NodeId::Coord);
        st.tx_zcl(air, short, cluster, cmd, payload, &Tx::new());
        true
    }

    pub fn permit_joining(&mut self, seconds: u8) {
        let air = &mut self.w.air;
        self.w.coord.permit_joining(air, seconds);
    }

    pub fn take_log(&mut self) -> String {
        std::mem::take(&mut self.text)
    }

    pub fn take_records(&mut self, out: &mut Vec<u8>) {
        self.ring.take_into(out);
    }

    pub fn pin_drive(&mut self, port: usize, pin: usize) -> f64 {
        let i = self.sel;
        self.node_mut(i).m.pin_drive(port, pin)
    }

    pub fn observe(&mut self) -> &[f64; OBS_LEN] {
        let i = self.sel;
        let id = self.nodes[i].id;
        let now = self.now();
        let off = self.w.t_off(id);
        let (rx_on, tx) = {
            let a = self.w.node(id).activity();
            (a.radio.rx_on_ms, a.radio.tx_ms)
        };
        let counter = self.counter_of(i);
        let frames = self.frames;
        let sent = self.nodes[i].sent;
        let (log_bytes, records, dropped, ring_bytes, log_dropped, pcap_len, pcap_dropped) =
            (self.text.len(), self.ring.produced(), self.ring.dropped, self.ring.bytes(), self.text_dropped, self.pcap.len(), self.pcap.dropped);
        let Sim { w, nodes, .. } = self;
        let d = nodes[i].dev.as_deref().unwrap();
        let m = &mut w.node_mut(id).m;
        let a = m.activity();
        let mut o = [0.0; OBS_LEN];
        o[O_NOW] = now;
        o[O_CYCLES] = m.cycles as f64;
        o[O_RESETS] = d.resets as f64;
        o[O_FRAMES] = frames as f64;
        o[O_JOINED] = d.joined.is_some() as u8 as f64;
        o[O_SHORT] = d.joined.map(|j| j.0 as f64).unwrap_or(-1.0);
        o[O_AWAKE_MS] = a.awake_ms;
        o[O_SLEEP_MS] = a.sleep_ms();
        o[O_STALL_MS] = a.stall_ms;
        o[O_RX_ON_MS] = rx_on;
        o[O_TX_MS] = tx;
        for p in 0..4 {
            o[O_PADS + p] = m.pad_levels(p).0 as f64;
        }
        for ch in 0..6 {
            o[O_DUTY + ch] = m.pwm_duty(ch);
        }
        o[O_PWM_EN] = ((m.regs[0x780] & 0x3e) | (m.regs[0x781] & 1)) as f64;
        o[O_PC] = m.r[15] as f64;
        for k in 0..OBS_PINS {
            o[O_PINS + k] = m.pin_drive(k / 8, k % 8);
        }
        o[O_DUT_FRAMES] = sent as f64;
        o[O_LOG_BYTES] = log_bytes as f64;
        o[O_VERSION] = API_VERSION as f64;
        o[O_RECORDS] = records as f64;
        o[O_RECORDS_DROPPED] = dropped as f64;
        o[O_RING_BYTES] = ring_bytes as f64;
        o[O_LOG_DROPPED] = log_dropped as f64;
        o[O_PCAP_FRAMES] = pcap_len as f64;
        o[O_PCAP_DROPPED] = pcap_dropped as f64;
        if !d.powered {
            o[O_PADS..O_PADS + 4].fill(0.0);
            o[O_DUTY..O_DUTY + 6].fill(0.0);
            o[O_PINS..].fill(0.0);
            o[O_PWM_EN] = 0.0;
        }
        let sleeping = m.sleeping().filter(|_| d.powered);
        o[O_SLEEP] = sleeping.map_or(-1.0, |(k, _)| Sleep::ALL.iter().position(|x| *x == k).unwrap_or(0) as f64);
        o[O_SLEEP_SINCE] = sleeping.map_or(-1.0, |(_, since)| since + off);
        o[O_WAKES] = d.wakes as f64;
        o[O_WAKE_AT] = d.last_wake.map_or(-1.0, |w| w.0);
        o[O_WAKE_SOURCE] = d.last_wake.map_or(0.0, |w| w.1 as f64);
        o[O_POWER] = d.powered as u8 as f64;
        o[O_CAUSE] = d.cause as f64;
        o[O_COUNTER] = counter.map_or(-1.0, f64::from);
        o[O_UP_MS] = if d.powered { now - d.started_at } else { 0.0 };
        if let Some(p) = &d.plan {
            o[O_PLAN_MS] = PLAN_MS;
            o[O_PLAN_DONE_MS] = if p.phase == Phase::Run { (now - p.t0).min(PLAN_MS) } else { 0.0 };
            o[O_PLAN_STEP] = p.ons_done() as f64;
            o[O_PLAN_STEPS] = PLAN_ONS as f64;
        }
        o[O_NODE] = i as f64;
        o[O_NODES] = nodes.len() as f64;
        self.obs = o;
        &self.obs
    }

    fn meter_step(&mut self, i: usize) {
        let now = self.now();
        let Sim { w, nodes, .. } = self;
        let m = &mut nodes[i];
        let d = m.dev.as_deref_mut().unwrap();
        d.meter.integrate(now);
        d.meter.resample(&mut w.node_mut(m.id).m, d.powered);
    }

    pub fn activity(&mut self, out: &mut [f64; ACT_LEN]) {
        let i = self.sel;
        self.meter_step(i);
        let id = self.nodes[i].id;
        let a = self.w.node(id).activity();
        let now = self.now();
        self.dev(i).meter.read(now, &a, &self.w.node(id).m, out);
    }

    pub fn pins(&mut self, out: &mut [f64; PINS_LEN]) {
        let i = self.sel;
        let powered = self.dev(i).powered;
        let m = &mut self.node_mut(i).m;
        let pads: [(u8, u8); 4] = std::array::from_fn(|p| m.pad_levels(p));
        for k in 0..OBS_PINS {
            let (port, pin) = (k / 8, k % 8);
            let o = &mut out[k * PIN_STRIDE..(k + 1) * PIN_STRIDE];
            let (func, ch, inv) = match m.pin_function(port, pin) {
                PinFunction::Gpio { output: false } => (F_GPIO_IN, -1.0, false),
                PinFunction::Gpio { output: true } => (F_GPIO_OUT, -1.0, false),
                PinFunction::Pwm(p) => (F_PWM, p.channel as f64, p.inverted),
                PinFunction::Other(_) => (F_OTHER, -1.0, false),
            };
            o[0] = func as f64;
            o[1] = m.pin_mux(port, pin) as f64;
            o[2] = m.pin_output_level(port, pin) as u8 as f64;
            o[3] = (pads[port].0 >> pin & 1) as f64;
            o[4] = (pads[port].1 >> pin & 1) as f64;
            o[5] = m.pin_pull(port, pin) as f64;
            o[6] = ch;
            o[7] = inv as u8 as f64;
            if !powered {
                o[2..5].fill(0.0);
            }
        }
        let clock = m.sysclk() as f64;
        for ch in 0..PWM_CHANNELS {
            let p = m.pwm_state(ch);
            let o = &mut out[PINS_PWM_AT + ch * PWM_STRIDE..PINS_PWM_AT + (ch + 1) * PWM_STRIDE];
            let pwm_clock = clock / (p.div as f64 + 1.0);
            o[0] = p.enabled as u8 as f64;
            o[1] = p.inverted as u8 as f64;
            o[2] = p.max as f64;
            o[3] = p.cmp as f64;
            o[4] = if p.max > 0 { pwm_clock / p.max as f64 } else { 0.0 };
            o[5] = m.pwm_duty(ch);
            o[6] = pwm_clock;
            o[7] = 0.0;
            if !powered {
                o[0] = 0.0;
                o[5] = 0.0;
            }
        }
    }

    pub fn hold_pin(&mut self, index: usize, level: Option<bool>) -> Result<(), String> {
        if index >= OBS_PINS {
            return Err(format!("pin {index}: 0..31"));
        }
        let port = [Port::A, Port::B, Port::C, Port::D][index / 8];
        let pin = Pin { port, bit: (index % 8) as u8 };
        let id = self.sel_id();
        let node = self.w.node(id);
        node.release(pin, HELD_FROM);
        if let Some(l) = level {
            node.press(pin, l, HELD_FROM, f64::MAX);
        }
        Ok(())
    }

    pub fn summary(&mut self) -> String {
        let o = *self.observe();
        let mut s = String::new();
        let _ = write!(
            s,
            "t={:.0} ms cycles={} frames={} dut_frames={} joined={} awake={:.0} ms rx_on={:.0} ms tx={:.1} ms",
            o[O_NOW], o[O_CYCLES], o[O_FRAMES], o[O_DUT_FRAMES], o[O_JOINED], o[O_AWAKE_MS], o[O_RX_ON_MS], o[O_TX_MS]
        );
        s
    }
}
