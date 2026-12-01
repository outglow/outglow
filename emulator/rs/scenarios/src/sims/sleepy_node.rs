use std::collections::HashMap;
use std::path::Path;

use tc32emu::{isa, Chip, Config, WakeSource, REG_BASE, SRAM_BASE, STIMER_HZ};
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
        doc: "nodes that sleep as the 8258 does: no frame heard and none acknowledged asleep, woken by the 32 k timer and by a pressed pin, the system timer set again after a suspend, a restart after a deep sleep",
        run,
    }
}

const CHANNEL: i64 = 11;
const PAN: u16 = 0x1A62;
const COORD: u16 = 0x0000;
const SLEEPY: u16 = 0x5EE9;
const BUTTON: Pin = Pin { port: Port::A, bit: 3 };
const CHIP: Chip = Chip::Tlsr8258;

const CODE: usize = 0x1000;
const TABLE: usize = 0x1800;
const STACK: usize = 0x1F00;
const RX_BUF: usize = 0x2000;
const TX_BUF: usize = 0x2100;

const PERIOD_32K: u32 = 9_830;
const WINDOW_TICKS: u32 = 1_600_000;
const NEVER_32K: u32 = 0x3FFF_FFFF;
const ENTRY_ALLOWANCE: u32 = 560;
const EXIT_ALLOWANCE: u32 = 320;

const ANA: u16 = 0;
const TICK: u16 = 1;
const POWER: u16 = 2;
const CLOCK: u16 = 3;
const R602: u16 = 4;
const RF_STATUS: u16 = 5;
const RF_MODE: u16 = 6;
const RF_GO: u16 = 7;
const RF_RX_EN: u16 = 8;
const RF_CHANNEL: u16 = 9;
const RX_ADDR: u16 = 10;
const TX_ADDR: u16 = 11;
const SOURCES: u16 = 12;
const POWER_DOWN: u16 = 13;
const PERIOD: u16 = 14;
const WINDOW: u16 = 15;
const ENTRY_TICKS: u16 = 16;
const EXIT_TICKS: u16 = 17;
const CHANNEL_LO: u16 = 18;
const CHANNEL_HI: u16 = 19;
const V_CAL: u16 = 20;
const V_TICK: u16 = 21;
const V_32K: u16 = 22;
const V_CLOCK: u16 = 23;
const TABLE_WORDS: usize = 24;

const TICK_MODE: u16 = 0x0C;
const TICK_CTRL: u16 = 0x0F;
const TICK_CAL_HALVES: u16 = 0x10 / 2;
const TICK_ALARM_WORDS: u16 = 0x14 / 4;

const EQ: u16 = 0;
const NE: u16 = 1;
const MI: u16 = 4;
const HI: u16 = 8;

fn ldr(rd: u16, rb: u16, words: u16) -> u16 {
    0x6800 | words << 6 | rb << 3 | rd
}

fn str_word(rd: u16, rb: u16, words: u16) -> u16 {
    0x6000 | words << 6 | rb << 3 | rd
}

