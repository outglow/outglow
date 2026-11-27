use std::cell::RefCell;
use std::fmt::Write as _;
use std::rc::Rc;

use bulb_core::reset::{WordStore, COMMIT_MS, LONG_MS, SEQUENCE};

use scenarios::air::{AirFrame, Log, NodeId, World};
use scenarios::coord::{Coord, NWK_KEY, TCLK_DEFAULT};
use scenarios::frames::{aps_parse, mac_parse, nwk_parse, Keys, APS_CMD, APS_DATA, NWK_CMD, NWK_DATA};
use scenarios::session::CapFrame;
use scenarios::station::Tx;
use tc32emu::{PinFunction, Range, Sleep};
use zbnode::{Node, Pin, Port};

pub mod exports;
pub mod fwlog;
pub mod layout;
pub mod meter;
pub mod records;
pub mod zcl;

pub use layout::*;
use meter::Meter;
use records::{FrameRing, Ring, RING_BYTES};

pub const AIR_KEEP: usize = 8;
pub const LOG_KEEP: usize = 8;
pub const TEXT_BYTES: usize = 64 * 1024;
pub const FWLOG_STEP_MS: f64 = 50.0;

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

pub struct Sim {
    pub w: World,
    img: Vec<u8>,
    shift: usize,
    world_lines: Rc<RefCell<Vec<String>>>,
    text: String,
    text_dropped: u64,
    seen: usize,
    frames: u64,
    dut_frames: u64,
    resets: u64,
    powered: bool,
    cause: u8,
    started_at: f64,
    unlogged: Option<(f64, u8)>,
    counter_at: Option<usize>,
    plan: Option<Plan>,
    ext: Option<u64>,
    pub ring: Ring,
    pub pcap: FrameRing,
    pub joined: Option<(u16, u64)>,
    last_aps: Option<(u16, u8)>,
    pub log_frames: bool,
    pub obs: [f64; OBS_LEN],
    pub fw: Option<fwlog::Reader>,
    fw_resets: i64,
    meter: Meter,
    wakes: u64,
    last_wake: Option<(f64, u8)>,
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

impl Sim {
    pub fn new(img: &[u8], o: Options) -> Result<Sim, String> {
        let shift = o.shift.unwrap_or_else(|| scenarios::image::link_shift(img, None));
        let mut node = Node::new(img, o.cpi, shift)?;
        if let Some((at, size)) = o.idle {
            node.idle = vec![Range { lo: at & !1, hi: (at & !1) + size }];
        }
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
        let mut s = Sim {
            w,
            img: img.to_vec(),
            shift: shift.max(0) as usize,
            world_lines,
            text: String::new(),
            text_dropped: 0,
            seen: 0,
            frames: 0,
            dut_frames: 0,
            resets: 0,
            powered: true,
            cause: C_POWER_ON,
            started_at: 0.0,
            unlogged: Some((0.0, C_POWER_ON)),
            counter_at: None,
            plan: None,
            ext: None,
            ring: Ring::new(RING_BYTES),
            pcap: FrameRing::new(PCAP_FRAMES),
            joined: None,
            last_aps: None,
            log_frames: o.log_frames,
            obs: [0.0; OBS_LEN],
            fw: None,
            fw_resets: 0,
            meter: Meter::new(0.0),
            wakes: 0,
            last_wake: None,
        };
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
        self.w.now()
    }

    pub fn set_coordinator(&mut self, present: bool) {
        self.w.air.block(NodeId::Dut, NodeId::Coord, !present);
    }

    pub fn set_fwlog(&mut self, addr: Option<u32>) {
        self.fw = addr.map(fwlog::Reader::new);
        self.fw_resets = self.w.air.dut.resets;
        self.read_fwlog();
    }

