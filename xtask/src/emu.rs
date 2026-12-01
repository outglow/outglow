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
    if has("sensor") {
        return format!("{board_name}-sensor{}", if has("trace") { "-trace" } else { "" });
    }
    let suffix = [(!has("ble"), "-noble"), (!has("sense"), "-nosense"), (has("trace"), "-trace")];
    suffix.iter().filter(|x| x.0).fold(board_name.to_string(), |s, x| s + x.1)
}

pub const EMULATOR_IMAGES: [(&str, &str); 7] = [
    ("LILYGO_T_ZigBee-1.00", "bulb"),
    ("LILYGO_T_ZigBee-1.00", "bulb-trace"),
    ("LILYGO_T_ZigBee-1.00", "sensor"),
    ("ESMLFzm_w6_Dimm-4.63", "bulb"),
    ("ESMLFzm_w6_Dimm-4.63", "bulb-trace"),
    ("EGLO_ZM_TW-4.60", "bulb"),
    ("EGLO_ZM_RGB_TW-4.60", "bulb"),
];

pub struct Publish {
    pub commit: String,
    pub tree_dirty: bool,
    pub allow_dirty: bool,
    pub all_images: bool,
    pub stock: Vec<PathBuf>,
}

pub fn build_command(board_name: &str, profile: &str) -> String {
    match profile {
        "bulb" => format!("cargo xtask build --board {board_name}"),
        p => format!("cargo xtask build --board {board_name} --profile {p}"),
    }
}

fn short(c: &str) -> &str {
    c.get(..12).unwrap_or(c)
}

fn ours(dir: &Path, p: &Publish, again: &str) -> Result<Option<(Vec<u8>, Value)>> {
    let (bin_path, m_path) = (dir.join("bulb-tc32.bin"), dir.join(format!("bulb-tc32{SUFFIX}")));
    if !m_path.exists() || !bin_path.exists() {
        return Ok(None);
    }
    let bin = std::fs::read(&bin_path)?;
    let m: Value = serde_json::from_str(&std::fs::read_to_string(&m_path)?)?;
    let board_name = m["board"].as_str().unwrap_or_default();
    if m["schema"] != SCHEMA || m["sha256"] != sha256(&bin) || m["size"] != bin.len() {
        bail!("{}: does not describe {} (cargo xtask build writes both): {again}", m_path.display(), bin_path.display());
    }
    if board::tag(&bin).as_deref() != Some(board_name) || board::known(board_name).is_none() {
        bail!("{}: carries no Outglow board tag of {board_name:?}: only our own images go on the site", bin_path.display());
    }
    match m["source_commit"].as_str() {
        Some(c) if c == p.commit => {}
        c => bail!(
            "{}: built from commit {}, the checkout is at {}: a stale image (did its build fail?); {again}",
            bin_path.display(),
            c.map_or("unknown", short),
            short(&p.commit)
        ),
    }
    if !p.allow_dirty && m["source_dirty"] != false {
        let why = if m["source_dirty"] == true { "with changes in the tree" } else { "from a tree that git could not tell clean" };
        bail!("{}: built from commit {} {why}: {again} from a clean tree (or --allow-dirty for a local look only)", bin_path.display(), short(&p.commit));
    }
    Ok(Some((bin, m)))
}

pub fn publish(root: &Path, module: &Path, out: &Path, p: &Publish) -> Result<String> {
    let _ = std::fs::remove_dir_all(out);
    let mut found = Vec::new();
    let (mut missing, mut refused) = (Vec::new(), Vec::new());
    for (board_name, profile) in EMULATOR_IMAGES {
        let d = root.join("target").join(format!("{}{}", crate::build::dir_name(board_name), crate::build::Variant::named(profile)?.suffix()));
        let again = build_command(board_name, profile);
        match ours(&d, p, &again) {
            Ok(Some(x)) => found.push((d, x)),
            Ok(None) => missing.push(format!("{}: not built ({again})", d.display())),
            Err(e) => refused.push(e.to_string()),
        }
    }
    if p.all_images {
        refused.append(&mut missing);
    }
    if !refused.is_empty() {
        bail!("not published, {} image(s) of the emulator's list refused:\n{}", refused.len(), refused.join("\n"));
    }
    std::fs::create_dir_all(out.join("images"))?;
    let wasm = std::fs::read(module)?;
    let module_name = format!("webemu-{}.wasm", short(&sha256(&wasm)));
    std::fs::write(out.join(&module_name), &wasm)?;
    let listed = module.with_file_name(crate::licenses::FILE);
    std::fs::copy(&listed, out.join(crate::licenses::FILE)).map_err(|e| anyhow!("{}: {e} (cargo xtask web writes it beside the module)", listed.display()))?;
    let mut images: Vec<Value> = Vec::new();
    let mut report: Vec<String> = missing.iter().map(|m| format!("{m}, left out")).collect();
    for (d, (bin, m)) in found {
        let variant: Vec<String> = m["variant"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
        let board_name = m["board"].as_str().unwrap_or_default();
        let id = image_id(board_name, &variant);
        let name = format!("images/{id}-{}", short(&sha256(&bin)));
        std::fs::write(out.join(format!("{name}.bin")), &bin)?;
        std::fs::write(out.join(format!("{name}{SUFFIX}")), serde_json::to_string_pretty(&m)? + "\n")?;
        report.push(format!("{id}: {} B from {}", bin.len(), d.display()));
        images.push(json!({
            "id": id,
            "board": board_name,
            "kind": m["kind"],
            "variant": variant,
            "bin": format!("{name}.bin"),
            "manifest": format!("{name}{SUFFIX}"),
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
        } else if variant.iter().any(|v| v == "sensor") {
            report.push(format!("{}: no trace build, as the trace ring does not fit beside the sensor's statics in the 32 KB a deep sleep keeps", i["id"].as_str().unwrap_or_default()));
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
        "module": module_name,
        "licenses": crate::licenses::FILE,
        "license": "GPL-3.0-or-later",
        "source_commit": p.commit,
        "source_dirty": p.tree_dirty,
        "default": default,
        "images": images,
    });
    std::fs::write(out.join("index.json"), serde_json::to_string_pretty(&index)? + "\n")?;
    let forbidden = crate::web_assets::forbidden(root, &p.stock)?;
    match crate::web_assets::check(out, &p.commit, p.allow_dirty, &forbidden) {
        Ok(checked) => report.push(checked),
        Err(e) => {
            let _ = std::fs::remove_dir_all(out);
            return Err(e.context("the assets written fail their check, and are removed"));
        }
    }
    report.push(format!("{} image(s) and the module in {}", images.len(), out.display()));
    Ok(report.join("\n"))
}

#[cfg(test)]
mod tests;
