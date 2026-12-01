use std::cell::{RefCell, RefMut};
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use tc32emu::{stop_err, Error, Machine, RegReadHook, RegWriteHook};

pub const ASLEEP: &str = "node asleep";

const US_PER_BYTE: i64 = 32;
const SHR_PHR: i64 = 6;
const TICKS_PER_US: f64 = 16.0;
const STATUS_RX: u8 = 0x01;
const STATUS_TX: u8 = 0x02;
const IRQ_SOURCE_RF: u32 = 1 << 13;
const TURNAROUND_MS: f64 = 0.192;
const LEND_KEEP_MS: f64 = 10.0;

pub fn crc16_kermit(b: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &x in b {
        crc ^= x as u16;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = crc >> 1 ^ 0x8408;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

pub fn airtime_ms(n: usize) -> f64 {
    ((SHR_PHR + n as i64) * US_PER_BYTE) as f64 / 1000.0
}

pub const INSTALL_8258_WRITES: [usize; 2] = [0x74F, 0x74C];

pub fn install_8258(next: Option<RegWriteHook>) -> RegWriteHook {
    Rc::new(move |m: &mut Machine, o: usize, size: usize, val: u32| {
        if o <= 0x74F && 0x74F < o + size {
            let b = (val >> (8 * (0x74F - o) as u32)) as u8;
            let mut cur = m.regs[0x74A] as u32;
            if b & 1 != 0 {
                cur |= 2;
            } else if b & 2 != 0 {
                cur &= !2;
            }
            m.reg_write(0x74A, 1, cur)?;
        }
        if o <= 0x74C && 0x74C < o + size {
            let b = (val >> (8 * (0x74C - o) as u32)) as u8;
            if b & 0x02 != 0 {
                m.regs[0x748] |= 0x04;
            } else {
                m.regs[0x748] &= !0x04;
            }
            if size == 1 {
                m.regs[0x74C] = b;
                return Ok(true);
            }
        }
        match &next {
            Some(n) => n(m, o, size, val),
            None => Ok(false),
        }
    })
}

type EvFn = Box<dyn FnOnce(&mut Machine)>;

struct Event {
    t: f64,
    #[allow(dead_code)]
    seq: i64,
    f: EvFn,
}

struct RxAir {
    t0: f64,
    t1: f64,
    ok: bool,
    collided: bool,
    asleep: bool,
    off: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Span {
    since: Option<f64>,
    total: f64,
}

impl Span {
    fn set(&mut self, on: bool, at: f64) {
        match (self.since, on) {
            (None, true) => self.since = Some(at),
            (Some(t), false) => {
                self.total += at - t;
                self.since = None;
            }
            (None, false) | (Some(_), true) => {}
        }
    }

    fn total(&self, at: f64) -> f64 {
        self.total + self.since.map_or(0.0, |t| at - t)
    }

    fn restart(&mut self, at: f64) {
        *self = Span { since: self.since.map(|_| at), total: 0.0 };
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RadioActivity {
    pub rx_on_ms: f64,
    pub tx_ms: f64,
    pub tx_mode_ms: f64,
}

#[derive(Clone, Copy, Debug)]
struct Lend {
    rx_off: f64,
    ble_from: f64,
    ble_to: f64,
    rx_on: f64,
}

#[derive(Clone, Debug)]
pub struct RxFate {
    pub t0: f64,
    pub t1: f64,
    pub fcs: u16,
    pub len: usize,
    pub fate: &'static str,
    pub cleared: Option<(f64, u32)>,
}

fn off_reason(m: &Machine, tx_busy: bool) -> Option<&'static str> {
    let g = &m.regs;
    if !zigbee_mode(m) {
        Some("BLE mode")
    } else if tx_busy {
        Some("transmitting")
    } else if g[0xF02] & 0x10 != 0 {
        Some("TX mode")
    } else if g[0xF02] & 0x20 == 0 {
        Some("RX state off")
    } else if g[0x428] & 0x01 == 0 {
        Some("RX disabled")
    } else {
        None
    }
}

fn fcs_of(p: &[u8]) -> u16 {
    let n = p.len();
    if n >= 2 {
        u16::from_le_bytes([p[n - 2], p[n - 1]])
    } else {
        0
    }
}

#[derive(Clone, Debug)]
pub struct Frame {
    pub t0: f64,
    pub t1: f64,
    pub channel: i64,
    pub psdu: Vec<u8>,
}

pub struct Radio154State {
    sched: VecDeque<Event>,
    seq: i64,
    tx_busy: bool,
    rx: BTreeMap<i64, RxAir>,
    rx_id: i64,
    rssi_now: u8,
    pub tx_pending: VecDeque<Frame>,
    pub sent: i64,
    pub received: i64,
    pub dropped: BTreeMap<String, i64>,
    pub collisions: i64,
    pub bad_fcs: i64,
    pub rx_log: Option<Vec<RxFate>>,
    rx_pending: Option<usize>,
    pub stop_uncommitted: bool,
    track_leads: bool,
    tx_mode_since: Option<f64>,
    pub tx_leads: Vec<Option<f32>>,
    rx_off_at: Option<f64>,
    ble_span: Option<(f64, f64)>,
    lends: VecDeque<Lend>,
    rx_span: Span,
    tx_mode_span: Span,
    tx_air_ms: f64,
}

impl Radio154State {
    fn track_lend(&mut self, m: &Machine) {
        if self.rx_log.is_none() {
            return;
        }
        let now = m.ms();
        if rx_on(m) && !self.tx_busy {
            if let (Some(rx_off), Some((ble_from, ble_to))) = (self.rx_off_at.take(), self.ble_span.take()) {
                while self.lends.front().is_some_and(|l| l.rx_on < now - LEND_KEEP_MS) {
                    self.lends.pop_front();
                }
                self.lends.push_back(Lend { rx_off, ble_from, ble_to, rx_on: now });
            }
        } else {
            if self.rx_off_at.is_none() {
                self.rx_off_at = Some(now);
                self.ble_span = None;
            }
            if !zigbee_mode(m) {
                let from = self.ble_span.map_or(now, |x| x.0);
                self.ble_span = Some((from, now));
            }
        }
    }

    fn switching_ble(&self, t0: f64) -> bool {
        let near = |from: f64, to: f64| from - TURNAROUND_MS <= t0 && t0 <= to + TURNAROUND_MS;
        self.lends.iter().any(|l| l.rx_off <= t0 && t0 < l.rx_on && near(l.ble_from, l.ble_to))
            || self.rx_off_at.is_some_and(|off| off <= t0) && self.ble_span.is_some_and(|(a, b)| near(a, b))
    }
}

impl Drop for Radio154State {
    fn drop(&mut self) {
        if !self.track_leads || self.tx_leads.is_empty() {
            return;
        }
        const EDGES: [f32; 9] = [25.0, 50.0, 100.0, 110.0, 120.0, 130.0, 150.0, 250.0, 500.0];
        let mut n = [0usize; EDGES.len() + 2];
        let mut min = f32::INFINITY;
        for l in &self.tx_leads {
            match l {
                None => n[0] += 1,
                Some(us) => {
                    min = min.min(*us);
                    n[1 + EDGES.iter().position(|e| us < e).unwrap_or(EDGES.len())] += 1;
                }
            }
        }
        let mut s = format!("tx leads: {} frames, min {min:.1} us; unseen {}", self.tx_leads.len(), n[0]);
        for (i, e) in EDGES.iter().enumerate() {
            s += &format!(", <{e} {}", n[1 + i]);
        }
        eprintln!("{s}, >= {} {}", EDGES[EDGES.len() - 1], n[EDGES.len() + 1]);
    }
}

fn committed(m: &Machine, s: &Radio154State) -> bool {
    zigbee_mode(m) && m.regs[0xF02] & 0x10 != 0 && !s.tx_busy && s.tx_pending.is_empty()
}

#[derive(Clone)]
pub struct Radio154(pub Rc<RefCell<Radio154State>>);

fn zigbee_mode(m: &Machine) -> bool {
    m.regs[0x404] & 0x03 == 0
}

fn tx_mode(m: &Machine) -> bool {
    zigbee_mode(m) && m.regs[0xF02] & 0x10 != 0
}

fn rx_on(m: &Machine) -> bool {
    let g = &m.regs;
    zigbee_mode(m) && g[0xF02] & 0x20 != 0 && g[0x428] & 0x01 != 0 && g[0xF02] & 0x10 == 0
}

fn channel(m: &Machine) -> i64 {
    let g = &m.regs;
    let mhz = ((g[0x1245] & 0x3F) as i64) << 6 | (g[0x1244] >> 2) as i64;
    if mhz >= 2405 && (mhz - 2405) % 5 == 0 {
        return (mhz - 2405) / 5 + 11;
    }
    -1
}

fn irq_level(m: &mut Machine) -> u32 {
    let g = &m.regs;
    if (g[0xF20] as u16 | (g[0xF21] as u16) << 8) & (g[0xF1C] as u16 | (g[0xF1D] as u16) << 8) != 0 {
        return IRQ_SOURCE_RF;
    }
    0
}

impl Radio154 {
    pub fn b(&self) -> RefMut<'_, Radio154State> {
        self.0.borrow_mut()
    }

    pub fn new(m: &mut Machine) -> Radio154 {
        let r = Radio154(Rc::new(RefCell::new(Radio154State {
            sched: VecDeque::new(),
            seq: 0,
            tx_busy: false,
            rx: BTreeMap::new(),
            rx_id: 0,
            rssi_now: 0,
            tx_pending: VecDeque::new(),
            sent: 0,
            received: 0,
            dropped: BTreeMap::new(),
            collisions: 0,
            bad_fcs: 0,
            rx_log: None,
            rx_pending: None,
            stop_uncommitted: false,
            track_leads: std::env::var_os("ZB_TX_LEADS").is_some_and(|v| !v.is_empty()),
            tx_mode_since: None,
            tx_leads: Vec::new(),
            rx_off_at: None,
            ble_span: None,
            lends: VecDeque::new(),
            rx_span: Span::default(),
            tx_mode_span: Span::default(),
            tx_air_ms: 0.0,
        })));
        let prev_w = m.reg_write_hook.clone();
        let r1 = r.clone();
        m.reg_write_hook = Some(Rc::new(move |m: &mut Machine, o, size, val| r1.reg_write(m, o, size, val, &prev_w)));
        let prev_r = m.reg_read_hook.clone();
        let r2 = r.clone();
        m.reg_read_hook = Some(Rc::new(move |m: &mut Machine, o, size| r2.reg_read(m, o, size, &prev_r)));
        let prev_t = m.update_time_hook.clone();
        let r3 = r.clone();
        m.update_time_hook = Some(Rc::new(move |m: &mut Machine| {
            if let Some(p) = &prev_t {
                p(m)?;
            }
            r3.b().track_lend(m);
            r3.tick(m);
            let mut s = r3.b();
            if !s.tx_pending.is_empty() {
                return Err(stop_err("tx"));
            }
            if s.stop_uncommitted || s.track_leads {
                let c = committed(m, &s);
                if s.track_leads {
                    if !c {
                        s.tx_mode_since = None;
                    } else if s.tx_mode_since.is_none() {
                        s.tx_mode_since = Some(m.ms());
                    }
                }
                if s.stop_uncommitted && !c {
                    return Err(stop_err("tx mode left"));
                }
            }
            Ok(())
        }));
        let prev_i = m.idle_skip_hook.clone();
        let r4 = r.clone();
        m.idle_skip_hook = Some(Rc::new(move |m: &mut Machine, mut n: i64| {
            if let Some(p) = &prev_i {
                n = p(m, n);
            }
            let first = r4.b().sched.front().map(|e| e.t);
            if let Some(t) = first {
                let mut c = m.cycles_until_ms(t);
                if c < 0 {
                    c = 0;
                }
                if c < n {
                    n = c;
                }
            }
            n
        }));
        m.level_sources.push(Rc::new(irq_level));
        let r5 = r.clone();
        m.reset_hooks.push(Rc::new(move |m: &mut Machine| {
            {
                let mut s = r5.b();
                s.tx_busy = false;
                s.rx.clear();
                s.rssi_now = 0;
                s.sched.clear();
                s.rx_off_at = None;
                s.ble_span = None;
                s.lends.clear();
            }
            r5.track(m);
        }));
        let prev_s = m.sleep_hook.clone();
        let r6 = r.clone();
        m.sleep_hook = Some(Rc::new(move |m: &mut Machine, left: i64| {
            let left = prev_s.as_ref().map_or(left, |p| p(m, left));
            r6.asleep_tick(m);
            left
        }));
        let prev_k = m.on_wake.clone();
        let r7 = r.clone();
        m.on_wake = Some(Rc::new(move |m: &mut Machine, status: u8| {
            if let Some(p) = &prev_k {
                p(m, status);
            }
            r7.track(m);
        }));
        r
    }

    fn asleep_tick(&self, m: &mut Machine) {
        self.b().rx.values_mut().for_each(|a| a.asleep = true);
        self.track(m);
        self.tick(m);
    }

    fn track(&self, m: &Machine) {
        let at = m.elapsed_ms();
        let mut s = self.b();
        let listening = rx_on(m) && !s.tx_busy && m.asleep.is_none();
        s.rx_span.set(listening, at);
        s.tx_mode_span.set(tx_mode(m), at);
    }

    pub fn activity(&self, m: &Machine) -> RadioActivity {
        let at = m.elapsed_ms();
        let s = self.b();
        RadioActivity { rx_on_ms: s.rx_span.total(at), tx_ms: s.tx_air_ms, tx_mode_ms: s.tx_mode_span.total(at) }
    }

    pub fn reset_activity(&self, m: &Machine) {
        let at = m.elapsed_ms();
        let mut s = self.b();
        s.rx_span.restart(at);
        s.tx_mode_span.restart(at);
        s.tx_air_ms = 0.0;
    }

    pub fn at(&self, t: f64, f: EvFn) {
        let mut s = self.b();
        s.seq += 1;
        let seq = s.seq;
        let pos = s.sched.partition_point(|e| !(t < e.t));
        s.sched.insert(pos, Event { t, seq, f });
    }

    fn tick(&self, m: &mut Machine) {
        let now = m.ms();
        loop {
            let f = {
                let mut s = self.b();
                match s.sched.front() {
                    Some(e) if e.t <= now => s.sched.pop_front().unwrap().f,
                    _ => break,
                }
            };
            f(m);
        }
    }

    pub fn committed(&self, m: &Machine) -> bool {
        committed(m, &self.0.borrow())
    }

    #[allow(dead_code)]
    pub fn next_event(&self) -> f64 {
        self.b().sched.front().map(|e| e.t).unwrap_or(-1.0)
    }

    pub fn hooked_regs() -> (&'static [usize], &'static [usize]) {
        (&[0x441, 0x448], &[0xF20, 0xF21, 0xC24, 0xF02, 0x428, 0x404])
    }

    fn reg_read(&self, m: &mut Machine, o: usize, size: usize, next: &Option<RegReadHook>) -> Result<Option<u32>, Error> {
        if size == 1 && o == 0x441 {
            return Ok(Some(self.b().rssi_now as u32));
        }
        if o <= 0x448 && 0x448 < o + size {
            let mut v = 0u32;
            let mut handled = false;
            if let Some(n) = next {
                if let Some(x) = n(m, o, size)? {
                    v = x;
                    handled = true;
                }
            }
            if !handled {
                for i in 0..size {
                    v |= (m.regs[o + i] as u32) << (8 * i);
                }
            }
            v &= !(0x20u32 << (8 * (0x448 - o)));
            return Ok(Some(v));
        }
        match next {
            Some(n) => n(m, o, size),
            None => Ok(None),
        }
    }

    fn reg_write(&self, m: &mut Machine, o: usize, size: usize, val: u32, next: &Option<RegWriteHook>) -> Result<bool, Error> {
        if o <= 0xF21 && o + size > 0xF20 {
            for i in 0..size {
                let (a, b) = (o + i, (val >> (8 * i as u32)) as u8);
                if a == 0xF20 || a == 0xF21 {
                    if a == 0xF20 && b & m.regs[a] & STATUS_RX != 0 {
                        let mut s = self.b();
                        if let (Some(i), Some(l)) = (s.rx_pending.take(), s.rx_log.as_mut()) {
                            l[i].cleared = Some((m.ms(), m.r[15]));
                        }
                    }
                    m.regs[a] &= !b;
                } else {
                    m.reg_write(a, 1, b as u32)?;
                }
            }
            return Ok(true);
        }
        let mut handled = false;
        if let Some(n) = next {
            handled = n(m, o, size, val)?;
        }
        if !handled {
            let hook = m.reg_write_hook.take();
            let res = m.reg_write(o, size, val);
            m.reg_write_hook = hook;
            res?;
        }
        if o <= 0xC24 && 0xC24 < o + size && (val >> (8 * (0xC24 - o) as u32)) & 0x08 != 0 {
            self.tx_start(m);
        }
        self.track(m);
        Ok(true)
    }

    fn tx_start(&self, m: &mut Machine) {
        assert!(m.asleep.is_none(), "a transmission from a sleeping node");
        let now = m.ms();
        let off = m.regs[0xC0C] as usize | (m.regs[0xC0D] as usize) << 8;
        let phr = m.sram[off + 4] as usize;
        if !zigbee_mode(m) {
            return;
        }
        if m.regs[0xF02] & 0x10 == 0 {
            *self.b().dropped.entry("TX outside TX mode".into()).or_insert(0) += 1;
            return;
        }
        if !(2..=127).contains(&phr) {
            *self.b().dropped.entry("bad PHR".into()).or_insert(0) += 1;
            return;
        }
        let mut psdu = m.sram[off + 5..off + 5 + phr - 2].to_vec();
        let fcs = crc16_kermit(&psdu);
        psdu.extend_from_slice(&fcs.to_le_bytes());
        let t1 = now + airtime_ms(psdu.len());
        let ch = channel(m);
        {
            let mut s = self.b();
            if s.track_leads {
                let lead = s.tx_mode_since.take().map(|t| ((now - t) * 1000.0) as f32);
                s.tx_leads.push(lead);
            }
            s.tx_busy = true;
            s.tx_air_ms += airtime_ms(psdu.len());
            s.sent += 1;
            s.tx_pending.push_back(Frame { t0: now, t1, channel: ch, psdu });
        }
        let me = self.clone();
        self.at(
            t1,
            Box::new(move |m| {
                m.regs[0xC24] &= !0x08;
                me.b().tx_busy = false;
                m.regs[0xF20] |= STATUS_TX;
                me.track(m);
            }),
        );
    }

    pub fn inject(&self, f: Frame, rssi: i64) {
        self.inject_with(f, rssi, false)
    }

    pub fn inject_bad_fcs(&self, f: Frame, rssi: i64) {
        self.inject_with(f, rssi, true)
    }

    fn inject_with(&self, f: Frame, rssi: i64, bad_fcs: bool) {
        let id = {
            let mut s = self.b();
            s.rx_id += 1;
            s.rx_id
        };
        let (me, f1) = (self.clone(), f.clone());
        self.at(f.t0, Box::new(move |m| me.frame_start(m, id, &f1, rssi)));
        let me = self.clone();
        let t1 = f.t1;
        self.at(t1, Box::new(move |m| me.frame_end(m, id, &f, rssi, bad_fcs)));
    }

    fn frame_start(&self, m: &mut Machine, id: i64, f: &Frame, rssi: i64) {
        if m.asleep.is_some() {
            let mut s = self.b();
            *s.dropped.entry(ASLEEP.into()).or_insert(0) += 1;
            if let Some(log) = &mut s.rx_log {
                log.push(RxFate { t0: f.t0, t1: f.t1, fcs: fcs_of(&f.psdu), len: f.psdu.len(), fate: ASLEEP, cleared: None });
            }
            return;
        }
        if f.channel != channel(m) {
            let mut s = self.b();
            let switching = zigbee_mode(m) && s.switching_ble(f.t0);
            if switching {
                *s.dropped.entry("collision or receiver off at start".into()).or_insert(0) += 1;
            }
            if let Some(log) = &mut s.rx_log {
                let fate = match (zigbee_mode(m), switching) {
                    (false, _) => "BLE mode",
                    (true, true) => "off at start: switching to or from BLE",
                    (true, false) => "other channel",
                };
                log.push(RxFate { t0: f.t0, t1: f.t1, fcs: fcs_of(&f.psdu), len: f.psdu.len(), fate, cleared: None });
            }
            return;
        }
        let on = rx_on(m);
        let mut s = self.b();
        let mut ok = true;
        for a in s.rx.values_mut() {
            if a.t0 < f.t1 && f.t0 < a.t1 {
                a.ok = false;
                a.collided = true;
                ok = false;
            }
        }
        if !ok {
            s.collisions += 1;
        }
        let air_ok = ok && on && !s.tx_busy;
        let off = if s.rx_log.is_some() { off_reason(m, s.tx_busy) } else { None };
        s.rx.insert(id, RxAir { t0: f.t0, t1: f.t1, ok: air_ok, collided: !ok, asleep: false, off });
        let v = (rssi + 110).max(0);
        s.rssi_now = v as u8;
    }

    fn frame_end(&self, m: &mut Machine, id: i64, f: &Frame, rssi: i64, bad_fcs: bool) {
        let st = {
            let mut s = self.b();
            let st = s.rx.remove(&id);
            if s.rx.is_empty() {
                s.rssi_now = 0;
            }
            st
        };
        let Some(st) = st else {
            return;
        };
        let drop_why = if st.asleep {
            Some(ASLEEP)
        } else if !st.ok {
            Some("collision or receiver off at start")
        } else if !rx_on(m) {
            Some("receiver off")
        } else if m.regs[0xC20] & 0x04 == 0 {
            Some("RX DMA off")
        } else {
            None
        };
        let logging = self.b().rx_log.is_some();
        let log = |me: &Self, fate: &'static str| {
            if let Some(l) = &mut me.b().rx_log {
                l.push(RxFate { t0: f.t0, t1: f.t1, fcs: fcs_of(&f.psdu), len: f.psdu.len(), fate, cleared: None });
            }
        };
        if let Some(w) = drop_why {
            *self.b().dropped.entry(w.into()).or_insert(0) += 1;
            if logging {
                let (tx_busy, switching) = {
                    let s = self.b();
                    (s.tx_busy, s.switching_ble(f.t0))
                };
                let fate = if st.asleep {
                    ASLEEP
                } else if st.collided {
                    "collision"
                } else if let Some(why) = st.off {
                    match why {
                        "BLE mode" => "off at start: BLE mode",
                        "RX state off" | "RX disabled" | "TX mode" if switching => "off at start: switching to or from BLE",
                        "transmitting" => "off at start: transmitting",
                        "TX mode" => "off at start: TX mode",
                        "RX state off" => "off at start: RX state off",
                        _ => "off at start: RX disabled",
                    }
                } else if w == "RX DMA off" {
                    "RX DMA off"
                } else {
                    match off_reason(m, tx_busy) {
                        Some("BLE mode") => "off at end: BLE mode",
                        Some("transmitting") => "off at end: transmitting",
                        Some("TX mode") => "off at end: TX mode",
                        Some("RX state off") => "off at end: RX state off",
                        _ => "off at end: RX disabled",
                    }
                };
                log(self, fate);
            }
            return;
        }
        let off = m.regs[0xC08] as usize | (m.regs[0xC09] as usize) << 8;
        let capb = m.regs[0xC0A] as usize * 16;
        let l = f.psdu.len();
        if capb != 0 && l + 13 > capb {
            *self.b().dropped.entry("too long for the buffer".into()).or_insert(0) += 1;
            log(self, "too long for the buffer");
            return;
        }
        log(self, if bad_fcs { "bad FCS" } else { "received" });
        {
            let mut s = self.b();
            if s.rx_log.is_some() {
                if m.regs[0xF20] & STATUS_RX != 0 {
                    if let (Some(i), Some(l)) = (s.rx_pending, s.rx_log.as_mut()) {
                        if l[i].cleared.is_none() {
                            l[i].fate = "overwritten";
                        }
                    }
                }
                s.rx_pending = s.rx_log.as_ref().map(|l| l.len() - 1);
            }
        }
        let since_sfd_us = (f.t1 - f.t0).mul_add(1000.0, -((5 * US_PER_BYTE) as f64));
        let ts = m.stimer_now().wrapping_sub((since_sfd_us * TICKS_PER_US) as u32);
        let mut pkt = Vec::with_capacity(l + 13);
        pkt.extend_from_slice(&((l + 9) as u32).to_le_bytes());
        pkt.push(l as u8);
        pkt.extend_from_slice(&f.psdu);
        pkt.extend_from_slice(&ts.to_le_bytes());
        let v = (rssi + 110).max(0);
        pkt.extend_from_slice(&[0, 0, v as u8, if bad_fcs { 0x00 } else { 0x10 }]);
        let n = pkt.len().min(m.sram.len().saturating_sub(off));
        m.sram[off..off + n].copy_from_slice(&pkt[..n]);
        if bad_fcs {
            self.b().bad_fcs += 1;
        } else {
            self.b().received += 1;
        }
        m.regs[0xF20] |= STATUS_RX;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tc32emu::{Chip, Config, Flash, WakeSource};

    const RX_BUF: usize = 0x2000;
    const TX_BUF: usize = 0x2100;
    const DATA: [u8; 5] = [0x02, 0x00, 0x01, 0x00, 0x00];

    fn radio_node() -> (Machine, Radio154) {
        let mut fl = Flash::new(Config::env().flash_size);
        fl.mem[8] = 0x4B;
        let mut m = Machine::new(fl, -1, 1).unwrap();
        let r = Radio154::new(&mut m);
        r.b().rx_log = Some(Vec::new());
        m.regs[0x1245] = 37;
        m.regs[0x1244] = 37 << 2;
        m.regs[0xC08] = RX_BUF as u8;
        m.regs[0xC09] = (RX_BUF >> 8) as u8;
        m.regs[0xC0A] = 16;
        m.regs[0xC20] = 0x04;
        (m, r)
    }

    fn receiver(m: &mut Machine, on: bool) {
        m.reg_write(0x428, 1, 0x01).unwrap();
        m.reg_write(0xF02, 1, if on { 0x20 } else { 0x00 }).unwrap();
    }

    fn advance(m: &mut Machine, ms: f64) {
        let end = m.cycles + (ms * m.cpu_hz as f64 / 1000.0).round() as i64;
        while m.cycles < end {
            if m.asleep.is_some() {
                m.sleep_until(end);
            } else {
                m.cycles = end.min(m.cycles + 240);
                let _ = m.update_time();
            }
        }
    }

    fn sleep_for(m: &mut Machine, ticks_32k: u32) {
        assert_eq!(m.cfg.chip, Chip::Tlsr8258);
        let at = m.k32_now().wrapping_add(ticks_32k);
        for (o, size, val) in [(0x74C, 1, 0x2C), (0x754, 4, at), (0x74F, 1, 0x08), (0x74C, 1, 0x20)] {
            m.reg_write(o, size, val).unwrap();
        }
        m.analog[0x26] = Chip::Tlsr8258.wake_enable(WakeSource::Timer);
        m.reg_write(0x6F, 1, 0x81).unwrap();
        assert!(m.asleep.is_some());
    }

    fn frame(t0: f64, psdu: &[u8]) -> Frame {
        Frame { t0, t1: t0 + airtime_ms(psdu.len()), channel: 11, psdu: psdu.to_vec() }
    }

    fn fates(r: &Radio154) -> Vec<(f64, &'static str)> {
        r.b().rx_log.as_ref().unwrap().iter().map(|e| (e.t0, e.fate)).collect()
    }

    fn close(a: f64, b: f64, tolerance: f64) -> bool {
        (a - b).abs() <= tolerance
    }

    #[test]
    fn a_frame_to_a_sleeping_node_is_lost_and_the_next_one_after_the_wake_is_received() {
        let (mut m, r) = radio_node();
        receiver(&mut m, true);
        sleep_for(&mut m, 655);
        let before = m.sram[RX_BUF..RX_BUF + 32].to_vec();
        r.inject(frame(5.0, &DATA), -40);
        r.inject(frame(30.0, &DATA), -40);
        advance(&mut m, 15.0);
        assert!(m.asleep.is_some());
        assert_eq!(fates(&r), [(5.0, ASLEEP)]);
        assert_eq!(m.regs[0xF20] & STATUS_RX, 0);
        assert_eq!(m.sram[RX_BUF..RX_BUF + 32], before[..], "the DMA buffer of a sleeping node");
        assert_eq!(m.reg_read(0x441, 1).unwrap(), 0, "no signal seen asleep");
        advance(&mut m, 25.0);
        assert!(m.asleep.is_none());
        assert_eq!(fates(&r), [(5.0, ASLEEP), (30.0, "received")]);
        assert_eq!(m.regs[0xF20] & STATUS_RX, STATUS_RX);
        assert_eq!(m.sram[RX_BUF + 4..RX_BUF + 10], [5, 0x02, 0x00, 0x01, 0x00, 0x00]);
        let s = r.b();
        assert_eq!((s.received, s.dropped.get(ASLEEP)), (1, Some(&1)));
        assert_eq!(s.dropped.len(), 1);
    }

    #[test]
    fn a_frame_cut_by_the_start_or_the_end_of_a_sleep_is_lost_too() {
        let (mut m, r) = radio_node();
        receiver(&mut m, true);
        r.inject(frame(1.0, &DATA), -40);
        r.inject(frame(4.0, &[0x41; 100]), -40);
        advance(&mut m, 1.1);
        sleep_for(&mut m, 98);
        advance(&mut m, 9.0);
        assert!(m.asleep.is_none() && m.wakes.len() == 1 && m.wakes[0].ms < 4.2);
        assert_eq!(fates(&r), [(1.0, ASLEEP), (4.0, ASLEEP)]);
        let s = r.b();
        assert_eq!((s.received, s.dropped.get(ASLEEP), s.dropped.len()), (0, Some(&2), 1));
        assert_eq!(m.regs[0xF20] & STATUS_RX, 0);
    }

    #[test]
    fn a_deep_sleep_loses_frames_like_a_suspend() {
        let (mut m, r) = radio_node();
        receiver(&mut m, true);
        m.analog[0x7E] = 0x80;
        sleep_for(&mut m, 655);
        r.inject(frame(5.0, &DATA), -40);
        advance(&mut m, 25.0);
        assert!(m.asleep.is_none() && m.reset_count == 2);
        assert_eq!(fates(&r), [(5.0, ASLEEP)]);
        assert_eq!(r.b().received, 0);
    }

    #[test]
    #[should_panic(expected = "a transmission from a sleeping node")]
    fn a_sleeping_node_cannot_transmit() {
        let (mut m, _r) = radio_node();
        sleep_for(&mut m, 655);
        let _ = m.reg_write(0xC24, 1, 0x08);
    }

    #[test]
    fn the_receiver_counts_as_on_only_while_the_node_listens_awake() {
        let (mut m, r) = radio_node();
        advance(&mut m, 2.0);
        assert_eq!(r.activity(&m), RadioActivity::default());
        receiver(&mut m, true);
        advance(&mut m, 10.0);
        assert!(close(r.activity(&m).rx_on_ms, 10.0, 1e-9), "{:?}", r.activity(&m));
        sleep_for(&mut m, 655);
        advance(&mut m, 25.0);
        let woke = m.wakes[0].ms;
        assert!(m.asleep.is_none() && close(woke, 32.0, 0.05), "woke at {} ms", woke);
        assert!(close(r.activity(&m).rx_on_ms, 10.0 + 37.0 - woke, 1e-9), "{:?}", r.activity(&m));
        receiver(&mut m, false);
        advance(&mut m, 5.0);
        let a = r.activity(&m);
        assert!(close(a.rx_on_ms, 10.0 + 37.0 - woke, 1e-9), "{:?}", a);
        assert_eq!((a.tx_ms, a.tx_mode_ms), (0.0, 0.0));
    }

    #[test]
    fn a_suspend_with_the_baseband_powered_down_leaves_the_receiver_off_until_it_is_set_up_again() {
        let (mut m, r) = radio_node();
        receiver(&mut m, true);
        advance(&mut m, 10.0);
        m.analog[0x34] = 0x87;
        sleep_for(&mut m, 655);
        r.inject(frame(40.0, &DATA), -40);
        r.inject(frame(50.0, &DATA), -40);
        advance(&mut m, 35.0);
        let woke = m.wakes[0].ms;
        assert!(m.asleep.is_none() && close(woke, 30.0, 0.05), "woke at {} ms", woke);
        assert_eq!((m.regs[0xF02], m.regs[0x428], m.regs[0xC0A]), (0, 0, 16), "the radio registers are lost, the DMA ones kept");
        assert!(close(r.activity(&m).rx_on_ms, 10.0, 1e-9), "{:?}", r.activity(&m));
        m.regs[0x1245] = 37;
        m.regs[0x1244] = 37 << 2;
        receiver(&mut m, true);
        advance(&mut m, 20.0);
        assert_eq!(fates(&r).last(), Some(&(50.0, "received")));
        assert_eq!(r.b().received, 1);
        assert!(close(r.activity(&m).rx_on_ms, 30.0, 1e-9), "{:?}", r.activity(&m));
    }

    #[test]
    fn a_radio_left_off_has_no_receive_time_whatever_the_node_does() {
        let (mut m, r) = radio_node();
        advance(&mut m, 3.0);
        sleep_for(&mut m, 328);
        advance(&mut m, 20.0);
        assert!(m.asleep.is_none());
        assert_eq!(r.activity(&m), RadioActivity::default());
    }

    #[test]
    fn a_transmission_counts_its_time_on_air_and_the_time_in_tx_mode() {
        let (mut m, r) = radio_node();
        receiver(&mut m, true);
        advance(&mut m, 4.0);
        m.regs[0xC0C] = TX_BUF as u8;
        m.regs[0xC0D] = (TX_BUF >> 8) as u8;
        m.sram[TX_BUF + 4] = 12;
        m.reg_write(0xF02, 1, 0x10).unwrap();
        advance(&mut m, 0.5);
        m.reg_write(0xC24, 1, 0x08).unwrap();
        assert_eq!(r.b().tx_pending.pop_front().unwrap().psdu.len(), 12);
        advance(&mut m, 1.5);
        assert_eq!(m.regs[0xF20] & STATUS_TX, STATUS_TX);
        receiver(&mut m, true);
        advance(&mut m, 3.0);
        let a = r.activity(&m);
        assert_eq!(a.tx_ms, airtime_ms(12));
        assert!(close(a.tx_mode_ms, 2.0, 1e-9) && close(a.rx_on_ms, 7.0, 1e-9), "{:?}", a);
    }

    #[test]
    fn the_receiver_does_not_count_while_the_node_transmits_in_rx_mode() {
        let (mut m, r) = radio_node();
        receiver(&mut m, true);
        r.b().tx_busy = true;
        r.track(&m);
        advance(&mut m, 2.0);
        r.b().tx_busy = false;
        r.track(&m);
        advance(&mut m, 1.0);
        assert!(close(r.activity(&m).rx_on_ms, 1.0, 1e-9), "{:?}", r.activity(&m));
    }

    #[test]
    fn the_totals_restart_on_demand_and_close_at_a_reset() {
        let (mut m, r) = radio_node();
        receiver(&mut m, true);
        advance(&mut m, 4.0);
        r.reset_activity(&m);
        assert_eq!(r.activity(&m), RadioActivity::default());
        advance(&mut m, 3.0);
        assert!(close(r.activity(&m).rx_on_ms, 3.0, 1e-9));
        m.reset(-1, false).unwrap();
        advance(&mut m, 5.0);
        assert!(close(r.activity(&m).rx_on_ms, 3.0, 1e-9), "{:?}", r.activity(&m));
        assert!(close(m.elapsed_ms(), 12.0, 1e-9));
    }

    #[test]
    fn a_span_adds_up_the_time_it_is_on() {
        let mut s = Span::default();
        s.set(false, 1.0);
        assert_eq!(s.total(2.0), 0.0);
        s.set(true, 2.0);
        s.set(true, 3.0);
        assert_eq!(s.total(5.0), 3.0);
        s.set(false, 6.0);
        s.set(false, 7.0);
        assert_eq!(s.total(9.0), 4.0);
        s.set(true, 10.0);
        s.restart(11.0);
        assert_eq!((s.total(11.0), s.total(13.0)), (0.0, 2.0));
        s.set(false, 14.0);
        s.restart(15.0);
        assert_eq!(s, Span::default());
    }

    #[test]
    fn reset_mid_frame_forgets_the_frame() {
        let mut fl = Flash::new(Config::env().flash_size);
        fl.mem[8] = 0x4B;
        let mut m = Machine::new(fl, -1, 1).unwrap();
        let r = Radio154::new(&mut m);
        m.regs[0x1245] = 37;
        m.regs[0x1244] = 37 << 2;
        assert_eq!(channel(&m), 11);
        r.inject(Frame { t0: 0.0, t1: 1.0, channel: 11, psdu: vec![0x02, 0x00, 0x01, 0x00, 0x00] }, -40);
        m.update_time().unwrap();
        assert_eq!(m.reg_read(0x441, 1).unwrap(), 70, "the frame's signal while it arrives");
        m.reset(-1, false).unwrap();
        assert_eq!(m.reg_read(0x441, 1).unwrap(), 0, "the signal after the reset");
        assert!(r.b().sched.is_empty(), "the frame's end is still scheduled");
    }

    #[test]
    fn a_frame_on_another_channel_while_the_radio_comes_back_from_ble_is_missed_in_the_switch() {
        let mut fl = Flash::new(Config::env().flash_size);
        fl.mem[8] = 0x4B;
        let mut m = Machine::new(fl, -1, 1).unwrap();
        let r = Radio154::new(&mut m);
        r.b().rx_log = Some(Vec::new());
        m.regs[0x1245] = 37;
        m.regs[0x1244] = 37 << 2;
        let (c0, ms0, hz) = (m.cycles, m.ms(), m.cpu_hz as f64);
        let steps = [(0.0, true, false), (1.0, false, false), (1.03, false, true), (3.08, false, false), (3.2, true, false)];
        for t0 in [3.1, 6.0] {
            r.inject(Frame { t0: ms0 + t0, t1: ms0 + t0 + airtime_ms(5), channel: 12, psdu: vec![0x02, 0x00, 0x01, 0x00, 0x00] }, -40);
        }
        let mut next = steps.iter().peekable();
        for i in 0..=1600 {
            let t = i as f64 * 0.005;
            while let Some((_, rx, ble)) = next.next_if(|s| s.0 <= t + 1e-9) {
                m.regs[0xF02] = if *rx { 0x20 } else { 0x00 };
                m.regs[0x428] = if *rx { 0x01 } else { 0x00 };
                m.regs[0x404] = if *ble { 0x01 } else { 0x00 };
            }
            m.cycles = c0 + (t * hz / 1000.0) as i64;
            m.update_time().unwrap();
        }
        let got: Vec<(f64, &str)> =
            r.b().rx_log.as_ref().unwrap().iter().map(|e| (((e.t0 - ms0) * 100.0).round() / 100.0, e.fate)).collect();
        assert_eq!(got, [(3.1, "off at start: switching to or from BLE"), (6.0, "other channel")]);
        assert_eq!(r.b().dropped.get("collision or receiver off at start"), Some(&1));
    }

    #[test]
    fn frames_lost_around_a_ble_event_are_told_apart() {
        let mut fl = Flash::new(Config::env().flash_size);
        fl.mem[8] = 0x4B;
        let mut m = Machine::new(fl, -1, 1).unwrap();
        let r = Radio154::new(&mut m);
        r.b().rx_log = Some(Vec::new());
        m.regs[0x1245] = 37;
        m.regs[0x1244] = 37 << 2;
        let (c0, ms0, hz) = (m.cycles, m.ms(), m.cpu_hz as f64);
        let steps = [
            (0.0, true, false),
            (1.0, false, false),
            (1.03, false, true),
            (3.08, false, false),
            (3.2, true, false),
            (10.0, false, false),
            (10.03, false, true),
            (12.08, false, false),
            (13.5, true, false),
            (15.0, false, false),
            (15.5, false, true),
            (16.0, false, false),
            (16.05, true, false),
            (20.0, false, false),
        ];
        let want = [
            (0.7, "off at end: BLE mode"),
            (2.0, "off at start: BLE mode"),
            (3.1, "off at start: switching to or from BLE"),
            (12.12, "off at start: switching to or from BLE"),
            (12.5, "off at start: RX state off"),
            (15.1, "off at start: RX state off"),
            (15.46, "off at start: switching to or from BLE"),
            (20.1, "off at start: RX state off"),
        ];
        for (t0, _) in want {
            r.inject(Frame { t0: ms0 + t0, t1: ms0 + t0 + airtime_ms(5), channel: 11, psdu: vec![0x02, 0x00, 0x01, 0x00, 0x00] }, -40);
        }
        let mut next = steps.iter().peekable();
        for i in 0..=4400 {
            let t = i as f64 * 0.005;
            while let Some((_, rx, ble)) = next.next_if(|s| s.0 <= t + 1e-9) {
                m.regs[0xF02] = if *rx { 0x20 } else { 0x00 };
                m.regs[0x428] = if *rx { 0x01 } else { 0x00 };
                m.regs[0x404] = if *ble { 0x01 } else { 0x00 };
            }
            m.cycles = c0 + (t * hz / 1000.0) as i64;
            m.update_time().unwrap();
        }
        let got: Vec<(f64, &str)> =
            r.b().rx_log.as_ref().unwrap().iter().map(|e| (((e.t0 - ms0) * 100.0).round() / 100.0, e.fate)).collect();
        assert_eq!(got.len(), want.len(), "{got:?}");
        for w in want {
            assert!(got.contains(&w), "frame at {} ms: want {}, got {got:?}", w.0, w.1);
        }
    }
}
