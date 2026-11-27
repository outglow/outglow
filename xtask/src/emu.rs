use std::path::{Path, PathBuf};
use std::process::Command;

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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Source {
    pub commit: Option<String>,
    pub dirty: Option<bool>,
}

impl Source {
    pub fn of(sh: &mut dyn crate::sh::Sh, root: &Path) -> Source {
        Source { commit: source_commit(root), dirty: changes(sh, root).map(|c| !c.is_empty()) }
    }
}

pub fn changes(sh: &mut dyn crate::sh::Sh, root: &Path) -> Option<Vec<String>> {
    let out = crate::sh::output(sh, Command::new("git").arg("-C").arg(root).args(["status", "--porcelain"])).ok()?;
    Some(out.lines().filter(|l| !l.trim().is_empty()).map(String::from).collect())
}

pub fn manifest(elf_bytes: &[u8], image: &[u8], known: &board::Known, variant: &[&str], source: &Source) -> Result<Value> {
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
        "source_commit": source.commit,
        "source_dirty": source.dirty,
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

pub const INDEX_SCHEMA: u64 = 1;
pub const DEFAULT_BOARD: &str = "LILYGO_T_ZigBee-1.00";

pub fn image_id(board_name: &str, variant: &[String]) -> String {
    let has = |f: &str| variant.iter().any(|v| v == f);
    let suffix = [(!has("ble"), "-noble"), (!has("sense"), "-nosense"), (has("trace"), "-trace")];
    suffix.iter().filter(|x| x.0).fold(board_name.to_string(), |s, x| s + x.1)
}

fn ours(dir: &Path) -> Result<Option<(Vec<u8>, Value)>> {
    let (bin_path, m_path) = (dir.join("bulb-tc32.bin"), dir.join(format!("bulb-tc32{SUFFIX}")));
    if !m_path.exists() || !bin_path.exists() {
        return Ok(None);
    }
    let bin = std::fs::read(&bin_path)?;
    let m: Value = serde_json::from_str(&std::fs::read_to_string(&m_path)?)?;
    let board_name = m["board"].as_str().unwrap_or_default();
    if m["schema"] != SCHEMA || m["sha256"] != sha256(&bin) || m["size"] != bin.len() {
        bail!("{}: does not describe {} (cargo xtask build writes both)", m_path.display(), bin_path.display());
    }
    if board::tag(&bin).as_deref() != Some(board_name) || board::known(board_name).is_none() {
        bail!("{}: carries no Outglow board tag of {board_name:?}: only our own images go on the site", bin_path.display());
    }
    Ok(Some((bin, m)))
}

pub fn publish(root: &Path, module: &Path, out: &Path) -> Result<String> {
    let _ = std::fs::remove_dir_all(out);
    std::fs::create_dir_all(out.join("images"))?;
    std::fs::copy(module, out.join("webemu.wasm"))?;
    let listed = module.with_file_name(crate::licenses::FILE);
    std::fs::copy(&listed, out.join(crate::licenses::FILE)).map_err(|e| anyhow!("{}: {e} (cargo xtask web writes it beside the module)", listed.display()))?;
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root.join("target")).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    dirs.sort();
    let mut images: Vec<Value> = Vec::new();
    let mut report = Vec::new();
    for d in dirs {
        let Some((bin, m)) = ours(&d)? else { continue };
        let variant: Vec<String> = m["variant"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
        let board_name = m["board"].as_str().unwrap_or_default();
        let id = image_id(board_name, &variant);
        if images.iter().any(|i| i["id"] == id.as_str()) {
            report.push(format!("{}: skipped, {id} is already published", d.display()));
            continue;
        }
        std::fs::write(out.join(format!("images/{id}.bin")), &bin)?;
        std::fs::write(out.join(format!("images/{id}{SUFFIX}")), serde_json::to_string_pretty(&m)? + "\n")?;
        report.push(format!("{id}: {} B from {}", bin.len(), d.display()));
        images.push(json!({
            "id": id,
            "board": board_name,
            "kind": m["kind"],
            "variant": variant,
            "bin": format!("images/{id}.bin"),
            "manifest": format!("images/{id}{SUFFIX}"),
            "size": bin.len(),
            "sha256": m["sha256"],
            "source_commit": m["source_commit"],
        }));
    }
    let ids: Vec<String> = images.iter().filter_map(|i| i["id"].as_str().map(String::from)).collect();
    for i in images.iter_mut() {
        let mut variant: Vec<String> = i["variant"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
        if variant.iter().any(|v| v == "trace") {
            continue;
        }
        variant.push("trace".into());
        let board_name = i["board"].as_str().unwrap_or_default().to_string();
        let trace = image_id(&board_name, &variant);
        if ids.contains(&trace) {
            i["trace"] = json!(trace);
        } else {
            report.push(format!("{}: no trace build beside it for the page's firmware log (cargo xtask build --board {board_name} --profile bulb-trace)", i["id"].as_str().unwrap_or_default()));
        }
    }
    let default = images
        .iter()
        .find(|i| i["board"] == DEFAULT_BOARD && !i["variant"].as_array().is_some_and(|v| v.iter().any(|x| x == "trace")))
        .or(images.first())
        .map(|i| i["id"].clone())
        .unwrap_or(Value::Null);
    let index = json!({
        "schema": INDEX_SCHEMA,
        "module": "webemu.wasm",
        "licenses": crate::licenses::FILE,
        "license": "GPL-3.0-or-later",
        "source_commit": source_commit(root),
        "default": default,
        "images": images,
    });
    std::fs::write(out.join("index.json"), serde_json::to_string_pretty(&index)? + "\n")?;
    report.push(format!("{} image(s) and the module in {}", images.len(), out.display()));
    Ok(report.join("\n"))
}

#[cfg(test)]
mod tests;