fn ldrh(rd: u16, rb: u16, halves: u16) -> u16 {
    0x8800 | halves << 6 | rb << 3 | rd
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

fn cmp(rd: u16, imm: u16) -> u16 {
    0x2800 | rd << 8 | imm
}

fn add(rd: u16, rn: u16, rm: u16) -> u16 {
    0x1800 | rm << 6 | rn << 3 | rd
}

fn sub(rd: u16, rn: u16, rm: u16) -> u16 {
    0x1A00 | rm << 6 | rn << 3 | rd
}

fn lsl(rd: u16, rm: u16, by: u16) -> u16 {
    by << 6 | rm << 3 | rd
}

fn lsr(rd: u16, rm: u16, by: u16) -> u16 {
    0x0800 | by << 6 | rm << 3 | rd
}

fn copy(rd: u16, rm: u16) -> u16 {
    lsl(rd, rm, 0)
}

fn tst(rd: u16, rs: u16) -> u16 {
    0x4200 | rs << 3 | rd
}

fn orr(rd: u16, rs: u16) -> u16 {
    0x4300 | rs << 3 | rd
}

fn mul(rd: u16, rs: u16) -> u16 {
    0x4340 | rs << 3 | rd
}

fn bic(rd: u16, rs: u16) -> u16 {
    0x4380 | rs << 3 | rd
}

fn ldr_literal(rd: u16, words: u16) -> u16 {
    0x4800 | rd << 8 | words
}

fn push_lr(list: u16) -> u16 {
    0xB500 | list
}

fn pop_pc(list: u16) -> u16 {
    0xBD00 | list
}

#[derive(Clone, Copy)]
enum Op {
    Is(u16),
    Label(&'static str),
    BranchIf(u16, &'static str),
    Branch(&'static str),
    Call(&'static str),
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
            Op::Call(_) => at += 2,
        }
    }
    let mut code = Vec::new();
    for op in ops {
        let here = code.len() as i32;
        let off = |l: &str| labels[l] - (here + 2);
        match op {
            Op::Label(_) => {}
            Op::Is(hw) => code.push(*hw),
            Op::BranchIf(cond, l) => {
                assert!((-128..128).contains(&off(l)), "branch to {l} out of range");
                code.push(0xD000 | cond << 8 | (off(l) as u16 & 0xFF));
            }
            Op::Branch(l) => code.push(0xE000 | (off(l) as u16 & 0x7FF)),
            Op::Call(l) => code.extend([0xF000 | ((off(l) >> 11) as u16 & 0x7FF), 0xF800 | (off(l) as u16 & 0x7FF)]),
        }
    }
    code
}

fn analog_write(addr: u16, value: u16) -> [Op; 3] {
    [Op::Is(mov(0, addr)), Op::Is(mov(1, value)), Op::Call("analog_write")]
}

fn analog_write_of(addr: u16, slot: u16) -> [Op; 3] {
    [Op::Is(mov(0, addr)), Op::Is(ldr(1, 7, slot)), Op::Call("analog_write")]
}

fn analog_read(addr: u16) -> [Op; 2] {
    [Op::Is(mov(0, addr)), Op::Call("analog_read")]
}

fn enter() -> Vec<Op> {
    use Op::*;
    let mut ops = vec![
        Label("sleep"),
        Is(ldr(1, 7, TICK)),
        Label("calibrating"),
        Is(ldrh(0, 1, TICK_CAL_HALVES)),
        Is(cmp(0, 0)),
        BranchIf(EQ, "calibrating"),
        Is(str_word(0, 7, V_CAL)),
        Is(ldr(0, 1, 0)),
        Is(ldr(2, 7, ENTRY_TICKS)),
        Is(add(0, 0, 2)),
        Is(str_word(0, 7, V_TICK)),
        Call("k32"),
        Is(str_word(0, 7, V_32K)),
    ];
    ops.extend(analog_write_of(0x26, SOURCES));
    ops.extend(analog_write(0x44, 0x0F));
    ops.extend([Is(ldr(1, 7, CLOCK)), Is(ldrb(0, 1, 0)), Is(str_word(0, 7, V_CLOCK)), Is(mov(0, 0x00)), Is(strb(0, 1, 0))]);
    ops.extend(analog_write(0x04, 0x48));
    ops.extend(analog_write(0x7E, 0x00));
    ops.extend(analog_write(0x2B, 0x5E));
    ops.extend(analog_write_of(0x2C, POWER_DOWN));
    ops.extend(analog_read(0x07));
    ops.extend([Is(mov(1, 0x07)), Is(bic(0, 1)), Is(mov(1, 0x04)), Is(orr(0, 1)), Is(copy(1, 0)), Is(mov(0, 0x07)), Call("analog_write")]);
    ops.extend([Is(ldr(1, 7, R602)), Is(mov(0, 0x08)), Is(strb(0, 1, 0))]);
    ops.extend(analog_write(0x7F, 0x01));
    ops.extend(analog_write(0x20, 0x77));
    ops.extend(analog_write(0x1F, 0xEF));
    ops.extend([
        Is(ldr(1, 7, TICK)),
        Is(mov(0, 0x2C)),
        Is(strb(0, 1, TICK_MODE)),
        Is(ldr(0, 7, V_32K)),
        Is(ldr(2, 7, PERIOD)),
        Is(add(0, 0, 2)),
        Is(str_word(0, 1, TICK_ALARM_WORDS)),
        Is(mov(0, 0x08)),
        Is(strb(0, 1, TICK_CTRL)),
        Label("latching"),
        Is(ldrb(0, 1, TICK_CTRL)),
        Is(mov(2, 0x08)),
        Is(tst(0, 2)),
        BranchIf(NE, "latching"),
        Is(mov(0, 0x20)),
        Is(strb(0, 1, TICK_MODE)),
    ]);
    ops.extend(analog_read(0x44));
    ops.extend([Is(mov(1, 0x0F)), Is(tst(0, 1)), BranchIf(NE, "awake")]);
    ops.extend(analog_write(0x34, 0x87));
    ops.extend(analog_write(0x82, 0x0C));
    ops.extend([Is(ldr(1, 7, POWER)), Is(mov(0, 0x81)), Is(strb(0, 1, 0))]);
    ops.extend(analog_write(0x82, 0x64));
    ops.extend(analog_write(0x34, 0x80));
    ops
}

fn leave() -> Vec<Op> {
    use Op::*;
    vec![
        Label("awake"),
        Call("k32"),
        Is(ldr(1, 7, V_32K)),
        Is(sub(0, 0, 1)),
        Is(ldr(1, 7, V_CAL)),
        Is(mul(0, 1)),
        Is(lsr(0, 0, 4)),
        Is(ldr(1, 7, V_TICK)),
        Is(add(0, 0, 1)),
        Is(ldr(1, 7, EXIT_TICKS)),
        Is(add(0, 0, 1)),
        Is(ldr(1, 7, TICK)),
        Is(str_word(0, 1, 0)),
        Is(mov(0, 0x00)),
        Is(strb(0, 1, TICK_MODE)),
        Is(mov(0, 0x92)),
        Is(strb(0, 1, TICK_MODE)),
        Is(mov(0, 0x01)),
        Is(strb(0, 1, TICK_CTRL)),
        Is(ldr(1, 7, CLOCK)),
        Is(ldr(0, 7, V_CLOCK)),
        Is(strb(0, 1, 0)),
        Is(ldr(1, 7, RF_CHANNEL)),
        Is(ldr(0, 7, CHANNEL_LO)),
        Is(strb(0, 1, 0)),
        Is(ldr(0, 7, CHANNEL_HI)),
        Is(strb(0, 1, 1)),
        Is(ldr(1, 7, RF_RX_EN)),
        Is(mov(0, 0x01)),
        Is(strb(0, 1, 0)),
        Is(ldr(1, 7, RF_MODE)),
        Is(mov(0, 0x20)),
        Is(strb(0, 1, 0)),
    ]
}

fn listen() -> Vec<Op> {
    use Op::*;
    vec![
        Is(ldr(1, 7, TICK)),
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
        Is(ldr(1, 7, TICK)),
        Is(ldr(0, 1, 0)),
        Is(sub(0, 0, 6)),
        BranchIf(MI, "poll"),
        Branch("sleep"),
    ]
}

fn routines() -> Vec<Op> {
    use Op::*;
    let mut ops = vec![
        Label("analog_write"),
        Is(push_lr(0)),
        Is(ldr(3, 7, ANA)),
        Is(strb(0, 3, 0)),
        Is(strb(1, 3, 1)),
        Is(mov(0, 0x60)),
        Is(strb(0, 3, 2)),
        Label("writing"),
        Is(ldrb(0, 3, 2)),
        Is(mov(2, 0x01)),
        Is(tst(0, 2)),
        BranchIf(NE, "writing"),
        Is(mov(0, 0x00)),
        Is(strb(0, 3, 2)),
        Is(pop_pc(0)),
        Label("analog_read"),
        Is(push_lr(0)),
        Is(ldr(3, 7, ANA)),
        Is(strb(0, 3, 0)),
        Is(mov(0, 0x40)),
        Is(strb(0, 3, 2)),
        Label("reading"),
        Is(ldrb(0, 3, 2)),
        Is(mov(2, 0x01)),
        Is(tst(0, 2)),
        BranchIf(NE, "reading"),
        Is(ldrb(0, 3, 1)),
        Is(mov(2, 0x00)),
        Is(strb(2, 3, 2)),
        Is(pop_pc(0)),
        Label("k32_once"),
        Is(push_lr(0)),
        Is(mov(4, 0)),
    ];
    for addr in [0x43, 0x42, 0x41, 0x40] {
        ops.extend(analog_read(addr));
        ops.extend([Is(lsl(4, 4, 8)), Is(add(4, 4, 0))]);
    }
    ops.extend([
        Is(pop_pc(0)),
        Label("k32"),
        Is(push_lr(0x30)),
        Call("k32_once"),
        Is(copy(5, 4)),
        Label("k32_again"),
        Call("k32_once"),
        Is(sub(0, 4, 5)),
        Is(copy(5, 4)),
        Is(cmp(0, 1)),
        BranchIf(HI, "k32_again"),
        Is(copy(0, 4)),
        Is(pop_pc(0x30)),
    ]);
    ops
}

fn program_ops() -> Vec<Op> {
    use Op::*;
    let start = [Is(ldr(1, 7, TICK)), Is(mov(0, 0x01)), Is(strb(0, 1, TICK_CTRL))];
    [&start[..], &enter(), &leave(), &listen(), &routines()].concat()
}

fn program() -> Vec<u16> {
    assemble(&program_ops())
}

fn power_down(sources: u8) -> u32 {
    let comparator_off = if sources & 0x80 == 0 { 0x08 } else { 0 };
    let rc_off = if sources & 0xC0 == 0 { 0x01 } else { 0 };
    0x96 | comparator_off | rc_off
}

fn channel_registers() -> [u32; 2] {
    let mhz = 2405 + 5 * (CHANNEL - 11);
    [(mhz as u32 & 0x3F) << 2, mhz as u32 >> 6]
}

fn table(period_32k: u32, sources: u8) -> [u32; TABLE_WORDS] {
    let [channel_lo, channel_hi] = channel_registers();
    [
        REG_BASE + 0xB8,
        REG_BASE + 0x740,
        REG_BASE + 0x6F,
        REG_BASE + 0x66,
        REG_BASE + 0x602,
        REG_BASE + 0xF20,
        REG_BASE + 0xF02,
        REG_BASE + 0xC24,
        REG_BASE + 0x428,
        REG_BASE + 0x1244,
        SRAM_BASE + RX_BUF as u32,
        SRAM_BASE + TX_BUF as u32,
        sources as u32,
        power_down(sources),
        period_32k,
        WINDOW_TICKS,
        ENTRY_ALLOWANCE,
        EXIT_ALLOWANCE,
        channel_lo,
        channel_hi,
        0,
        0,
        0,
        0,
    ]
}

fn put_words(mem: &mut [u8], at: usize, words: &[u32]) {
    for (dst, w) in mem[at..].chunks_mut(4).zip(words) {
        dst.copy_from_slice(&w.to_le_bytes());
    }
}

fn put_code(mem: &mut [u8], at: usize, code: &[u16]) {
    for (dst, hw) in mem[at..].chunks_mut(2).zip(code) {
        dst.copy_from_slice(&isa::to_tc32(*hw).to_le_bytes());
    }
}

fn radio_setup() -> [(usize, u32); 10] {
    let [channel_lo, channel_hi] = channel_registers();
    [
        (0x1244, channel_lo),
        (0x1245, channel_hi),
        (0xC08, RX_BUF as u32 & 0xFF),
        (0xC09, RX_BUF as u32 >> 8),
        (0xC0A, 16),
        (0xC0C, TX_BUF as u32 & 0xFF),
        (0xC0D, TX_BUF as u32 >> 8),
        (0xC20, 0x04),
        (0x428, 0x01),
        (0xF02, 0x20),
    ]
}

fn sources_of(wake: &[WakeSource]) -> u8 {
    wake.iter().map(|source| CHIP.wake_enable(*source)).sum()
}

fn node_of(img: &[u8], cpi: i64) -> Result<Node, String> {
    let node = Node::with_config(img, cpi, 0, Config::env().with_chip(CHIP))?;
    node.radio.b().rx_log = Some(Vec::new());
    Ok(node)
}

pub fn sleeper(cpi: i64, period_32k: u32, wake: &[WakeSource]) -> Result<Node, String> {
    let mut img = vec![0u8; 0x100];
    img[8] = 0x4B;
    let mut node = node_of(&img, cpi)?;
    let m = &mut node.m;
    put_code(&mut m.sram, CODE, &program());
    put_words(&mut m.sram, TABLE, &table(period_32k, sources_of(wake)));
    m.sram[TX_BUF + 4..TX_BUF + 7].copy_from_slice(&[5, 0x02, 0x00]);
    m.r[15] = SRAM_BASE + CODE as u32;
    m.r[13] = SRAM_BASE + STACK as u32;
    m.r[7] = SRAM_BASE + TABLE as u32;
    m.analog[0x27] = BUTTON.mask();
    m.analog[0x0E] = 0x80;
    for (o, v) in radio_setup() {
        m.reg_write(o, 1, v).map_err(|e| e.to_string())?;
    }
    Ok(node)
}

const BOOT: usize = 0x20;
const BOOT_TABLE: usize = 0x80;
const DEEP_32K: u32 = 9_830;
const DEEP_MODE: u8 = 0x07;

fn boot_program() -> Vec<u16> {
    use Op::*;
    let mut ops = vec![Is(ldr_literal(7, 0)), Branch("set up"), Is(0), Is(0), Label("set up")];
    for (slot, (_, value)) in radio_setup().iter().enumerate() {
        ops.extend([Is(ldr(1, 7, slot as u16)), Is(mov(0, *value as u16)), Is(strb(0, 1, 0))]);
    }
    ops.extend([
        Is(ldr(1, 7, radio_setup().len() as u16)),
        Is(mov(2, 0x01)),
        Label("idle"),
        Is(ldrb(0, 1, 0)),
        Is(tst(0, 2)),
        BranchIf(EQ, "idle"),
        Is(strb(2, 1, 0)),
        Branch("idle"),
    ]);
    assemble(&ops)
}

fn boot_table() -> Vec<u32> {
    radio_setup().iter().map(|(o, _)| *o).chain([0xF20]).map(|o| REG_BASE + o as u32).collect()
}

pub fn deep_sleeper(cpi: i64) -> Result<Node, String> {
    let mut img = vec![0u8; 0x100];
    put_code(&mut img, 0, &[0xE000 | (BOOT as u16 / 2 - 2)]);
    img[8] = 0x4B;
    put_code(&mut img, BOOT, &boot_program());
    put_words(&mut img, BOOT + 4, &[BOOT_TABLE as u32]);
    put_words(&mut img, BOOT_TABLE, &boot_table());
    let mut node = node_of(&img, cpi)?;
    let m = &mut node.m;
    let at = m.k32_now().wrapping_add(DEEP_32K);
    for (o, size, val) in [(0x74C, 1, 0x2C), (0x754, 4, at), (0x74F, 1, 0x08), (0x74C, 1, 0x20)] {
        m.reg_write(o, size, val).map_err(|e| e.to_string())?;
    }
    m.analog[0x26] = sources_of(&[WakeSource::Timer]);
    m.analog[0x7E] = DEEP_MODE;
    m.analog[0x7F] = 0x00;
    m.reg_write(0x6F, 1, 0x81).map_err(|e| e.to_string())?;
    Ok(node)
}

const IMAGE_BOOT: usize = 0x20;
const IMAGE_SLOTS: usize = 0xF00;
const IMAGE_TABLE: usize = 0x1000;
const IMAGE_LEN: usize = IMAGE_TABLE + 4 * TABLE_WORDS;
const SLOT_TABLE: u16 = 0;
const SLOT_FROM: u16 = 1;
const SLOT_STACK: u16 = 2;
const SLOT_TX: u16 = 3;
const SLOT_RADIO: u16 = 4;

fn mov_sp(rm: u16) -> u16 {
    0x4600 | 0x80 | rm << 3 | 5
}

fn image_boot() -> Vec<Op> {
    use Op::*;
    let mut ops = vec![
        Is(ldr_literal(6, 0)),
        Branch("set up"),
        Is(0),
        Is(0),
        Label("set up"),
        Is(ldr(7, 6, SLOT_TABLE)),
        Is(ldr(0, 6, SLOT_FROM)),
        Is(ldr(1, 6, SLOT_STACK)),
        Is(mov_sp(1)),
        Is(copy(1, 7)),
        Is(mov(2, TABLE_WORDS as u16)),
        Is(mov(4, 4)),
        Is(mov(5, 1)),
        Label("copying"),
        Is(ldr(3, 0, 0)),
        Is(str_word(3, 1, 0)),
        Is(add(0, 0, 4)),
        Is(add(1, 1, 4)),
        Is(sub(2, 2, 5)),
        BranchIf(NE, "copying"),
        Is(ldr(1, 6, SLOT_TX)),
    ];
    for (at, byte) in [5u16, 0x02, 0x00].iter().enumerate() {
        ops.extend([Is(mov(0, *byte)), Is(strb(0, 1, at as u16))]);
    }
    for (slot, (_, value)) in radio_setup().iter().enumerate() {
        ops.extend([Is(ldr(1, 6, SLOT_RADIO + slot as u16)), Is(mov(0, *value as u16)), Is(strb(0, 1, 0))]);
    }
    ops
}

pub fn sleeper_image(period_32k: u32, window_ticks: u32) -> Vec<u8> {
    let mut img = vec![0u8; IMAGE_LEN];
    put_code(&mut img, 0, &[0xE000 | (IMAGE_BOOT as u16 / 2 - 2)]);
    img[8] = 0x4B;
    let code = assemble(&[image_boot(), program_ops()].concat());
    assert!(IMAGE_BOOT + 2 * code.len() <= IMAGE_SLOTS, "{} halfwords of code", code.len());
    put_code(&mut img, IMAGE_BOOT, &code);
    put_words(&mut img, IMAGE_BOOT + 4, &[IMAGE_SLOTS as u32]);
    let fixed = [SRAM_BASE + TABLE as u32, IMAGE_TABLE as u32, SRAM_BASE + STACK as u32, SRAM_BASE + TX_BUF as u32 + 4];
    let radio = radio_setup().map(|(o, _)| REG_BASE + o as u32);
    put_words(&mut img, IMAGE_SLOTS, &[&fixed[..], &radio[..]].concat());
    let mut table = table(period_32k, sources_of(&[WakeSource::Timer]));
    table[WINDOW as usize] = window_ticks;
    put_words(&mut img, IMAGE_TABLE, &table);
    img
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
const D: NodeId = NodeId::Bulb(1);
const SENDS: [(f64, u8, bool); 4] = [(50.0, 0x11, false), (350.0, 0x22, true), (450.0, 0x33, false), (550.0, 0x44, true)];
const PRESS_AT: f64 = 500.0;
const LAST_WINDOW: f64 = 950.0;
const END: f64 = 1050.0;
const CAL_MS: f64 = 16.0 / 32.768;
const DATA_LEN: usize = 18;

fn near(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

pub fn play(cpi: i64, parallel: Option<bool>, pcap: Option<&Path>) -> Result<Played, String> {
    let dut = sleeper(cpi, NEVER_32K, &[WakeSource::Timer])?;
    let mut s = Sim::new(dut, "sleeper", Coord::new_plain(CHANNEL, NWK_KEY), None, 1.0);
    if let Some(p) = parallel {
        s.w.par.parallel = p;
    }
    if let Some(path) = pcap {
        s.w.air.pcap = Some(crate::pcap::Pcap::create(path).map_err(|e| format!("{}: {e}", path.display()))?);
    }
    let id = s.w.add_bulb(sleeper(cpi, PERIOD_32K, &[WakeSource::Timer, WakeSource::Pin])?, "sleepy");
    assert_eq!(id, B);
    let id = s.w.add_bulb(deep_sleeper(cpi)?, "deep");
    assert_eq!(id, D);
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
    s.w.lockstep(LAST_WINDOW, s.quantum)?;
    let m = &s.w.node(B).m;
    let behind = m.ms() - m.stimer_now() as f64 * 1000.0 / STIMER_HZ as f64;
    let ok = !s.w.node(B).asleep() && behind.abs() < 0.5;
    check("the system timer of the sleepy node, set from the 32 k difference after each wake, keeps the time", ok, format!("{behind:.4} ms behind"));
    s.w.lockstep(END, s.quantum)?;
    let wakes = s.w.wakes(B);
    let by_timer = WakeSource::Timer.status();
    let by_pin = WakeSource::Pin.status();
    let ok = wakes.len() == 3
        && wakes[0].1 == by_timer
        && near(wakes[0].0, CAL_MS + 300.0, 0.3)
        && wakes[1].1 == by_pin
        && wakes[1].0 >= PRESS_AT
        && wakes[1].0 < PRESS_AT + 0.001
        && wakes[2].1 == by_timer
        && near(wakes[2].0, PRESS_AT + 100.0 + 300.0, 0.5);
    check("the 32 k timer wakes with status 0x02, the pressed pin with 0x08", ok, format!("{wakes:?}"));
    let sleepy = s.w.activity(B);
    let c = sleepy.chip;
    let ok = c.wakes == [0, 2, 0, 1] && near(c.suspend_ms, 750.0, 1.5) && near(c.awake_ms, 300.0, 1.5) && c.deep_ms == 0.0;
    check("the totals of the sleepy node: awake 0.3 s, asleep 0.75 s, two timer wakes and a pin wake", ok, format!("{c:?}"));
    let r = sleepy.radio;
    let radio_ms = r.rx_on_ms + r.tx_mode_ms;
    let ok = r.tx_ms == 2.0 * airtime_ms(5) && r.tx_mode_ms >= r.tx_ms && radio_ms < c.awake_ms && near(radio_ms, c.awake_ms, 0.5);
    check("its receiver is on while it is awake but for the set-up after each wake, its transmitter for two acknowledgements", ok, format!("{r:?}"));
    let sleeper = s.w.activity(NodeId::Dut);
    let c = sleeper.chip;
    let ok = s.w.node(NodeId::Dut).asleep()
        && s.w.node(B).asleep()
        && c.wakes == [0; 4]
        && near(c.suspend_ms + c.awake_ms, END, 0.01)
        && near(c.awake_ms, CAL_MS, 0.3)
        && sleeper.radio.tx_ms == 0.0
        && sleeper.radio.rx_on_ms <= c.awake_ms
        && s.w.air.frames.iter().all(|f| f.who != NodeId::Dut);
    check("a node that never wakes does not hold the others up and sends nothing", ok, format!("{c:?} {:?}", sleeper.radio));
    let woke = s.w.wakes(D);
    let c = s.w.activity(D).chip;
    let k32 = s.w.node_mut(D).m.k32_now();
    let deep = s.w.node(D);
    let heard: Vec<(f64, &str)> = deep.radio.b().rx_log.iter().flatten().filter(|e| e.len == DATA_LEN).map(|e| (e.t0, e.fate)).collect();
    let marks = (deep.m.analog[0x7E], deep.m.analog[0x7F]);
    let ok = woke.len() == 1
        && woke[0].1 == by_timer
        && near(woke[0].0, 300.0, 0.1)
        && deep.m.reset_count == 2
        && marks == (DEEP_MODE, 0x00)
        && heard == [(50.0, ASLEEP), (350.0, "received"), (450.0, "received"), (550.0, "received")]
        && near(c.deep_ms, 300.0, 0.1)
        && c.suspend_ms == 0.0
        && near(k32 as f64, END * 32.768, 2.0);
    let detail = format!("woke {woke:?}, analog 0x7e and 0x7f {marks:02x?}, heard {heard:?}, 32 k count {k32}, {c:?}");
    check("a node in deep sleep with retention wakes by its 32 k timer, starts at the reset vector and hears the world at the world's time", ok, detail);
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
        assert_eq!(first.0.checks.len(), 10);
        assert_eq!(first.0.frames.len(), 6);
        assert_eq!(first.1.len(), 24 + 4 * (16 + 18) + 2 * (16 + 5));
        assert_eq!(played("second", 8, false), first);
        assert_eq!(played("parallel", 8, true), first);
    }

    #[test]
    fn the_sleeper_as_a_flash_image_starts_from_its_reset_vector_and_sleeps_by_its_32k_timer_between_windows() {
        let img = sleeper_image(32_768, 160_000);
        let mut s = Sim::new(node_of(&img, 3).unwrap(), "image", Coord::new_plain(CHANNEL, NWK_KEY), None, 1.0);
        s.w.lockstep(5_050.0, s.quantum).unwrap();
        let wakes = s.w.wakes(NodeId::Dut);
        assert_eq!(wakes.len(), 5, "{wakes:?}");
        assert!(wakes.iter().all(|w| w.1 == WakeSource::Timer.status()), "{wakes:?}");
        let gaps: Vec<f64> = wakes.windows(2).map(|w| w[1].0 - w[0].0).collect();
        assert!(gaps.iter().all(|g| near(*g, 1010.0, 1.0)), "a second asleep and 10 ms awake: {gaps:?}");
        let a = s.w.activity(NodeId::Dut);
        let slept = a.chip.slept_in(tc32emu::Sleep::Suspend);
        assert!(near(slept.k32_ms, 5000.0, 6.0) && slept.pad_ms == 0.0, "{:?}", a.chip);
        assert!(near(a.radio.rx_on_ms, 50.0, 2.0) && a.radio.tx_ms == 0.0, "{:?}", a.radio);
    }

    #[test]
    fn the_scenario_passes_at_another_instruction_cost() {
        let p = play(1, Some(false), None).unwrap();
        let failed: Vec<_> = p.checks.iter().filter(|c| !c.1).collect();
        assert!(failed.is_empty(), "{failed:#?}");
    }
}
