use std::collections::HashMap;
use std::path::Path;

use tc32emu::{isa, Chip, Config, WakeSource, REG_BASE, SRAM_BASE};
use zbnode::radio154::{airtime_ms, ASLEEP};
use zbnode::{Node, NodeActivity, Pin, Port};

use super::{emu, Sim, SimCtx, SimDef};
use crate::air::NodeId;
use crate::coord::{Coord, NWK_KEY};
use crate::frames::crc16_kermit;
use crate::session::R;

pub fn def() -> SimDef {
    SimDef {
        name: "sleepy_node",
        doc: "a node that sleeps: no frame heard and none acknowledged asleep, woken by its 32 k timer and by a pressed pin",
        run,
    }
}

const CHANNEL: i64 = 11;
const PAN: u16 = 0x1A62;
const COORD: u16 = 0x0000;
const SLEEPY: u16 = 0x5EE9;
const BUTTON: Pin = Pin { port: Port::A, bit: 3 };

const CODE: usize = 0x1000;
const TABLE: usize = 0x1800;
const RX_BUF: usize = 0x2000;
const TX_BUF: usize = 0x2100;

const PERIOD_32K: u32 = 9_830;
const WINDOW_32K: u32 = 3_277;
const NEVER_32K: u32 = 0x3FFF_FFFF;

const K32: u16 = 0;
const ALARM: u16 = 1;
const ALARM_SET: u16 = 2;
const POWER: u16 = 3;
const RF_STATUS: u16 = 4;
const RF_MODE: u16 = 5;
const RF_GO: u16 = 6;
const RX_ADDR: u16 = 7;
const TX_ADDR: u16 = 8;
const PERIOD: u16 = 9;
const WINDOW: u16 = 10;

const EQ: u16 = 0;
const MI: u16 = 4;

fn ldr(rd: u16, rb: u16, words: u16) -> u16 {
    0x6800 | words << 6 | rb << 3 | rd
}

fn str_word(rd: u16, rb: u16) -> u16 {
    0x6000 | rb << 3 | rd
}

fn ldrb(rd: u16, rb: u16, at: u16) -> u16 {
    0x7800 | at << 6 | rb << 3 | rd
}

fn strb(rd: u16, rb: u16, at: u16) -> u16 {
    0x7000 | at << 6 | rb << 3 | rd
}

fn mov(rd: u16, imm: u16) -> u16 {
    0x2000 | rd << 8 | imm
}

fn add(rd: u16, rn: u16, rm: u16) -> u16 {
    0x1800 | rm << 6 | rn << 3 | rd
}

fn sub(rd: u16, rn: u16, rm: u16) -> u16 {
    0x1A00 | rm << 6 | rn << 3 | rd
}

fn tst(rd: u16, rs: u16) -> u16 {
    0x4200 | rs << 3 | rd
}

