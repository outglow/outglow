use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Result};
use outglow_image::{board, elf};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

pub const SCHEMA: u64 = 1;
pub const SUFFIX: &str = ".emu.json";
pub const CHIP: &str = "8258";
pub const SYMBOLS: [&str; 4] = ["ZB_TRACE", "BULB_NET", "BULB_STATE", "BULB_CMD"];

pub fn sha256(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

pub fn idle(elf_bytes: &[u8]) -> Option<[u32; 2]> {
    elf::symbol(elf_bytes, "bulb_idle").map(|(at, size)| [at & !1, (at & !1) + size])
}

pub fn manifest(elf_bytes: &[u8], image: &[u8], known: &board::Known, variant: &[&str], commit: Option<&str>) -> Result<Value> {
    let (offset, _) = ["FW_OFFSET", "__FW_OFFSET"]
        .iter()
        .find_map(|n| elf::symbol(elf_bytes, n))
        .ok_or_else(|| anyhow!("the ELF has no FW_OFFSET: where the image lies in flash is unknown"))?;
    if offset != known.fw_offset {
        bail!("the ELF is linked at {offset:#x}, the board {} at {:#x}", known.name, known.fw_offset);
    }
    let symbols: Map<String, Value> =
        SYMBOLS.iter().filter_map(|n| elf::symbol(elf_bytes, n).map(|(v, _)| (n.to_string(), json!(v)))).collect();
    Ok(json!({
        "schema": SCHEMA,
        "board": known.name,
        "kind": known.kind,
        "chip": CHIP,
        "flash_offset": offset,
        "idle": idle(elf_bytes),
        "size": image.len(),
        "sha256": sha256(image),
        "source_commit": commit,
        "variant": variant,
        "symbols": symbols,
    }))
}

pub fn path_of(bin: &Path) -> PathBuf {
    let name = bin.file_name().unwrap_or_default().to_string_lossy();
    bin.with_file_name(format!("{}{SUFFIX}", name.strip_suffix(".bin").unwrap_or(&name)))
}

fn read_ref(git: &Path, common: &Path, r: &str) -> Option<String> {
    for dir in [git, common] {
        if let Ok(s) = std::fs::read_to_string(dir.join(r)) {
            return Some(s.trim().to_string());
        }
    }
    let packed = std::fs::read_to_string(common.join("packed-refs")).ok()?;
    packed.lines().find_map(|l| l.strip_suffix(r).and_then(|h| h.strip_suffix(' ')).map(str::to_string))
}

pub fn source_commit(root: &Path) -> Option<String> {
    let dot = root.join(".git");
    let git = match std::fs::read_to_string(&dot) {
        Ok(s) => {
            let d = PathBuf::from(s.trim().strip_prefix("gitdir: ")?);
            if d.is_absolute() { d } else { root.join(d) }
        }
        Err(_) => dot,
    };
    let common = std::fs::read_to_string(git.join("commondir")).ok().map_or(git.clone(), |c| git.join(c.trim()));
    let head = std::fs::read_to_string(git.join("HEAD")).ok()?;
    let head = head.trim();
    let hash = match head.strip_prefix("ref: ") {
        Some(r) => read_ref(&git, &common, r)?,
        None => head.to_string(),
    };
    (hash.len() == 40 && hash.chars().all(|c| c.is_ascii_hexdigit())).then_some(hash)
}

#[cfg(test)]
mod tests;