    fn read_fwlog(&mut self) {
        let Some(fw) = self.fw.as_mut() else { return };
        let dut = &self.w.air.dut;
        if dut.resets != self.fw_resets {
            self.fw_resets = dut.resets;
            fw.restart();
        }
        let mut out = Vec::new();
        fw.read(&dut.m.sram, dut.m.ms() + self.w.air.t_off, dut.m.stimer_now(), &mut out);
        for e in &out {
            self.ring.push(K_FIRMWARE, e.t, fwlog::body(e));
        }
    }

    fn read_wakes(&mut self) {
        let off = self.w.air.t_off;
        let sleeps = Sleep::ALL;
        for w in std::mem::take(&mut self.w.air.dut.m.wakes) {
            let t = w.ms + off;
            let kind = sleeps.iter().position(|k| *k == w.sleep).unwrap_or(0) as u8;
            let mut b = vec![0u8; WAKE_LEN];
            b[0] = w.status;
            b[1] = kind;
            b[8..16].copy_from_slice(&(w.from_ms + off).to_le_bytes());
            self.ring.push(K_WAKE, t, b);
            self.wakes += 1;
            self.last_wake = Some((t, w.status));
        }
    }

    pub fn run(&mut self, ms: f64) -> Result<(), String> {
        let t = self.w.now() + ms;
        let r = self.run_to(t);
        self.read_fwlog();
        self.sync();
        if let Err(e) = &r {
            let now = self.now();
            self.line(&format!("[{now:9.3} ms] stopped: {e}"));
            self.ring.push(K_STOPPED, now, e.clone().into_bytes());
        }
        r
    }

    fn run_to(&mut self, t: f64) -> Result<(), String> {
        loop {
            self.plan_due()?;
            let to = self.plan_next().map_or(t, |p| p.min(t)).min(self.meter.next());
            let to = if self.fw.is_some() { to.min(self.now() + FWLOG_STEP_MS) } else { to };
            self.w.run_ms(to)?;
            self.read_fwlog();
            self.read_wakes();
            self.meter_step();
            if self.now() >= t {
                return self.plan_due();
            }
        }
    }

    pub fn powered(&self) -> bool {
        self.powered
    }

    pub fn set_counter_at(&mut self, at: Option<usize>) -> Result<(), String> {
        let size = self.w.air.dut.m.flash.mem.len();
        match at {
            Some(a) if a % SECTOR != 0 || a + SECTOR > size => Err(format!("counter sector {a:#x}: a 4 KiB sector below {size:#x}")),
            _ => {
                self.counter_at = at;
                Ok(())
            }
        }
    }

    pub fn counter(&self) -> Option<u8> {
        let at = self.counter_at?;
        bulb_core::reset::count(&Flash(&self.w.air.dut.m.flash.mem, at))
    }

    fn note(&mut self, text: String) {
        let now = self.now();
        self.world_line(format!("[{now:9.3} ms] {text}"));
    }

    fn log_start(&mut self) {
        let Some((t, cause)) = self.unlogged.take() else { return };
        let counter = self.counter();
        let mut b = (self.resets as u32).to_le_bytes().to_vec();
        b.extend_from_slice(&[cause, counter.unwrap_or(NO_COUNTER)]);
        self.ring.push(K_RESET, t, b);
        let why = ["power-on", "RESETB", "watchdog", "software reset"].get(cause as usize).unwrap_or(&"?");
        let counter = counter.map_or(String::new(), |c| format!(", power-on counter {c}"));
        let n = self.resets;
        let start = if n == 0 { "start".to_string() } else { format!("restart #{n}") };
        self.line(&format!("[{t:9.3} ms] {start}: {why}{counter}"));
    }

    fn started(&mut self, cause: u8, t: f64) {
        self.log_start();
        self.resets += 1;
        self.cause = cause;
        self.started_at = t;
        self.unlogged = Some((t, cause));
    }

    pub fn power(&mut self, on: bool) -> Result<(), String> {
        if self.plan.take().is_some() {
            self.note("factory reset: the sequence is broken off".into());
        }
        self.set_power(on)
    }

