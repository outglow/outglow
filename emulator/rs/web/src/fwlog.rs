use std::fmt::Write as _;

pub use scenarios::fwlog::{Entry, Reader};
use zigbee::fwlog::{Show, ENUMS, EVENTS};

use crate::layout::FIRMWARE_LEN;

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
