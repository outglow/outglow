use std::collections::{HashMap, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use scenarios::air::NodeId;
use scenarios::frames::{Key, APS_DATA};
use scenarios::image::Image;
use scenarios::session::{Session, SessionOpts};

const ST_OK: u8 = 0;
const ST_FAIL: u8 = 1;
const ST_UNSUP: u8 = 4;

const F_CONFIRM: u8 = 0x04;
const F_IND: u8 = 0x08;
const F_FREE: u8 = 0x20;

const COORD_IEEE: u64 = 0x00212EFFFF0A0B0C;
const FW_VERSION: u32 = 0x2678_0700;
const PROTO_VERSION: u16 = 0x010C;

struct Ind {
    dst_mode: u8,
    dst: u16,
    dst_ep: u8,
    src: u16,
    src_ep: u8,
    profile: u16,
    cluster: u16,
    asdu: Vec<u8>,
}

struct Confirm {
    req_id: u8,
    dst: Vec<u8>,
    src_ep: u8,
    status: u8,
}

struct Ncp {
    ieee: u64,
    nwk: u16,
    pan: u16,
    ext_pan: u64,
    channel_mask: u32,
    channel: u8,
    nwk_key: Key,
    tc_addr: u64,
    tclk: Key,
    security_mode: u8,
    designed_coord: u8,
    nwk_update_id: u8,
    frame_counter: u32,
    slots: Vec<Vec<u8>>,
    connected: bool,
    ind: VecDeque<Ind>,
    conf: VecDeque<Confirm>,
    aps_ctr: u8,
    permit_until: Option<Instant>,
}

fn crc(d: &[u8]) -> [u8; 2] {
    let s: u16 = d.iter().fold(0u16, |a, &b| a.wrapping_add(b as u16));
    (!s).wrapping_add(1).to_le_bytes()
}

fn slip(d: &[u8]) -> Vec<u8> {
    let mut v = vec![0xC0];
    let c = crc(d);
    for &b in d.iter().chain(c.iter()) {
        match b {
            0xC0 => v.extend_from_slice(&[0xDB, 0xDC]),
            0xDB => v.extend_from_slice(&[0xDB, 0xDD]),
            b => v.push(b),
        }
    }
    v.push(0xC0);
    v
}

fn unslip(d: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    let mut i = 0;
    while i < d.len() {
        if d[i] == 0xDB && i + 1 < d.len() {
            v.push(if d[i + 1] == 0xDC { 0xC0 } else { 0xDB });
            i += 2;
        } else {
            v.push(d[i]);
            i += 1;
        }
    }
    v
}

fn frame(cmd: u8, seq: u8, status: u8, pl: bool, body: &[u8]) -> Vec<u8> {
    let mut v = vec![cmd, seq, status, 0, 0];
    if pl {
        v.extend_from_slice(&(body.len() as u16).to_le_bytes());
    }
    v.extend_from_slice(body);
    let n = v.len() as u16;
    v[3..5].copy_from_slice(&n.to_le_bytes());
    v
}

fn u16_at(d: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([d[i], d[i + 1]])
}

fn u64_at(d: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(d[i..i + 8].try_into().unwrap())
}

fn hex(d: &[u8]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

fn log(t0: Instant, s: &str) {
    let t = t0.elapsed().as_secs_f64();
    println!("[{t:8.3}] {s}");
}

impl Ncp {
    fn new() -> Ncp {
        Ncp {
            ieee: COORD_IEEE,
            nwk: 0xFFFF,
            pan: 0xFFFF,
            ext_pan: 0xFFFF_FFFF_FFFF_FFFF,
            channel_mask: 0,
            channel: 0,
            nwk_key: [0xFF; 16],
            tc_addr: COORD_IEEE,
            tclk: *b"ZigBeeAlliance09",
            security_mode: 3,
            designed_coord: 1,
            nwk_update_id: 0,
            frame_counter: 0,
            slots: vec![
                vec![0x01, 0x04, 0x01, 0x05, 0x00, 0x00, 0x00, 0x00],
                vec![0xF2, 0xE0, 0xA1, 0x64, 0x00, 0x00, 0x00, 0x00],
            ],
            connected: false,
            ind: VecDeque::new(),
            conf: VecDeque::new(),
            aps_ctr: 0x80,
            permit_until: None,
        }
    }

    fn state(&self) -> u8 {
        let mut s = if self.connected { 2 } else { 0 };
        s |= F_FREE;
        if !self.ind.is_empty() {
            s |= F_IND;
        }
        if !self.conf.is_empty() {
            s |= F_CONFIRM;
        }
        s
    }

    fn param(&self, id: u8, arg: &[u8]) -> Option<Vec<u8>> {
        Some(match id {
            0x01 => self.ieee.to_le_bytes().to_vec(),
            0x05 => self.pan.to_le_bytes().to_vec(),
            0x07 => self.nwk.to_le_bytes().to_vec(),
            0x08 | 0x0B => self.ext_pan.to_le_bytes().to_vec(),
            0x09 => vec![self.designed_coord],
            0x0A => self.channel_mask.to_le_bytes().to_vec(),
            0x0E => self.tc_addr.to_le_bytes().to_vec(),
            0x10 => vec![self.security_mode],
            0x13 => {
                let i = *arg.first()? as usize;
                let s = self.slots.get(i)?;
                let mut v = vec![i as u8];
                v.extend_from_slice(s);
                v
            }
            0x15 => vec![1],
            0x18 => {
                let mut v = vec![0];
                v.extend_from_slice(&self.nwk_key);
                v
            }
            0x19 => {
                let mut v = arg.get(..8)?.to_vec();
                v.extend_from_slice(&self.tclk);
                v
            }
            0x1C => vec![self.channel],
            0x21 => vec![0],
            0x22 => PROTO_VERSION.to_le_bytes().to_vec(),
            0x24 => vec![self.nwk_update_id],
            0x26 => 3600u32.to_le_bytes().to_vec(),
            0x27 => self.frame_counter.to_le_bytes().to_vec(),
            0x28 => 0u16.to_le_bytes().to_vec(),
            _ => return None,
        })
    }
}

fn slot_parts(s: &[u8]) -> (u8, Vec<u8>) {
    (s[0], s.to_vec())
}

struct Bridge {
    s: Session,
    ncp: Ncp,
    t0: Instant,
    seen: HashMap<(u16, u8, u8), Instant>,
    last_light: String,
    rebooted_for_join: bool,
}

impl Bridge {
    fn dut_short(&self) -> Option<u16> {
        self.s.w.coord.devices.iter().find(|d| d.announced).map(|d| d.short)
    }

    fn ieee_to_short(&self, ieee: u64) -> Option<u16> {
        if ieee == self.ncp.ieee {
            return Some(0x0000);
        }
        self.s.w.coord.devices.iter().find(|d| d.ext == ieee).map(|d| d.short)
    }

    fn apply_network(&mut self) {
        let ch = if self.ncp.channel_mask != 0 { self.ncp.channel_mask.trailing_zeros() as u8 } else { 11 };
        self.ncp.channel = ch;
        self.ncp.nwk = 0x0000;
        let n = &self.ncp;
        self.s.w.coord.set_network(ch as i64, n.pan, n.ieee, n.ext_pan, n.nwk_key, Some(false), 0x0000);
        self.s.w.coord.tclk = n.tclk;
        self.s.w.air.keys.set_nwk(0, n.nwk_key);
        self.s.w.air.keys.learn(Some(0x0000), Some(n.ieee));
        log(self.t0, &format!("network up: channel {ch}, pan {:#06x}, ext pan {:016x}, coordinator {:016x}", n.pan, n.ext_pan, n.ieee));
    }

    fn permit(&mut self, secs: u8) {
        if secs == 0 {
            self.ncp.permit_until = None;
            self.s.w.coord.permit_join = Some(false);
            log(self.t0, "permit join: closed");
            return;
        }
        self.ncp.permit_until = Some(Instant::now() + Duration::from_secs(secs as u64));
        self.s.w.coord.permit_join = Some(true);
        log(self.t0, &format!("permit join: open for {secs} s"));
        if self.dut_short().is_none() && !self.rebooted_for_join {
            self.rebooted_for_join = true;
            log(self.t0, "bulb: power cycle (factory new, it scans for an open network)");
            if let Err(e) = self.s.w.reboot() {
                log(self.t0, &format!("bulb reboot failed: {e}"));
            }
        }
    }

    fn handle(&mut self, d: &[u8], out: &mut Vec<u8>) {
        if d.len() < 5 {
            return;
        }
        let (cmd, seq) = (d[0], d[1]);
        let reply = |out: &mut Vec<u8>, f: Vec<u8>| out.extend_from_slice(&slip(&f));
        match cmd {
            0x0A => {
                let id = d[7];
                let arg = &d[8..];
                match self.ncp.param(id, arg) {
                    Some(v) => {
                        let mut b = vec![id];
                        b.extend_from_slice(&v);
                        reply(out, frame(0x0A, seq, ST_OK, true, &b));
                    }
                    None => reply(out, frame(0x0A, seq, ST_UNSUP, true, &[id])),
                }
            }
            0x0B => {
                let id = d[7];
                let v = &d[8..];
                let mut st = ST_OK;
                match id {
                    0x01 => self.ncp.ieee = u64_at(v, 0),
                    0x05 => self.ncp.pan = u16_at(v, 0),
                    0x07 => self.ncp.nwk = u16_at(v, 0),
                    0x08 | 0x0B => self.ncp.ext_pan = u64_at(v, 0),
                    0x09 => self.ncp.designed_coord = v[0],
                    0x0A => self.ncp.channel_mask = u32::from_le_bytes(v[..4].try_into().unwrap()),
                    0x0E => self.ncp.tc_addr = u64_at(v, 0),
                    0x10 => self.ncp.security_mode = v[0],
                    0x13 => {
                        let i = v[0] as usize;
                        if i < self.ncp.slots.len() {
                            self.ncp.slots[i] = v[1..].to_vec();
                        } else {
                            st = ST_UNSUP;
                        }
                    }
                    0x15 | 0x26 | 0x28 => {}
                    0x18 => self.ncp.nwk_key = v[1..17].try_into().unwrap(),
                    0x19 => self.ncp.tclk = v[8..24].try_into().unwrap(),
                    0x21 => self.permit(v[0]),
                    0x24 => self.ncp.nwk_update_id = v[0],
                    0x27 => self.ncp.frame_counter = u32::from_le_bytes(v[..4].try_into().unwrap()),
                    _ => st = ST_UNSUP,
                }
                if id != 0x26 {
                    log(self.t0, &format!("write param {id:#04x} = {}", hex(v)));
                }
                reply(out, frame(0x0B, seq, st, true, &[id]));
            }
            0x0D => {
                reply(out, frame(0x0D, seq, ST_OK, false, &FW_VERSION.to_le_bytes()));
            }
            0x07 => {
                reply(out, frame(0x07, seq, ST_OK, false, &[self.ncp.state(), 0, 0]));
            }
            0x08 => {
                let want = d[5];
                log(self.t0, &format!("change network state -> {want}"));
                if want == 2 && !self.ncp.connected {
                    if self.ncp.pan != 0xFFFF && self.ncp.channel_mask != 0 {
                        self.ncp.connected = true;
                        self.apply_network();
                    }
                } else if want == 0 {
                    self.ncp.connected = false;
                    self.s.w.coord.permit_join = None;
                }
                reply(out, frame(0x08, seq, ST_OK, false, &[want]));
            }
            0x12 => {
                let req_id = d[7];
                let flags = d[8];
                let mut i = 9;
                let mut mode = d[i];
                i += 1;
                let fits = |at: usize| d.len() >= at + 7 && d.len() == at + 7 + u16_at(d, at + 5) as usize + 2;
                if mode == 0x02 && !fits(i + 3) && fits(i + 9) {
                    mode = 0x03;
                }
                let (dst_bytes, dst_short, dst_ep, group) = match mode {
                    0x01 => {
                        let g = u16_at(d, i);
                        i += 2;
                        (d[i - 3..i].to_vec(), 0xFFFDu16, 0u8, Some(g))
                    }
                    0x02 => {
                        let a = u16_at(d, i);
                        let ep = d[i + 2];
                        i += 3;
                        (d[i - 4..i].to_vec(), a, ep, None)
                    }
                    _ => {
                        let e = u64_at(d, i);
                        let ep = d[i + 8];
                        i += 9;
                        let a = self.ieee_to_short(e).unwrap_or(0xFFFE);
                        let mut dst = vec![0x03];
                        dst.extend_from_slice(&d[i - 9..i]);
                        (dst, a, ep, None)
                    }
                };
                let profile = u16_at(d, i);
                let cluster = u16_at(d, i + 2);
                let src_ep = d[i + 4];
                let n = u16_at(d, i + 5) as usize;
                let asdu = d[i + 7..i + 7 + n].to_vec();
                i += 7 + n;
                let tx_opts = d.get(i).copied().unwrap_or(0);
                let radius = d.get(i + 1).copied().unwrap_or(0);
                let _ = flags;
                reply(out, frame(0x12, seq, ST_OK, true, &[self.ncp.state(), req_id]));
                let status = self.send_aps(dst_short, dst_ep, group, profile, cluster, src_ep, &asdu, tx_opts, radius);
                self.ncp.conf.push_back(Confirm { req_id, dst: dst_bytes, src_ep, status });
            }
            0x04 => {
                match self.ncp.conf.pop_front() {
                    Some(c) => {
                        let mut b = vec![self.ncp.state(), c.req_id];
                        b.extend_from_slice(&c.dst);
                        b.extend_from_slice(&[c.src_ep, c.status, 0, 0, 0, 0]);
                        b[0] = self.ncp.state();
                        reply(out, frame(0x04, seq, ST_OK, true, &b));
                    }
                    None => reply(out, frame(0x04, seq, ST_FAIL, true, &[self.ncp.state()])),
                }
            }
            0x17 => match self.ncp.ind.pop_front() {
                Some(x) => {
                    let mut b = vec![self.ncp.state(), x.dst_mode];
                    b.extend_from_slice(&x.dst.to_le_bytes());
                    b.push(x.dst_ep);
                    b.push(0x02);
                    b.extend_from_slice(&x.src.to_le_bytes());
                    b.push(x.src_ep);
                    b.extend_from_slice(&x.profile.to_le_bytes());
                    b.extend_from_slice(&x.cluster.to_le_bytes());
                    b.extend_from_slice(&(x.asdu.len() as u16).to_le_bytes());
                    b.extend_from_slice(&x.asdu);
                    b.extend_from_slice(&[0, 0, 0xFF, 0, 0, 0, 0, (-40i8) as u8]);
                    reply(out, frame(0x17, seq, ST_OK, true, &b));
                }
                None => reply(out, frame(0x17, seq, ST_FAIL, true, &[self.ncp.state()])),
            },
            0x1D => {
                reply(out, frame(0x1D, seq, ST_OK, true, &d[7..]));
            }
            c => {
                log(self.t0, &format!("unknown command {c:#04x}: {}", hex(d)));
                reply(out, frame(c, seq, ST_UNSUP, false, &[]));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn send_aps(&mut self, dst: u16, dst_ep: u8, group: Option<u16>, profile: u16, cluster: u16, src_ep: u8,
                asdu: &[u8], tx_opts: u8, radius: u8) -> u8 {
        let to_self = group.is_none() && (dst == 0x0000 || dst == self.ncp.nwk);
        let bcast = group.is_none() && dst >= 0xFFF8;
        if to_self || (bcast && profile == 0) {
            self.loopback(dst, dst_ep, profile, cluster, src_ep, asdu);
            if to_self {
                return 0x00;
            }
        }
        if !self.ncp.connected {
            return 0xE1;
        }
        let ctr = self.ncp.aps_ctr;
        self.ncp.aps_ctr = ctr.wrapping_add(1);
        let radius = if radius == 0 { 30 } else { radius };
        let w = &mut self.s.w;
        let (fc, addr): (u8, Vec<u8>) = match group {
            Some(g) => (0x0C, g.to_le_bytes().to_vec()),
            None if bcast => (0x08, vec![dst_ep]),
            None => (if tx_opts & 0x04 != 0 { 0x40 } else { 0x00 }, vec![dst_ep]),
        };
        let mut aps = vec![fc];
        aps.extend_from_slice(&addr);
        aps.extend_from_slice(&cluster.to_le_bytes());
        aps.extend_from_slice(&profile.to_le_bytes());
        aps.push(src_ep);
        aps.push(ctr);
        aps.extend_from_slice(asdu);
        let what = match group {
            Some(g) => format!("group {g:#06x}"),
            None => format!("{dst:#06x} ep{dst_ep}"),
        };
        log(self.t0, &format!("zigpy -> {what} profile {profile:#06x} cluster {cluster:#06x}: {}", hex(asdu)));
        if group.is_some() || bcast {
            let nd = if group.is_some() { 0xFFFD } else { dst };
            w.coord.nwk_send(&mut w.air, nd, &aps, 0, true, radius, Some(0xFFFF), true);
        } else {
            if dst == 0xFFFE {
                return 0xD0;
            }
            w.coord.nwk_send_data(&mut w.air, dst, &aps);
        }
        0x00
    }

    fn loopback(&mut self, dst: u16, dst_ep: u8, profile: u16, cluster: u16, src_ep: u8, asdu: &[u8]) {
        let me = self.ncp.nwk;
        let Some(&seq) = asdu.first() else { return };
        let mut rsp: Option<(u16, Vec<u8>)> = None;
        if profile == 0 {
            let p = &asdu[1..];
            let mut body = vec![seq];
            match cluster {
                0x0000 => {
                    body.push(0);
                    body.extend_from_slice(&self.ncp.ieee.to_le_bytes());
                    body.extend_from_slice(&me.to_le_bytes());
                    rsp = Some((0x8000, body));
                }
                0x0001 => {
                    body.push(0);
                    body.extend_from_slice(&self.ncp.ieee.to_le_bytes());
                    body.extend_from_slice(&me.to_le_bytes());
                    rsp = Some((0x8001, body));
                }
                0x0002 => {
                    body.push(0);
                    body.extend_from_slice(&me.to_le_bytes());
                    body.extend_from_slice(&[0x00, 0x40, 0x8F, 0x35, 0x11, 0x50, 0xA0, 0x00, 0x41, 0x2C, 0xA0, 0x00, 0x00]);
                    rsp = Some((0x8002, body));
                }
                0x0004 => {
                    let ep = p.get(2).copied().unwrap_or(0);
                    match self.ncp.slots.iter().find(|s| s[0] == ep) {
                        Some(s) => {
                            let (_, sd) = slot_parts(s);
                            body.push(0);
                            body.extend_from_slice(&me.to_le_bytes());
                            body.push(sd.len() as u8);
                            body.extend_from_slice(&sd);
                        }
                        None => {
                            body.push(0x83);
                            body.extend_from_slice(&me.to_le_bytes());
                            body.push(0);
                        }
                    }
                    rsp = Some((0x8004, body));
                }
                0x0005 => {
                    body.push(0);
                    body.extend_from_slice(&me.to_le_bytes());
                    body.push(self.ncp.slots.len() as u8);
                    for s in &self.ncp.slots {
                        body.push(s[0]);
                    }
                    rsp = Some((0x8005, body));
                }
                0x0031 => {
                    let start = p.first().copied().unwrap_or(0);
                    let devs: Vec<(u64, u16)> = self.s.w.coord.devices.iter().filter(|d| d.announced).map(|d| (d.ext, d.short)).collect();
                    body.extend_from_slice(&[0, devs.len() as u8, start]);
                    let list: Vec<&(u64, u16)> = devs.iter().skip(start as usize).collect();
                    body.push(list.len() as u8);
                    for (ext, short) in list {
                        body.extend_from_slice(&self.ncp.ext_pan.to_le_bytes());
                        body.extend_from_slice(&ext.to_le_bytes());
                        body.extend_from_slice(&short.to_le_bytes());
                        body.extend_from_slice(&[0x01 | (1 << 2) | (1 << 4), 0x02, 1, 0xFF]);
                    }
                    rsp = Some((0x8031, body));
                }
                0x0032 => {
                    body.extend_from_slice(&[0, 0, 0, 0]);
                    rsp = Some((0x8032, body));
                }
                0x0036 => {
                    let secs = p.first().copied().unwrap_or(0);
                    self.permit(secs);
                    if dst < 0xFFF8 {
                        rsp = Some((0x8036, vec![seq, 0]));
                    }
                }
                0x0038 => {
                    let mask = u32::from_le_bytes(p[..4].try_into().unwrap_or([0; 4]));
                    let dur = p.get(4).copied().unwrap_or(0xFF);
                    if dur <= 5 {
                        let chans: Vec<u32> = (11..=26).filter(|c| mask & (1 << c) != 0).collect();
                        body.push(0);
                        body.extend_from_slice(&mask.to_le_bytes());
                        body.extend_from_slice(&0u16.to_le_bytes());
                        body.extend_from_slice(&0u16.to_le_bytes());
                        body.push(chans.len() as u8);
                        body.extend(chans.iter().map(|_| 0x10u8));
                        rsp = Some((0x8038, body));
                    }
                }
                c if c & 0x8000 == 0 && dst < 0xFFF8 => {
                    body.push(0x84);
                    rsp = Some((c | 0x8000, body));
                }
                _ => {}
            }
            if let Some((c, b)) = rsp.take() {
                self.ncp.ind.push_back(Ind { dst_mode: 2, dst: me, dst_ep: 0, src: me, src_ep: 0, profile: 0, cluster: c, asdu: b });
            }
            return;
        }
        if asdu.len() < 3 {
            return;
        }
        let fc = asdu[0];
        let (zseq, cmd, hdr) = if fc & 0x04 != 0 { (asdu[3], asdu[4], 5) } else { (asdu[1], asdu[2], 3) };
        let mut out_fc = 0x18 ^ (fc & 0x08);
        out_fc &= !0x01;
        let body = if fc & 0x01 == 0 && cmd == 0x00 {
            let mut b = vec![out_fc, zseq, 0x01];
            for a in asdu[hdr..].chunks(2).filter(|c| c.len() == 2) {
                b.extend_from_slice(a);
                b.push(0x86);
            }
            Some(b)
        } else if fc & 0x10 == 0 {
            Some(vec![out_fc, zseq, 0x0B, cmd, if fc & 0x01 != 0 { 0x81 } else { 0x82 }])
        } else {
            None
        };
        if let Some(b) = body {
            self.ncp.ind.push_back(Ind { dst_mode: 2, dst: me, dst_ep: src_ep, src: me, src_ep: dst_ep, profile, cluster, asdu: b });
        }
    }

    fn collect(&mut self) {
        self.s.sync();
        let me = self.ncp.nwk;
        let now = Instant::now();
        self.seen.retain(|_, t| now.duration_since(*t) < Duration::from_secs(20));
        while self.n_seen_frames() < self.s.cap.len() {
            let i = self.n_seen_frames();
            self.bump_seen_frames();
            let f = &self.s.cap[i];
            if f.who == NodeId::Coord {
                continue;
            }
            let (Some(n), Some(a)) = (&f.nwk, &f.aps) else { continue };
            if a.ty != APS_DATA || n.src == me {
                continue;
            }
            if !(n.dst == me || n.dst >= 0xFFF8) {
                continue;
            }
            let Some(p) = &a.payload else { continue };
            let key = (n.src, n.seq, a.counter.unwrap_or(0));
            if self.seen.contains_key(&key) {
                continue;
            }
            self.seen.insert(key, now);
            let (Some(cluster), Some(profile)) = (a.cluster, a.profile) else { continue };
            let (dst_mode, dst) = match a.group {
                Some(g) => (1, g),
                None => (2, if n.dst >= 0xFFF8 { n.dst } else { me }),
            };
            log(self.t0, &format!("bulb {:#06x} ep{} -> {} profile {profile:#06x} cluster {cluster:#06x}: {}", n.src,
                                  a.src_ep.unwrap_or(0), if n.dst >= 0xFFF8 { format!("{:#06x}", n.dst) } else { "coordinator".into() }, hex(p)));
            self.ncp.ind.push_back(Ind {
                dst_mode,
                dst,
                dst_ep: a.dst_ep.unwrap_or(0),
                src: n.src,
                src_ep: a.src_ep.unwrap_or(0),
                profile,
                cluster,
                asdu: p.clone(),
            });
        }
        let l = self.s.light();
        let txt = if l.on { format!("ON, duty {:.1}% (ch0 {:.1}%, ch5 {:.1}%)", l.duty, l.duty0, l.duty5) } else { "OFF".into() };
        if txt != self.last_light {
            log(self.t0, &format!("LIGHT {txt}"));
            self.last_light = txt;
        }
        if let Some(t) = self.ncp.permit_until {
            if now >= t {
                self.permit(0);
            }
        }
    }

    fn n_seen_frames(&self) -> usize {
        self.s.note::<usize>("bridge-seen").unwrap_or(0)
    }

    fn bump_seen_frames(&mut self) {
        let n = self.n_seen_frames() + 1;
        self.s.set_note("bridge-seen", n);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let img_path = args.get(1).cloned().unwrap_or_else(|| "target/tc32/bulb-tc32.bin".into());
    let port: u16 = args.get(2).and_then(|p| p.parse().ok()).unwrap_or(20000);
    let image = Image::parse(&format!("rust={img_path}")).expect("image");
    let t0 = Instant::now();
    let s = Session::new(&image, SessionOpts { join: false, ..SessionOpts::default() }).unwrap_or_else(|e| panic!("session: {e:?}"));
    let mut b = Bridge { s, ncp: Ncp::new(), t0, seen: HashMap::new(), last_light: String::new(), rebooted_for_join: false };
    b.s.w.coord.permit_join = None;
    let listener = TcpListener::bind(("0.0.0.0", port)).expect("bind");
    listener.set_nonblocking(true).unwrap();
    log(t0, &format!("deCONZ bridge on tcp/{port}, bulb image {}", image.path.display()));

    let mut client: Option<TcpStream> = None;
    let mut rx: Vec<u8> = Vec::new();
    let sim0 = b.s.now();
    let wall0 = Instant::now();
    let mut last_state = 0u8;
    let mut lag_warned = Instant::now();
    loop {
        if let Ok((c, addr)) = listener.accept() {
            c.set_nonblocking(true).unwrap();
            c.set_nodelay(true).ok();
            log(t0, &format!("client {addr} connected"));
            client = Some(c);
            rx.clear();
        }
        let mut out = Vec::new();
        if let Some(c) = client.as_mut() {
            let mut buf = [0u8; 4096];
            loop {
                match c.read(&mut buf) {
                    Ok(0) => {
                        log(t0, "client disconnected");
                        client = None;
                        break;
                    }
                    Ok(n) => rx.extend_from_slice(&buf[..n]),
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(_) => {
                        client = None;
                        break;
                    }
                }
            }
            while let Some(end) = rx.iter().position(|&x| x == 0xC0) {
                let raw: Vec<u8> = rx.drain(..=end).collect();
                let f = unslip(&raw[..raw.len() - 1]);
                if f.len() < 4 {
                    continue;
                }
                let (body, c2) = f.split_at(f.len() - 2);
                if crc(body) != [c2[0], c2[1]] {
                    log(t0, &format!("bad checksum: {}", hex(&f)));
                    continue;
                }
                b.handle(body, &mut out);
            }
        }
        let target = sim0 + wall0.elapsed().as_secs_f64() * 1000.0;
        let ahead = target - b.s.now();
        if ahead > 0.5 {
            let step = ahead.min(20.0);
            if let Err(e) = b.s.run(step) {
                log(t0, &format!("emulator stopped: {e:?}"));
                return;
            }
            if ahead > 2000.0 && lag_warned.elapsed() > Duration::from_secs(10) {
                log(t0, &format!("emulator behind the wall clock by {:.0} ms", ahead));
                lag_warned = Instant::now();
            }
        } else {
            std::thread::sleep(Duration::from_micros(500));
        }
        b.collect();
        let st = b.ncp.state();
        if st != last_state || (st & (F_IND | F_CONFIRM) != 0 && out.is_empty()) {
            if st != last_state || wall0.elapsed().as_millis().is_multiple_of(50) {
                out.extend_from_slice(&slip(&frame(0x0E, 0, ST_OK, false, &[st, 0])));
            }
            last_state = st;
        }
        if let (Some(c), false) = (client.as_mut(), out.is_empty()) {
            if c.write_all(&out).is_err() {
                client = None;
            }
        }
    }
}