    fn set_power(&mut self, on: bool) -> Result<(), String> {
        if on == self.powered {
            return Ok(());
        }
        let now = self.now();
        self.meter.integrate(now);
        self.meter.power(on, now);
        self.log_start();
        if !on {
            self.w.power_off(NodeId::Dut);
            self.powered = false;
            self.meter.resample(&mut self.w.air.dut.m, false);
            self.note("power off".into());
            return Ok(());
        }
        self.w.air.dut.m.sram.fill(0);
        self.w.power_on(NodeId::Dut)?;
        self.powered = true;
        self.meter.resample(&mut self.w.air.dut.m, true);
        self.note("power on".into());
        let now = self.now();
        self.started(C_POWER_ON, now);
        Ok(())
    }

    pub fn reset(&mut self) -> Result<(), String> {
        if !self.powered {
            return Err("the chip has no power: RESETB does nothing".into());
        }
        if self.plan.take().is_some() {
            self.note("factory reset: the sequence is broken off".into());
        }
        self.w.soft_reset(false)?;
        self.note("RESETB pulled low and let go".into());
        let now = self.now();
        self.started(C_RESETB, now);
        Ok(())
    }

    pub fn erase_nv(&mut self) -> Result<(), String> {
        self.plan = None;
        self.set_power(false)?;
        let f = &mut self.w.air.dut.m.flash.mem;
        f.fill(0xFF);
        for at in [0, self.shift] {
            let n = self.img.len().min(f.len().saturating_sub(at));
            f[at..at + n].copy_from_slice(&self.img[..n]);
        }
        self.note("flash erased but for the image".into());
        self.set_power(true)
    }

    pub fn factory_reset(&mut self) -> Result<(), String> {
        self.plan = None;
        self.note("factory reset: the stock power-on sequence".into());
        let now = self.now();
        let phase = if self.powered && self.counter() != Some(0) && self.cause != C_POWER_ON {
            self.set_power(false)?;
            Phase::Restart(now + CUT_MS)
        } else {
            self.set_power(true)?;
            Phase::Wait
        };
        self.plan = Some(Plan { phase, t0: now, steps: Vec::new(), next: 0 });
        self.plan_due()
    }

    fn plan_ready(&self) -> bool {
        self.counter() == Some(0) || self.now() - self.started_at >= SETTLE_MS
    }

    fn plan_due(&mut self) -> Result<(), String> {
        loop {
            let now = self.now();
            let ready = self.plan.as_ref().is_some_and(|p| p.phase == Phase::Wait) && self.plan_ready();
            let Some(p) = self.plan.as_mut() else { return Ok(()) };
            if let Phase::Restart(at) = p.phase {
                if at > now {
                    return Ok(());
                }
                p.phase = Phase::Wait;
                self.set_power(true)?;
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
                self.plan = None;
                return Ok(());
            };
            if at > now {
                return Ok(());
            }
            p.next += 1;
            let k = p.ons_done();
            if p.next == p.steps.len() {
                self.plan = None;
            }
            self.set_power(on)?;
            if on {
                self.note(format!("factory reset: power-on {k} of {PLAN_ONS}{}", if k == PLAN_ONS { ", the one that resets" } else { "" }));
            }
        }
    }

    fn plan_next(&self) -> Option<f64> {
        let p = self.plan.as_ref()?;
        match p.phase {
            Phase::Restart(at) => Some(at),
            Phase::Wait => Some(self.now() + WAIT_POLL_MS),
            Phase::Run => p.steps.get(p.next).map(|s| s.0),
        }
    }

