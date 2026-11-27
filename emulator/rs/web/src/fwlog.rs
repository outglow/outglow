use std::fmt::Write as _;

use tc32emu::SRAM_BASE;
use zigbee::fwlog::{ring, Show, ENUMS, EVENTS};
use zigbee::hal::Trace;

use crate::layout::FIRMWARE_LEN;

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
    pub events: u64,
    pub lost: u64,
}

fn word(sram: &[u8], addr: u32) -> Option<u32> {
    let at = addr.checked_sub(SRAM_BASE)? as usize;
    sram.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

impl Reader {
    pub fn new(addr: u32) -> Reader {
        Reader { addr, ..Reader::default() }
    }

    pub fn restart(&mut self) {
        self.head = 0;
    }

    pub fn read(&mut self, sram: &[u8], now_ms: f64, now_tick: u32, out: &mut Vec<Entry>) {
        if word(sram, self.addr) != Some(ring::MAGIC) {
            return;
        }
        let Some(head) = word(sram, self.addr + ring::HEAD as u32) else { return };
        if head < self.head {
            self.head = 0;
        }
        let entries = ring::ENTRIES as u32;
        let mut lost = 0;
        if head - self.head > entries {
            lost = head - self.head - entries;
            self.head = head - entries;
        }
        self.lost += lost as u64;
        self.events += (head - self.head) as u64;
        for i in self.head..head {
            let at = self.addr + ring::at(i) as u32;
            let w = [0, 4, 8, 12].map(|o| word(sram, at + o).unwrap_or(0));
            let (tick, ev) = ring::decode(w);
            let t = now_ms - now_tick.wrapping_sub(tick) as f64 / (ring::TICKS_PER_US as f64 * 1000.0);
            out.push(Entry { t, tick, ev, lost });
            lost = 0;
        }
        self.head = head;
    }
}

pub fn body(e: &Entry) -> Vec<u8> {
    let mut b = vec![0u8; FIRMWARE_LEN];
    b[0] = e.ev.kind;
    b[1] = e.ev.detail;
    b[2] = e.ev.seq;
    b[4..6].copy_from_slice(&e.ev.src.to_le_bytes());
    b[6..8].copy_from_slice(&e.ev.peer.to_le_bytes());
    b[8..12].copy_from_slice(&e.ev.aux.to_le_bytes());
    b[12..16].copy_from_slice(&e.lost.to_le_bytes());
    b[16..20].copy_from_slice(&e.tick.to_le_bytes());
    b
}

fn js(s: &str) -> String {
    format!("{s:?}")
}

pub fn fwlog_ts() -> String {
    let mut o = String::new();
    o.push_str("// Generated from crates/zigbee/src/fwlog.rs by the test fwlog_gen_ts_is_current of emulator/rs/web;\n");
    o.push_str("// WEBEMU_WRITE_PROTOCOL=1 cargo test --manifest-path emulator/rs/web/Cargo.toml rewrites it.\n");
    let levels: Vec<String> = zigbee::fwlog::Level::ALL.iter().map(|l| js(l.name())).collect();
    let _ = writeln!(o, "\nexport const LEVELS = [{}] as const;", levels.join(", "));
    let subs: Vec<String> = zigbee::fwlog::Sub::ALL.iter().map(|s| js(s.name())).collect();
    let _ = writeln!(o, "export const SUBSYSTEMS = [{}] as const;", subs.join(", "));
    let _ = writeln!(o, "/** The identifier of the first event of the diagnostics' event log: DIAG plus its kind. */");
    let _ = writeln!(o, "export const DIAG = {};", zigbee::fwlog::DIAG);
    o.push_str("\nexport type Level = (typeof LEVELS)[number];\nexport type Subsystem = (typeof SUBSYSTEMS)[number];\n");
    o.push_str("export type FwSlot = \"detail\" | \"seq\" | \"src\" | \"peer\" | \"aux\";\n");
    o.push_str("export interface FwArg {\n  readonly name: string;\n  readonly slot: FwSlot;\n  readonly bits: number;\n  readonly show: string;\n  readonly values?: string;\n}\n");
    o.push_str("export interface FwEvent {\n  readonly name: string;\n  readonly level: Level;\n  readonly levels: Readonly<Record<number, Level>>;\n  readonly sub: Subsystem;\n  readonly text: string;\n  readonly args: readonly FwArg[];\n}\n");
    o.push_str("\nexport const EVENTS: Readonly<Record<number, FwEvent>> = {\n");
    for d in EVENTS {
        let levels: Vec<String> = d.levels.iter().map(|(v, l)| format!("{v}: {}", js(l.name()))).collect();
        let args: Vec<String> = d
            .args
            .iter()
            .map(|a| {
                let values = match a.show {
                    Show::Enum(e) => format!(", values: {}", js(e)),
                    _ => String::new(),
                };
                format!("{{ name: {}, slot: {}, bits: {}, show: {}{values} }}", js(a.name), js(a.slot.name()), a.slot.bits(), js(a.show.name()))
            })
            .collect();
        let _ = writeln!(
            o,
            "  {}: {{ name: {}, level: {}, levels: {{{}}}, sub: {}, text: {}, args: [{}] }},",
            d.id,
            js(d.name),
            js(d.level.name()),
            if levels.is_empty() { String::new() } else { format!(" {} ", levels.join(", ")) },
            js(d.sub.name()),
            js(d.text),
            args.join(", ")
        );
    }
    o.push_str("};\n\nexport const ENUMS: Readonly<Record<string, Readonly<Record<number, string>>>> = {\n");
    for (name, values) in ENUMS {
        let v: Vec<String> = values.iter().map(|(k, s)| format!("{k}: {}", js(s))).collect();
        let _ = writeln!(o, "  {name}: {{ {} }},", v.join(", "));
    }
    o.push_str("};\n");
    o
}
