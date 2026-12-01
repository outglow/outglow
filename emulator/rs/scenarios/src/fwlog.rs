use std::cell::RefCell;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write as _};
use std::path::PathBuf;

use tc32emu::SRAM_BASE;
use zigbee::fwlog::{def, ring, values, Arg, Def, Level, Show, DIAG};
use zigbee::hal::Trace;

pub const DIR_VAR: &str = "OUTGLOW_FWLOG_DIR";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Entry {
    pub t: f64,
    pub tick: u32,
    pub ev: Trace,
    pub lost: u32,
}

#[derive(Debug, Default)]
pub struct Reader {
    pub addr: u32,
    head: u32,
    clock: Option<(f64, u32)>,
    stale: Option<u32>,
    pub events: u64,
    pub lost: u64,
}

const TICKS_PER_MS: f64 = ring::TICKS_PER_US as f64 * 1000.0;

fn word(sram: &[u8], addr: u32) -> Option<u32> {
    let at = addr.checked_sub(SRAM_BASE)? as usize;
    sram.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

impl Reader {
    pub fn new(addr: u32) -> Reader {
        Reader { addr, ..Reader::default() }
    }

    pub fn restart(&mut self, sram: &[u8], end_ms: Option<f64>, out: &mut Vec<Entry>) {
        let clock = self.clock.take();
        let old = self.stale.take().unwrap_or(self.head);
        self.head = 0;
        if word(sram, self.addr) != Some(ring::MAGIC) {
            return;
        }
        let Some(head) = word(sram, self.addr + ring::HEAD as u32) else { return };
        if head < old {
            return;
        }
        self.stale = Some(head);
        let (Some((ms, tick)), Some(end_ms)) = (clock, end_ms) else { return };
        let span = ((end_ms - ms).max(0.0) * TICKS_PER_MS) as u32;
        let from = old.max(head.saturating_sub(ring::ENTRIES as u32));
        if (from..head).all(|i| self.entry(sram, i).0.wrapping_sub(tick) <= span) {
            self.head = old;
            self.take(sram, head, (ms, tick, true), out);
            self.head = 0;
        }
    }

    pub fn read(&mut self, sram: &[u8], now_ms: f64, now_tick: u32, out: &mut Vec<Entry>) {
        if word(sram, self.addr) != Some(ring::MAGIC) {
            return;
        }
        let Some(head) = word(sram, self.addr + ring::HEAD as u32) else { return };
        if self.stale == Some(head) {
            return;
        }
        self.stale = None;
        if head < self.head {
            self.head = 0;
        }
        self.clock = Some((now_ms, now_tick));
        self.take(sram, head, (now_ms, now_tick, false), out);
    }

    fn entry(&self, sram: &[u8], i: u32) -> (u32, Trace) {
        let at = self.addr + ring::at(i) as u32;
        ring::decode([0, 4, 8, 12].map(|o| word(sram, at + o).unwrap_or(0)))
    }

    fn take(&mut self, sram: &[u8], head: u32, (ms, tick, after): (f64, u32, bool), out: &mut Vec<Entry>) {
        let entries = ring::ENTRIES as u32;
        let mut lost = 0;
        if head - self.head > entries {
            lost = head - self.head - entries;
            self.head = head - entries;
        }
        self.lost += lost as u64;
        self.events += (head - self.head) as u64;
        for i in self.head..head {
            let (at, ev) = self.entry(sram, i);
            let t = if after { ms + at.wrapping_sub(tick) as f64 / TICKS_PER_MS } else { ms - tick.wrapping_sub(at) as f64 / TICKS_PER_MS };
            out.push(Entry { t, tick: at, ev, lost });
            lost = 0;
        }
        self.head = head;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Described {
    pub level: Level,
    pub sub: &'static str,
    pub name: String,
    pub text: String,
}

fn hex(v: u32, bits: u32) -> String {
    format!("{v:#0w$x}", w = bits as usize / 4 + 2)
}

fn addr(v: u32) -> String {
    let name = match v {
        0x0000 => "coordinator",
        0xffff => "everyone",
        0xfffd => "awake devices",
        0xfffc => "routers",
        _ => return hex(v, 16),
    };
    format!("{} ({name})", hex(v, 16))
}

fn ticks(v: u32) -> String {
    let us = v as f64 / ring::TICKS_PER_US as f64;
    match us {
        us if us >= 10_000.0 => format!("{:.0} ms", us / 1000.0),
        us if us >= 1000.0 => format!("{:.1} ms", us / 1000.0),
        us => format!("{} µs", us.round()),
    }
}

fn show(d: &Def, a: &Arg, t: &Trace) -> String {
    let v = a.slot.of(t);
    let bits = a.slot.bits();
    match a.show {
        Show::Dec => v.to_string(),
        Show::Hex => hex(v, bits),
        Show::Addr => addr(v),
        Show::Signed => (((v << (32 - bits)) as i32) >> (32 - bits)).to_string(),
        Show::Enum(e) => values(e).and_then(|vs| vs.iter().find(|x| x.0 == v)).map_or_else(|| v.to_string(), |x| x.1.to_string()),
        Show::Cluster => format!("cluster {}", hex(v, 16)),
        Show::Command => {
            let fc = d.args.iter().find(|x| x.name == "fc").map_or(1, |x| x.slot.of(t));
            format!("{} {}", if fc & 3 == 0 { "global command" } else { "command" }, hex(v, 8))
        }
        Show::TxAux if v == 0 => String::new(),
        Show::TxAux => {
            let (attempts, busy, us) = (v & 0xff, (v >> 8) & 0xff, v >> 16);
            let busy = if busy > 0 { format!(", {busy} busy") } else { String::new() };
            format!(", {attempts} attempt{}{busy}, {us} µs", if attempts == 1 { "" } else { "s" })
        }
        Show::Ticks => ticks(v),
    }
}

pub fn describe(t: &Trace) -> Described {
    let Some(d) = def(t.kind) else {
        let (name, text) = if t.kind >= DIAG {
            let k = t.kind - DIAG;
            (format!("DIAG_{k}"), format!("event {k} of the diagnostics' log ({}, {})", hex(t.src as u32, 16), hex(t.peer as u32, 16)))
        } else {
            let k = t.kind;
            let text = format!("event of kind {k}: {} {} {} {} {}", t.detail, t.seq, hex(t.src as u32, 16), hex(t.peer as u32, 16), hex(t.aux, 32));
            (format!("KIND_{k}"), text)
        };
        return Described { level: if t.kind >= DIAG { Level::Info } else { Level::Debug }, sub: "sys", name, text };
    };
    let mut text = String::new();
    let mut rest = d.text;
    while let Some((before, after)) = rest.split_once('{') {
        text.push_str(before);
        match after.split_once('}').and_then(|(name, tail)| d.args.iter().find(|a| a.name == name).map(|a| (a, tail))) {
            Some((a, tail)) => {
                text.push_str(&show(d, a, t));
                rest = tail;
            }
            None => {
                text.push('{');
                rest = after;
            }
        }
    }
    text.push_str(rest);
    Described { level: d.level_of(t.detail), sub: d.sub.name(), name: d.name.to_string(), text }
}

pub fn lines(e: &Entry) -> Vec<String> {
    let at = format!("{:>12.6}", e.t / 1000.0);
    let mut out = Vec::new();
    if e.lost > 0 {
        let s = if e.lost == 1 { "" } else { "s" };
        out.push(format!("{at} warn  sys    LOST {} event{s} lost: the ring was overwritten before the emulator read it", e.lost));
    }
    let d = describe(&e.ev);
    out.push(format!("{at} {:5} {:6} {} {}", d.level.name(), d.sub, d.name, d.text));
    out
}

thread_local! {
    static CASE: RefCell<String> = const { RefCell::new(String::new()) };
}

pub fn set_case(name: &str) {
    CASE.with(|c| *c.borrow_mut() = name.to_string());
}

fn file_name(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect();
    if s.is_empty() {
        "node".into()
    } else {
        s
    }
}

pub fn enabled() -> bool {
    std::env::var_os(DIR_VAR).is_some_and(|v| !v.is_empty())
}

struct Log {
    reader: Reader,
    resets: i64,
    out: Option<BufWriter<File>>,
}

pub struct Dump {
    dir: PathBuf,
    logs: Vec<Option<Log>>,
    buf: Vec<Entry>,
}

impl Dump {
    pub fn from_env() -> Option<Dump> {
        let dir = PathBuf::from(std::env::var_os(DIR_VAR).filter(|v| !v.is_empty())?);
        let case = CASE.with(|c| c.borrow().clone());
        let dir = dir.join(file_name(if case.is_empty() { "scenario" } else { &case }));
        Some(Dump { dir, logs: Vec::new(), buf: Vec::new() })
    }

    fn create(&self, name: &str) -> Option<BufWriter<File>> {
        std::fs::create_dir_all(&self.dir).ok()?;
        let base = file_name(name);
        (1..1000).find_map(|n| {
            let f = if n == 1 { format!("{base}.txt") } else { format!("{base}.{n}.txt") };
            OpenOptions::new().write(true).create_new(true).open(self.dir.join(f)).ok().map(BufWriter::new)
        })
    }

    pub fn poll(&mut self, k: usize, name: &str, node: &zbnode::Node, t_off: f64) {
        let Some(addr) = node.trace_ring else { return };
        if self.logs.len() <= k {
            self.logs.resize_with(k + 1, || None);
        }
        let mut log = self.logs[k].take().filter(|l| l.reader.addr == addr).unwrap_or(Log { reader: Reader::new(addr), resets: node.resets, out: None });
        self.buf.clear();
        if node.resets != log.resets {
            let end = (node.resets - log.resets == 1).then_some(t_off);
            log.resets = node.resets;
            log.reader.restart(&node.m.sram, end, &mut self.buf);
        }
        log.reader.read(&node.m.sram, node.m.ms() + t_off, node.m.stimer_now(), &mut self.buf);
        if !self.buf.is_empty() && log.out.is_none() {
            log.out = self.create(name);
        }
        if let Some(out) = &mut log.out {
            for e in &self.buf {
                for l in lines(e) {
                    let _ = writeln!(out, "{l}");
                }
            }
        }
        self.logs[k] = Some(log);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zigbee::fwlog::id;

    #[test]
    fn an_event_is_printed_in_the_words_of_the_firmware_table() {
        let tx = Trace { kind: id::TX, detail: 2, seq: 7, src: 0x1234, peer: 0x0000, aux: 5 | 5 << 8 | 4200 << 16 };
        let d = describe(&tx);
        assert_eq!((d.level, d.sub, d.name.as_str()), (Level::Warn, "frame", "TX"));
        assert_eq!(d.text, "sent seq 7 of 0x1234 to 0x0000 (coordinator): channel busy, 5 attempts, 5 busy, 4200 µs");
        let state = Trace { kind: id::STATE, detail: 4, seq: 5, src: zigbee::fwlog::why::NETWORK_KEY as u16, ..Trace::default() };
        assert_eq!(describe(&state).text, "state waiting for the key → up: network key");
        let flash = Trace { kind: id::FLASH, detail: 1, peer: 0x7a, aux: 16 * 12_345, ..Trace::default() };
        assert_eq!(describe(&flash).text, "flash erase of sector 0x007a took 12 ms");
        assert_eq!(describe(&Trace { kind: 0x7f, ..Trace::default() }).name, "KIND_127");
    }

    #[test]
    fn a_line_names_the_events_lost_before_it() {
        let e = Entry { t: 1234.5, tick: 0, ev: Trace { kind: id::NV_ERASE, ..Trace::default() }, lost: 3 };
        let l = lines(&e);
        assert_eq!(l.len(), 2);
        assert!(l[0].starts_with("    1.234500 warn  sys    LOST 3 events lost"), "{}", l[0]);
        assert_eq!(l[1], "    1.234500 warn  nv     NV_ERASE NV erased but for the frame counters");
    }

    #[test]
    fn file_names_keep_only_plain_characters() {
        assert_eq!(file_name("rust::mesh 1/2"), "rust__mesh_1_2");
        assert_eq!(file_name(""), "node");
    }
}