    fn can_forget_frames(&self) -> bool {
        self.w.air.channel.is_none() && !self.w.ble_retry && !self.w.busy_retry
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
        let mut r = self.w.air.dut.ble_radio.b();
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

    fn sync(&mut self) {
        let lines = std::mem::take(&mut *self.world_lines.borrow_mut());
        for l in lines {
            let now = self.now();
            let (t, text) = split_time(&l).unwrap_or((now, &l));
            self.ring.push(K_WORLD, t, text.as_bytes().to_vec());
            self.line(&l);
            if let Some(cause) = text.strip_prefix("RESET firmware: ") {
                self.started(if cause.starts_with("watchdog") { C_WATCHDOG } else { C_SOFTWARE }, t);
            }
        }
        let n = self.w.air.frames.len();
        for i in self.seen..n {
            let f = self.w.air.frames[i].clone();
            self.frames += 1;
            if f.who == NodeId::Dut {
                self.dut_frames += 1;
            }
            let t0 = f.t0;
            self.pcap.push(t0, &f.psdu);
            let frame_seq = self.ring.push(K_FRAME, t0, frame_body(&f));
            let c = self.decode(f);
            self.ring.push(K_LAYERS, t0, layers_body(frame_seq, &c));
            if c.who == NodeId::Dut {
                if let Some(b) = self.zcl_body(&c) {
                    self.ring.push(K_ZCL, t0, b);
                }
            }
            if let Some(b) = c.zcl().and_then(|z| zcl::attrs_body(frame_seq, &z)) {
                self.ring.push(K_ATTRS, t0, b);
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
        self.forget_logs();
        if self.unlogged.is_some_and(|(t, _)| !self.powered || self.now() - t >= COUNTED_MS) {
            self.log_start();
        }
        let ext = self.ext;
        let mut ours = self.w.coord.devices.iter().filter(|d| ext.is_none_or(|e| e == d.ext));
        let now_joined = ours.find(|d| d.announced).map(|d| (d.short, d.ext));
        match (self.joined, now_joined) {
            (None, Some((short, ext))) => {
                self.w.air.keys.learn(Some(short), Some(ext));
                self.joined = Some((short, ext));
                self.ext = Some(ext);
                let now = self.now();
                self.line(&format!("[{now:9.3} ms] joined as {short:#06x} ({ext:016x})"));
                let mut b = short.to_le_bytes().to_vec();
                b.extend_from_slice(&ext.to_le_bytes());
                self.ring.push(K_JOINED, now, b);
            }
            (Some((short, _)), None) => {
                self.joined = None;
                let now = self.now();
                let text = format!("left the network: {short:#06x} associates anew");
                self.line(&format!("[{now:9.3} ms] {text}"));
                self.ring.push(K_WORLD, now, text.into_bytes());
            }
            _ => {}
        }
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

    fn zcl_body(&mut self, c: &CapFrame) -> Option<Vec<u8>> {
        let a = c.aps.as_ref().filter(|a| a.ty == APS_DATA && a.frag.unwrap_or(0) == 0)?;
        let src = c.nwk.as_ref()?.src;
        let key = (src, a.counter?);
        if self.last_aps == Some(key) {
            return None;
        }
        let b = zcl_body(src, a, c)?;
        self.last_aps = Some(key);
        Some(b)
    }

    fn sleepy_child(&self, short: u16) -> bool {
        self.w.coord.dev_by_short(short).is_some_and(|d| d.cap & 0x08 == 0 && d.parent.is_none())
    }

    pub fn zcl_to(&mut self, to: To, cluster: u16, cmd: u8, payload: &[u8], mfg: Option<u16>, general: bool) -> Option<u8> {
        let (short, _) = self.joined?;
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
        let (short, _) = self.joined?;
        if self.sleepy_child(short) {
            let air = &mut self.w.air;
            return Some(self.w.coord.zdo_send(air, short, cluster, payload));
        }
        let (st, air) = self.w.st(NodeId::Coord);
        st.tx_zdo(air, short, cluster, payload, &Tx::new()).zdo_seq
    }

    pub fn zcl(&mut self, cluster: u16, cmd: u8, payload: &[u8]) -> bool {
        let Some((short, _)) = self.joined else { return false };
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
        self.w.air.dut.m.pin_drive(port, pin)
    }

    pub fn observe(&mut self) -> &[f64; OBS_LEN] {
        let (rx_on, tx) = {
            let a = self.w.air.dut.activity();
            (a.radio.rx_on_ms, a.radio.tx_ms)
        };
        let m = &mut self.w.air.dut.m;
        let a = m.activity();
        let mut o = [0.0; OBS_LEN];
        o[O_NOW] = self.w.air.t;
        o[O_CYCLES] = m.cycles as f64;
        o[O_RESETS] = self.resets as f64;
        o[O_FRAMES] = self.frames as f64;
        o[O_JOINED] = self.joined.is_some() as u8 as f64;
        o[O_SHORT] = self.joined.map(|j| j.0 as f64).unwrap_or(-1.0);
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
        for i in 0..OBS_PINS {
            o[O_PINS + i] = m.pin_drive(i / 8, i % 8);
        }
        o[O_DUT_FRAMES] = self.dut_frames as f64;
        o[O_LOG_BYTES] = self.text.len() as f64;
        o[O_VERSION] = API_VERSION as f64;
        o[O_RECORDS] = self.ring.produced() as f64;
        o[O_RECORDS_DROPPED] = self.ring.dropped as f64;
        o[O_RING_BYTES] = self.ring.bytes() as f64;
        o[O_LOG_DROPPED] = self.text_dropped as f64;
        o[O_PCAP_FRAMES] = self.pcap.len() as f64;
        o[O_PCAP_DROPPED] = self.pcap.dropped as f64;
        if !self.powered {
            o[O_PADS..O_PADS + 4].fill(0.0);
            o[O_DUTY..O_DUTY + 6].fill(0.0);
            o[O_PINS..].fill(0.0);
            o[O_PWM_EN] = 0.0;
        }
        let sleeping = self.w.air.dut.m.sleeping().filter(|_| self.powered);
        o[O_SLEEP] = sleeping.map_or(-1.0, |(k, _)| Sleep::ALL.iter().position(|x| *x == k).unwrap_or(0) as f64);
        o[O_SLEEP_SINCE] = sleeping.map_or(-1.0, |(_, since)| since + self.w.air.t_off);
        o[O_WAKES] = self.wakes as f64;
        o[O_WAKE_AT] = self.last_wake.map_or(-1.0, |w| w.0);
        o[O_WAKE_SOURCE] = self.last_wake.map_or(0.0, |w| w.1 as f64);
        o[O_POWER] = self.powered as u8 as f64;
        o[O_CAUSE] = self.cause as f64;
        o[O_COUNTER] = self.counter().map_or(-1.0, f64::from);
        o[O_UP_MS] = if self.powered { self.now() - self.started_at } else { 0.0 };
        if let Some(p) = &self.plan {
            o[O_PLAN_MS] = PLAN_MS;
            o[O_PLAN_DONE_MS] = if p.phase == Phase::Run { (self.now() - p.t0).min(PLAN_MS) } else { 0.0 };
            o[O_PLAN_STEP] = p.ons_done() as f64;
            o[O_PLAN_STEPS] = PLAN_ONS as f64;
        }
        self.obs = o;
        &self.obs
    }

    fn meter_step(&mut self) {
        let now = self.now();
        self.meter.integrate(now);
        self.meter.resample(&mut self.w.air.dut.m, self.powered);
    }

    pub fn activity(&mut self, out: &mut [f64; ACT_LEN]) {
        self.meter_step();
        let a = self.w.air.dut.activity();
        let now = self.now();
        self.meter.read(now, &a, &self.w.air.dut.m, out);
    }

    pub fn pins(&mut self, out: &mut [f64; PINS_LEN]) {
        let m = &mut self.w.air.dut.m;
        let pads: [(u8, u8); 4] = std::array::from_fn(|p| m.pad_levels(p));
        for i in 0..OBS_PINS {
            let (port, pin) = (i / 8, i % 8);
            let o = &mut out[i * PIN_STRIDE..(i + 1) * PIN_STRIDE];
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
            if !self.powered {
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
            if !self.powered {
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
        self.w.air.dut.release(pin, HELD_FROM);
        if let Some(l) = level {
            self.w.air.dut.press(pin, l, HELD_FROM, f64::MAX);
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
