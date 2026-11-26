use std::cell::RefCell;
use std::fmt::Write as _;
use std::rc::Rc;

use scenarios::air::{AirFrame, Log, NodeId, World};
use scenarios::coord::{Coord, NWK_KEY, TCLK_DEFAULT};
use scenarios::frames::{aps_parse, mac_parse, nwk_parse, Keys, APS_CMD, APS_DATA, NWK_CMD, NWK_DATA};
use scenarios::session::CapFrame;
use scenarios::station::Tx;
use tc32emu::Range;
use zbnode::Node;

pub mod exports;

pub const OBS_LEN: usize = 64;
pub const OBS_PINS: usize = 32;

pub const O_NOW: usize = 0;
pub const O_CYCLES: usize = 1;
pub const O_RESETS: usize = 2;
pub const O_FRAMES: usize = 3;
pub const O_JOINED: usize = 4;
pub const O_SHORT: usize = 5;
pub const O_AWAKE_MS: usize = 6;
pub const O_SLEEP_MS: usize = 7;
pub const O_STALL_MS: usize = 8;
pub const O_RX_ON_MS: usize = 9;
pub const O_TX_MS: usize = 10;
pub const O_PADS: usize = 11;
pub const O_DUTY: usize = 15;
pub const O_PWM_EN: usize = 21;
pub const O_DUT_FRAMES: usize = 22;
pub const O_LOG_BYTES: usize = 23;
pub const O_PC: usize = 24;

const PWM_PINS: [(usize, usize, u8, usize, bool); 9] = [
    (0, 0, 1, 0, true),
    (2, 1, 2, 0, false),
    (2, 2, 0, 0, false),
    (2, 3, 0, 1, false),
    (2, 4, 0, 2, false),
    (3, 2, 2, 3, false),
    (1, 1, 0, 4, false),
    (1, 4, 1, 4, false),
    (1, 5, 1, 5, false),
];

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

pub struct Sim {
    pub w: World,
    text: Rc<RefCell<String>>,
    seen: usize,
    dut_frames: u64,
    pub joined: Option<(u16, u64)>,
    pub log_frames: bool,
    pub obs: [f64; OBS_LEN],
}

pub fn elf_idle(elf: &[u8]) -> Option<(u32, u32)> {
    scenarios::image::elf_symbol_sized(elf, "bulb_idle")
}

pub fn elf_shift(elf: &[u8]) -> Option<i64> {
    ["FW_OFFSET", "__FW_OFFSET"].iter().find_map(|n| scenarios::image::elf_symbol(elf, n)).map(|v| v as i64)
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
        let coord = Coord::new(o.channel, NWK_KEY);
        let ext = coord.ext;
        let text = Rc::new(RefCell::new(String::new()));
        let sink = text.clone();
        let log: Log = Rc::new(move |s: &str| {
            let mut t = sink.borrow_mut();
            t.push_str(s);
            t.push('\n');
        });
        let mut w = World::new(node, coord, keys, Some(log));
        w.air.keys.learn(Some(0x0000), Some(ext));
        w.coord.start(&mut w.air);
        let s = Sim {
            w,
            text,
            seen: 0,
            dut_frames: 0,
            joined: None,
            log_frames: o.log_frames,
            obs: [0.0; OBS_LEN],
        };
        s.line(&format!("image {} B, link offset {shift:#x}, cpi {}, idle loop {:?}", img.len(), o.cpi, o.idle));
        Ok(s)
    }

    fn line(&self, s: &str) {
        let mut t = self.text.borrow_mut();
        t.push_str(s);
        t.push('\n');
    }

    pub fn now(&self) -> f64 {
        self.w.now()
    }

    pub fn set_coordinator(&mut self, present: bool) {
        self.w.air.block(NodeId::Dut, NodeId::Coord, !present);
    }

    pub fn run(&mut self, ms: f64) -> Result<(), String> {
        let t = self.w.now() + ms;
        let r = self.w.run_ms(t);
        self.sync();
        if let Err(e) = &r {
            self.line(&format!("[{:9.3} ms] stopped: {e}", self.now()));
        }
        r
    }

    fn sync(&mut self) {
        while self.seen < self.w.air.frames.len() {
            let f = self.w.air.frames[self.seen].clone();
            self.seen += 1;
            if f.who == NodeId::Dut {
                self.dut_frames += 1;
            }
            let c = self.decode(f);
            if self.log_frames {
                let line = format!("[{:9.3} ms] ch{} {}", c.t0, c.ch, c.brief());
                self.line(&line);
            }
        }
        if self.joined.is_none() {
            if let Some(d) = self.w.coord.devices.iter().find(|d| d.announced) {
                let (short, ext) = (d.short, d.ext);
                self.w.air.keys.learn(Some(short), Some(ext));
                self.joined = Some((short, ext));
                self.line(&format!("[{:9.3} ms] joined as {short:#06x} ({ext:016x})", self.now()));
            }
        }
    }

    fn decode(&mut self, a: AirFrame) -> CapFrame {
        let AirFrame { t0, t1, ch, who, psdu } = a;
        let who_name = self.w.air.name_of(who);
        let mut f = CapFrame { i: self.seen, t0, t1, ch, who, who_name, psdu, mac: None, nwk: None, aps: None };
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
        std::mem::take(&mut *self.text.borrow_mut())
    }

    pub fn pin_drive(&mut self, port: usize, pin: usize) -> f64 {
        let m = &mut self.w.air.dut.m;
        let gpio = m.regs[0x586 + 8 * port] >> pin & 1 != 0;
        if gpio {
            return (m.pad_levels(port).0 >> pin & 1) as f64;
        }
        let mux = m.regs[0x5a8 + 2 * port + (pin >> 2)] >> (2 * (pin & 3)) & 3;
        for &(p, b, v, ch, n) in PWM_PINS.iter() {
            if p == port && b == pin && v == mux {
                let d = duty(&m.regs, ch);
                return if n { 1.0 - d } else { d };
            }
        }
        0.0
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
        o[O_RESETS] = self.w.air.dut.resets as f64;
        o[O_FRAMES] = self.w.air.frames.len() as f64;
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
            o[O_DUTY + ch] = duty(&m.regs, ch);
        }
        o[O_PWM_EN] = ((m.regs[0x780] & 0x3e) | (m.regs[0x781] & 1)) as f64;
        o[O_DUT_FRAMES] = self.dut_frames as f64;
        o[O_LOG_BYTES] = self.text.borrow().len() as f64;
        o[O_PC] = m.r[15] as f64;
        for i in 0..OBS_PINS {
            o[OBS_LEN - OBS_PINS + i] = self.pin_drive(i / 8, i % 8);
        }
        self.obs = o;
        &self.obs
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

fn duty(regs: &[u8], ch: usize) -> f64 {
    let on = if ch == 0 { regs[0x781] & 1 != 0 } else { regs[0x780] & (1 << ch) != 0 };
    let cmp = u16::from_le_bytes([regs[0x794 + 4 * ch], regs[0x795 + 4 * ch]]) as f64;
    let max = u16::from_le_bytes([regs[0x796 + 4 * ch], regs[0x797 + 4 * ch]]) as f64;
    if !on || max == 0.0 {
        return 0.0;
    }
    (cmp / max).min(1.0)
}