#[derive(Clone, Copy)]
enum Op {
    Is(u16),
    Label(&'static str),
    BranchIf(u16, &'static str),
    Branch(&'static str),
}

fn assemble(ops: &[Op]) -> Vec<u16> {
    let mut labels = HashMap::new();
    let mut at = 0i32;
    for op in ops {
        match op {
            Op::Label(l) => {
                labels.insert(*l, at);
            }
            Op::Is(_) | Op::BranchIf(..) | Op::Branch(_) => at += 1,
        }
    }
    let mut code = Vec::new();
    for op in ops {
        let here = code.len() as i32;
        let off = |l: &str| labels[l] - (here + 2);
        match op {
            Op::Label(_) => {}
            Op::Is(hw) => code.push(*hw),
            Op::BranchIf(cond, l) => code.push(0xD000 | cond << 8 | (off(l) as u16 & 0xFF)),
            Op::Branch(l) => code.push(0xE000 | (off(l) as u16 & 0x7FF)),
        }
    }
    code
}

fn program() -> Vec<u16> {
    use Op::*;
    assemble(&[
        Label("sleep"),
        Is(ldr(1, 7, K32)),
        Is(ldr(0, 1, 0)),
        Is(ldr(2, 7, PERIOD)),
        Is(add(0, 0, 2)),
        Is(ldr(1, 7, ALARM)),
        Is(str_word(0, 1)),
        Is(ldr(1, 7, ALARM_SET)),
        Is(mov(0, 0x08)),
        Is(strb(0, 1, 0)),
        Is(ldr(1, 7, POWER)),
        Is(mov(0, 0x81)),
        Is(strb(0, 1, 0)),
        Is(ldr(1, 7, K32)),
        Is(ldr(6, 1, 0)),
        Is(ldr(0, 7, WINDOW)),
        Is(add(6, 6, 0)),
        Label("poll"),
        Is(ldr(1, 7, RF_STATUS)),
        Is(ldrb(0, 1, 0)),
        Is(mov(2, 0x01)),
        Is(tst(0, 2)),
        BranchIf(EQ, "waited"),
        Is(strb(2, 1, 0)),
        Is(ldr(4, 7, RX_ADDR)),
        Is(ldrb(0, 4, 7)),
        Is(ldr(4, 7, TX_ADDR)),
        Is(strb(0, 4, 7)),
        Is(ldr(4, 7, RF_MODE)),
        Is(mov(0, 0x10)),
        Is(strb(0, 4, 0)),
        Is(ldr(5, 7, RF_GO)),
        Is(mov(0, 0x08)),
        Is(strb(0, 5, 0)),
        Is(mov(2, 0x02)),
        Label("sending"),
        Is(ldrb(0, 1, 0)),
        Is(tst(0, 2)),
        BranchIf(EQ, "sending"),
        Is(strb(2, 1, 0)),
        Is(mov(0, 0x20)),
        Is(strb(0, 4, 0)),
        Label("waited"),
        Is(ldr(1, 7, K32)),
        Is(ldr(0, 1, 0)),
        Is(sub(0, 0, 6)),
        BranchIf(MI, "poll"),
        Branch("sleep"),
    ])
}

fn table(period_32k: u32) -> [u32; 11] {
    [
        REG_BASE + 0x750,
        REG_BASE + 0x74C,
        REG_BASE + 0x74B,
        REG_BASE + 0x6F,
        REG_BASE + 0xF20,
        REG_BASE + 0xF02,
        REG_BASE + 0xC24,
        SRAM_BASE + RX_BUF as u32,
        SRAM_BASE + TX_BUF as u32,
        period_32k,
        WINDOW_32K,
    ]
}

fn put_words(sram: &mut [u8], at: usize, words: &[u32]) {
    for (dst, w) in sram[at..].chunks_mut(4).zip(words) {
        dst.copy_from_slice(&w.to_le_bytes());
    }
}

pub fn sleeper(cpi: i64, period_32k: u32, wake_sources: u8) -> Result<Node, String> {
    let mut img = vec![0u8; 0x100];
    img[8] = 0x4B;
    let mut node = Node::with_config(&img, cpi, 0, Config::env().with_chip(Chip::Tlsr8278))?;
    let m = &mut node.m;
    for (dst, hw) in m.sram[CODE..].chunks_mut(2).zip(program()) {
        dst.copy_from_slice(&isa::to_tc32(hw).to_le_bytes());
    }
    put_words(&mut m.sram, TABLE, &table(period_32k));
    m.sram[TX_BUF + 4..TX_BUF + 7].copy_from_slice(&[5, 0x02, 0x00]);
    m.r[15] = SRAM_BASE + CODE as u32;
    m.r[7] = SRAM_BASE + TABLE as u32;
    m.analog[0x26] = wake_sources;
    m.analog[0x27] = BUTTON.mask();
    m.analog[0x0E] = 0x80;
    let mhz = 2405 + 5 * (CHANNEL - 11);
    let setup: [(usize, u32); 9] = [
        (0x1244, (mhz as u32 & 0x3F) << 2),
        (0x1245, mhz as u32 >> 6),
        (0xC08, RX_BUF as u32 & 0xFF),
        (0xC09, RX_BUF as u32 >> 8),
        (0xC0A, 16),
        (0xC0C, TX_BUF as u32 & 0xFF),
        (0xC0D, TX_BUF as u32 >> 8),
        (0xC20, 0x04),
        (0x428, 0x01),
    ];
    for (o, v) in setup {
        m.regs[o] = v as u8;
    }
    m.reg_write(0xF02, 1, 0x20).map_err(|e| e.to_string())?;
    node.radio.b().rx_log = Some(Vec::new());
    Ok(node)
}

fn data_to_sleepy(seq: u8) -> Vec<u8> {
    let mut f = vec![0x61, 0x88, seq];
    f.extend_from_slice(&PAN.to_le_bytes());
    f.extend_from_slice(&SLEEPY.to_le_bytes());
    f.extend_from_slice(&COORD.to_le_bytes());
    f.extend_from_slice(b"wake up");
    let fcs = crc16_kermit(&f);
    f.extend_from_slice(&fcs.to_le_bytes());
    f
}

#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    pub checks: Vec<(String, bool, String)>,
    pub frames: Vec<(f64, f64, String, Vec<u8>)>,
    pub wakes: Vec<(f64, u8)>,
    pub sleepy: NodeActivity,
    pub sleeper: NodeActivity,
}

const B: NodeId = NodeId::Bulb(0);
const SENDS: [(f64, u8, bool); 4] = [(50.0, 0x11, false), (350.0, 0x22, true), (450.0, 0x33, false), (550.0, 0x44, true)];
const PRESS_AT: f64 = 500.0;
const END: f64 = 1050.0;

fn near(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

pub fn play(cpi: i64, parallel: Option<bool>, pcap: Option<&Path>) -> Result<Played, String> {
    let dut = sleeper(cpi, NEVER_32K, 0x20)?;
    let mut s = Sim::new(dut, "sleeper", Coord::new_plain(CHANNEL, NWK_KEY), None, 1.0);
    if let Some(p) = parallel {
        s.w.par.parallel = p;
    }
    if let Some(path) = pcap {
        s.w.air.pcap = Some(crate::pcap::Pcap::create(path).map_err(|e| format!("{}: {e}", path.display()))?);
    }
    let id = s.w.add_bulb(sleeper(cpi, PERIOD_32K, 0x28)?, "sleepy");
    assert_eq!(id, B);
    s.w.press(B, BUTTON, true, PRESS_AT, 20.0);
    let mut checks = Vec::new();
    let mut check = |name: &str, ok: bool, detail: String| checks.push((name.to_string(), ok, detail));
    for (at, seq, awake) in SENDS {
        s.w.lockstep(at, s.quantum)?;
        let psdu = data_to_sleepy(seq);
        let t1 = at + airtime_ms(psdu.len());
        let asleep = s.w.node(B).asleep();
        s.w.air.transmit(NodeId::Coord, psdu, CHANNEL, at, t1, -40);
        s.w.lockstep(at + 10.0, s.quantum)?;
        let acks: Vec<f64> =
            s.w.air.frames.iter().filter(|f| f.who == B && f.t0 >= t1 && f.psdu.len() == 5 && f.psdu[..3] == [0x02, 0x00, seq]).map(|f| f.t0 - t1).collect();
        let fate = s.w.node(B).radio.b().rx_log.as_ref().and_then(|l| l.last().map(|e| e.fate)).unwrap_or("none");
        if awake {
            let ok = !asleep && fate == "received" && acks.len() == 1 && acks[0] < 0.5;
            check(&format!("awake at {at} ms: the frame is received and acknowledged"), ok, format!("fate {fate}, acknowledged after {acks:?} ms"));
        } else {
            let ok = asleep && fate == ASLEEP && acks.is_empty();
            check(&format!("asleep at {at} ms: the frame is lost, no acknowledgement"), ok, format!("fate {fate}, acknowledgements {}", acks.len()));
        }
    }
    s.w.lockstep(END, s.quantum)?;
    let wakes = s.w.wakes(B);
    let tick = 1.0 / 32.768;
    let by_timer = WakeSource::Timer.status();
    let by_pin = WakeSource::Pin.status();
    let ok = wakes.len() == 3
        && wakes[0].1 == by_timer
        && near(wakes[0].0, 300.0, 2.0 * tick)
        && wakes[1].1 == by_pin
        && wakes[1].0 >= PRESS_AT
        && wakes[1].0 < PRESS_AT + 0.001
        && wakes[2].1 == by_timer
        && near(wakes[2].0, 900.0, 6.0 * tick);
    check("the 32 k timer wakes with status 0x02, the pressed pin with 0x08", ok, format!("{wakes:?}"));
    let sleepy = s.w.activity(B);
    let c = sleepy.chip;
    let ok = c.wakes == [0, 2, 0, 1] && near(c.suspend_ms, 750.0, 1.0) && near(c.awake_ms, 300.0, 1.0) && c.deep_ms == 0.0;
    check("the totals of the sleepy node: awake 0.3 s, asleep 0.75 s, two timer wakes and a pin wake", ok, format!("{c:?}"));
    let r = sleepy.radio;
    let ok = r.tx_ms == 2.0 * airtime_ms(5) && r.tx_mode_ms >= r.tx_ms && near(r.rx_on_ms + r.tx_mode_ms, c.awake_ms, 0.01);
    check("its receiver is on while it is awake, its transmitter for two acknowledgements", ok, format!("{r:?}"));
    let sleeper = s.w.activity(NodeId::Dut);
    let c = sleeper.chip;
    let ok = s.w.node(NodeId::Dut).asleep()
        && s.w.node(B).asleep()
        && c.wakes == [0; 4]
        && near(c.suspend_ms, END, 0.01)
        && c.awake_ms < 0.01
        && sleeper.radio.tx_ms == 0.0
        && sleeper.radio.rx_on_ms < 0.01
        && s.w.air.frames.iter().all(|f| f.who != NodeId::Dut);
    check("a node that never wakes does not hold the others up and sends nothing", ok, format!("{c:?} {:?}", sleeper.radio));
    let frames = s.w.air.frames.iter().map(|f| (f.t0, f.t1, s.w.air.name_of(f.who), (*f.psdu).clone())).collect();
    Ok(Played { checks, frames, wakes, sleepy, sleeper })
}

fn run(cx: &mut SimCtx) -> R<()> {
    let p = play(cx.cpi, None, None).map_err(emu)?;
    for (name, ok, detail) in &p.checks {
        cx.check(END, name, *ok, detail);
    }
    cx.say(&format!("sleepy: {:?}", p.sleepy));
    cx.say(&format!("sleeper: {:?}", p.sleeper));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcap_path(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("sleepy-node-{}-{tag}.pcap", std::process::id()))
    }

    fn played(tag: &str, cpi: i64, parallel: bool) -> (Played, Vec<u8>) {
        let path = pcap_path(tag);
        let p = play(cpi, Some(parallel), Some(&path)).unwrap();
        let pcap = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        (p, pcap)
    }

    #[test]
    fn the_scenario_passes_and_two_runs_and_a_parallel_run_give_the_same_totals_and_capture() {
        let first = played("first", 8, false);
        let failed: Vec<_> = first.0.checks.iter().filter(|c| !c.1).collect();
        assert!(failed.is_empty(), "{failed:#?}");
        assert_eq!(first.0.checks.len(), 8);
        assert_eq!(first.0.frames.len(), 6);
        assert_eq!(first.1.len(), 24 + 4 * (16 + 18) + 2 * (16 + 5));
        assert_eq!(played("second", 8, false), first);
        assert_eq!(played("parallel", 8, true), first);
    }

    #[test]
    fn the_scenario_passes_at_another_instruction_cost() {
        let p = play(1, Some(false), None).unwrap();
        let failed: Vec<_> = p.checks.iter().filter(|c| !c.1).collect();
        assert!(failed.is_empty(), "{failed:#?}");
    }
}
