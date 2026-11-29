use std::path::{Component, Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use outglow_image::board;
use serde_json::Value;

use crate::emu;

pub const ORIGINAL: [(&str, &str); 5] = [
    ("6355f9a8a30b1a652a86c950369285e5b2b614407dbe75adf01a254415a10ca6", "the LILYGO T-ZigBee's factory image sampleGW_8258_20220302.bin"),
    ("4a4103aff28fee446fb19aa82b403fd96a7613bafeb6593ef8fb5837ef06bdec", "the LILYGO T-ZigBee's hciDevice_ZR_8258_SDK_eb644f1 (zbhci router)"),
    ("1fa8158e6f86de5f6aee226448d4c939afd3d5787ad0ab14816d3bffcabdb326", "the LILYGO T-ZigBee's hciDevice_ZE_8258_SDK_eb644f1 (zbhci end device)"),
    ("08589d06024827ed1322ac81a80b804149517a9c4d1755f326baa4a60989416b", "the original firmware 3.0.2_1610 of ESMLFzm_w6_Dimm-4.63"),
    ("dd30dd0e399fd2ecdd1b1d413f15ba57c6a8b98d66f98558ae922cc571f383ec", "the original firmware 3.0.2_1610 of ESMLFzm_w6_TW-4.63"),
];
pub const COMPARE: &str = "site/public/compare.json";
const TEXT_FORBIDDEN: &[u8] = b"original/";

#[derive(clap::Args)]
pub struct Args {
    #[doc = " the directory of the emulator's assets: site/public/emulator (cargo xtask web --site), the artifact emulator-assets,"]
    #[doc = " dist/emulator of the site"]
    #[arg(long, value_name = "DIR")]
    check: PathBuf,
    #[doc = " the commit the index and every image must name; default the commit checked out"]
    #[arg(long)]
    commit: Option<String>,
    #[doc = " a directory of original firmware (a checkout of outglow/original-firmware, the site's original/): none of its files"]
    #[doc = " may be among the assets; beside the images of ORIGINAL (xtask/src/web_assets.rs) and of site/public/compare.json"]
    #[arg(long, value_name = "DIR")]
    stock: Vec<PathBuf>,
    #[doc = " images built from a tree with changes pass: for a local look only, never for the site"]
    #[arg(long)]
    allow_dirty: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Forbidden {
    pub sha256: String,
    pub what: String,
}

pub fn run(a: Args) -> Result<()> {
    run_at(&crate::root(), a)
}

fn run_at(root: &Path, a: Args) -> Result<()> {
    let commit = match a.commit {
        Some(c) => c,
        None => emu::source_commit(root).ok_or_else(|| anyhow!("{}: no commit checked out; say which with --commit", root.display()))?,
    };
    let forbidden = forbidden(root, &a.stock)?;
    check(&a.check, &commit, a.allow_dirty, &forbidden).map(|report| println!("{report}"))
}

pub fn forbidden(root: &Path, stock: &[PathBuf]) -> Result<Vec<Forbidden>> {
    let mut out: Vec<Forbidden> = ORIGINAL.iter().map(|(h, w)| Forbidden { sha256: h.to_string(), what: w.to_string() }).collect();
    if let Ok(text) = std::fs::read_to_string(root.join(COMPARE)) {
        let v: Value = serde_json::from_str(&text).with_context(|| COMPARE.to_string())?;
        for t in v["targets"].as_array().into_iter().flatten() {
            if let Some(h) = t["stock"]["sha256"].as_str() {
                let what = format!("the original firmware {} of {} ({COMPARE})", t["stock"]["firmware_version"].as_str().unwrap_or("?"), t["board"].as_str().unwrap_or("?"));
                out.push(Forbidden { sha256: h.to_string(), what });
            }
        }
    }
    for dir in stock {
        let files = files(dir).with_context(|| format!("{}: the original firmware to keep out", dir.display()))?;
        for f in files {
            let at = dir.join(&f);
            let b = std::fs::read(&at).with_context(|| at.display().to_string())?;
            out.push(Forbidden { sha256: emu::sha256(&b), what: format!("{} of the original firmware", at.display()) });
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    out.retain(|f| seen.insert(f.sha256.clone()));
    Ok(out)
}

fn files(dir: &Path) -> Result<Vec<PathBuf>> {
    fn walk(base: &Path, rel: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
        let mut entries: Vec<_> = std::fs::read_dir(base.join(rel))?.collect::<std::io::Result<_>>()?;
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for e in entries {
            let r = rel.join(e.file_name());
            if e.file_type()?.is_dir() {
                walk(base, &r, out)?;
            } else {
                out.push(r);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, Path::new(""), &mut out)?;
    Ok(out)
}

fn under_original(p: &Path) -> bool {
    p.components().any(|c| matches!(c, Component::Normal(n) if n.to_string_lossy().eq_ignore_ascii_case("original")))
}

fn safe(p: &str) -> bool {
    !p.is_empty() && Path::new(p).components().all(|c| matches!(c, Component::Normal(_)))
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle))
}

fn short(c: &str) -> &str {
    c.get(..12).unwrap_or(c)
}

fn image(dir: &Path, entry: &Value, commit: &str, allow_dirty: bool, problems: &mut Vec<String>) -> Result<(String, String)> {
    let id = entry["id"].as_str().unwrap_or("?");
    let (Some(bin), Some(m)) = (entry["bin"].as_str().filter(|p| safe(p)), entry["manifest"].as_str().filter(|p| safe(p))) else {
        bail!("index.json: the image {id} names no bin and manifest of this directory");
    };
    let bytes = std::fs::read(dir.join(bin)).map_err(|e| anyhow!("{bin}: {e} (listed in index.json as {id})"))?;
    let manifest: Value = match std::fs::read_to_string(dir.join(m)) {
        Ok(t) => serde_json::from_str(&t).map_err(|e| anyhow!("{m}: {e}"))?,
        Err(e) => bail!("{bin}: no manifest {m} ({e}): every image comes with the manifest of its build"),
    };
    let board_name = manifest["board"].as_str().unwrap_or_default();
    let mut bad = |s: String| problems.push(format!("{bin}: {s}"));
    if manifest["schema"] != emu::SCHEMA || manifest["sha256"] != emu::sha256(&bytes) || manifest["size"] != bytes.len() {
        bad(format!("{m} does not describe it (another SHA-256, size or schema)"));
    }
    if entry["sha256"] != manifest["sha256"] || entry["board"] != manifest["board"] || entry["source_commit"] != manifest["source_commit"] {
        bad(format!("index.json says another sha256, board or source_commit than {m}"));
    }
    match manifest["source_commit"].as_str() {
        Some(c) if c == commit => {}
        Some(c) => bad(format!("built from commit {}, not from {} (a stale image: build it again)", short(c), short(commit))),
        None => bad(format!("its manifest names no commit, it must be {}", short(commit))),
    }
    match (manifest["source_dirty"].as_bool(), allow_dirty) {
        (Some(false), _) | (_, true) => {}
        (Some(true), false) => bad(format!("built from commit {} with changes in the tree (--allow-dirty for a local look only)", short(commit))),
        (None, false) => bad("its manifest does not say whether the tree had changes (source_dirty): build it again".into()),
    }
    if board::tag(&bytes).as_deref() != Some(board_name) || board::known(board_name).is_none() {
        bad(format!("carries no Outglow board tag of {board_name:?}: only our own images go on the emulator's site"));
    }
    Ok((bin.to_string(), m.to_string()))
}

pub fn check(dir: &Path, commit: &str, allow_dirty: bool, forbidden: &[Forbidden]) -> Result<String> {
    let all = files(dir).with_context(|| dir.display().to_string())?;
    let mut problems = Vec::new();
    for f in &all {
        let rel = f.display().to_string();
        let at = dir.join(f);
        if std::fs::symlink_metadata(&at)?.file_type().is_symlink() {
            problems.push(format!("{rel}: a link, the assets are files"));
            continue;
        }
        if under_original(f) {
            problems.push(format!("{rel}: under original/, the original firmware's place of the flasher"));
        }
        let b = std::fs::read(&at).with_context(|| at.display().to_string())?;
        let h = emu::sha256(&b);
        if let Some(x) = forbidden.iter().find(|x| x.sha256 == h) {
            problems.push(format!("{rel}: {} (SHA-256 {}…): no original firmware on the emulator's site", x.what, short(&h)));
        }
        let ext = f.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
        if !matches!(ext.as_deref(), Some("bin" | "wasm")) && contains(&b, TEXT_FORBIDDEN) {
            problems.push(format!("{rel}: points to original/"));
        }
    }
    let index: Value = match std::fs::read_to_string(dir.join("index.json")) {
        Ok(t) => serde_json::from_str(&t).map_err(|e| anyhow!("{}: index.json: {e}", dir.display()))?,
        Err(e) => bail!("{}: no index.json ({e})", dir.display()),
    };
    if index["schema"] != emu::INDEX_SCHEMA {
        problems.push(format!("index.json: schema {}, not {}", index["schema"], emu::INDEX_SCHEMA));
    }
    match index["source_commit"].as_str() {
        Some(c) if c == commit => {}
        c => problems.push(format!("index.json: of commit {}, not of {}", c.map_or("none", short), short(commit))),
    }
    if index["source_dirty"] == true && !allow_dirty {
        problems.push(format!("index.json: of commit {} with changes in the tree (--allow-dirty for a local look only)", short(commit)));
    }
    let mut listed = vec!["index.json".to_string()];
    for (key, what) in [("module", "the module"), ("licenses", "the license list")] {
        match index[key].as_str().filter(|p| safe(p)) {
            Some(p) if dir.join(p).is_file() => listed.push(p.to_string()),
            _ => problems.push(format!("index.json: {what} ({key}) is not a file of this directory")),
        }
    }
    if let Some(m) = index["module"].as_str().filter(|p| safe(p)) {
        if std::fs::read(dir.join(m)).is_ok_and(|b| !b.starts_with(&crate::web::MAGIC)) {
            problems.push(format!("{m}: not a WebAssembly module"));
        }
    }
    let images = index["images"].as_array().cloned().unwrap_or_default();
    for entry in &images {
        match image(dir, entry, commit, allow_dirty, &mut problems) {
            Ok((bin, m)) => listed.extend([bin, m]),
            Err(e) => problems.push(e.to_string()),
        }
    }
    for entry in &images {
        let Some(trace) = entry.get("trace").filter(|t| !t.is_null()) else { continue };
        let target = images.iter().find(|i| i["id"] == *trace);
        let traced = target.is_some_and(|i| i["board"] == entry["board"] && i["variant"].as_array().is_some_and(|v| v.iter().any(|x| x == "trace")));
        if !traced {
            problems.push(format!("index.json: the image {} names {trace} as its trace build, which is no trace build of its board listed here", entry["id"].as_str().unwrap_or("?")));
        }
    }
    for f in &all {
        let rel = f.to_string_lossy().replace('\\', "/");
        if !listed.contains(&rel) {
            problems.push(format!("{rel}: not listed in index.json; only what it lists is published"));
        }
    }
    if !problems.is_empty() {
        bail!("{}: {} problem(s) in the emulator's assets\n{}", dir.display(), problems.len(), problems.join("\n"));
    }
    Ok(format!(
        "{}: {} image(s) of commit {}, each with its manifest and our board tag, the module and {}; none of {} original images, nothing under or pointing to original/",
        dir.display(),
        images.len(),
        short(commit),
        index["licenses"].as_str().unwrap_or_default(),
        forbidden.len()
    ))
}

#[cfg(test)]
mod tests;
