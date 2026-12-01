use std::path::Path;
use std::process::Command;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};

use crate::sh::{self, Sh};

pub const FILE: &str = "licenses.json";
pub const SCHEMA: u64 = 1;

pub const ALLOWED: [&str; 21] = [
    "0BSD",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "CC0-1.0",
    "GPL-2.0-or-later",
    "GPL-3.0-only",
    "GPL-3.0-or-later",
    "ISC",
    "LGPL-2.1-or-later",
    "LGPL-3.0-only",
    "LGPL-3.0-or-later",
    "MIT",
    "MIT-0",
    "MPL-2.0",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "Unlicense",
    "Zlib",
    "Zlib-acknowledgement",
];

pub const EXCEPTIONS: [&str; 1] = ["LLVM-exception"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locked {
    pub name: String,
    pub version: String,
    pub source: Option<String>,
}

pub fn parse_lock(text: &str) -> Result<Vec<Locked>> {
    let mut out: Vec<Locked> = Vec::new();
    let mut cur: Option<Locked> = None;
    let value = |l: &str, key: &str| l.strip_prefix(key).and_then(|r| r.trim_start().strip_prefix('=')).map(|v| v.trim().trim_matches('"').to_string());
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            out.extend(cur.take());
            if line == "[[package]]" {
                cur = Some(Locked { name: String::new(), version: String::new(), source: None });
            }
            continue;
        }
        let Some(p) = cur.as_mut() else { continue };
        if let Some(v) = value(line, "name") {
            p.name = v;
        } else if let Some(v) = value(line, "version") {
            p.version = v;
        } else if let Some(v) = value(line, "source") {
            p.source = Some(v);
        }
    }
    out.extend(cur);
    if let Some(p) = out.iter().find(|p| p.name.is_empty() || p.version.is_empty()) {
        bail!("Cargo.lock: a package without its name or version ({p:?})");
    }
    Ok(out)
}

fn allowed_term(t: &str) -> bool {
    match t.split_once(" WITH ") {
        Some((l, e)) => ALLOWED.contains(&l.trim()) && EXCEPTIONS.contains(&e.trim()),
        None => ALLOWED.contains(&t),
    }
}

pub fn compatible(expr: &str) -> bool {
    let e = expr.replace(['(', ')'], " ").replace('/', " OR ");
    let e = e.split_whitespace().collect::<Vec<_>>().join(" ");
    !e.is_empty() && e.split(" OR ").any(|alt| alt.split(" AND ").all(|t| allowed_term(t.trim())))
}

pub fn list(lock: &[Locked], metadata: &Value) -> Result<Value> {
    let known = metadata["packages"].as_array().ok_or_else(|| anyhow!("cargo metadata: no packages"))?;
    let mut packages = Vec::new();
    let mut refused = Vec::new();
    for p in lock {
        let m = known
            .iter()
            .find(|m| m["name"] == p.name.as_str() && m["version"] == p.version.as_str())
            .ok_or_else(|| anyhow!("{} {}: in Cargo.lock, not in cargo metadata", p.name, p.version))?;
        let license = m["license"].as_str().map(str::trim).filter(|l| !l.is_empty());
        match license {
            Some(l) if compatible(l) => {}
            Some(l) => refused.push(format!("{} {}: {l}", p.name, p.version)),
            None => refused.push(format!("{} {}: no license field", p.name, p.version)),
        }
        packages.push(json!({
            "name": p.name,
            "version": p.version,
            "license": license,
            "source": p.source.as_deref().unwrap_or("this repository"),
        }));
    }
    if !refused.is_empty() {
        bail!(
            "the module would carry code under a license not on the list of those compatible with GPL-3.0 (xtask/src/licenses.rs):\n{}",
            refused.join("\n")
        );
    }
    Ok(json!({ "schema": SCHEMA, "module": "webemu", "license": "GPL-3.0-or-later", "packages": packages }))
}

pub fn write(sh: &mut dyn Sh, cargo: &str, manifest: &Path, out: &Path) -> Result<usize> {
    let lock_path = manifest.with_file_name("Cargo.lock");
    let lock = parse_lock(&std::fs::read_to_string(&lock_path).with_context(|| lock_path.display().to_string())?)?;
    let mut cmd = Command::new(cargo);
    cmd.args(["metadata", "--format-version", "1", "--locked", "--offline", "--manifest-path"]).arg(manifest);
    let text = sh::output(sh, &mut cmd).context("cargo metadata of webemu")?;
    let metadata: Value = serde_json::from_str(&text).context("cargo metadata printed no JSON")?;
    let v = list(&lock, &metadata)?;
    std::fs::write(out, serde_json::to_string_pretty(&v)? + "\n").with_context(|| out.display().to_string())?;
    Ok(lock.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCK: &str = "# generated\nversion = 4\n\n[[package]]\nname = \"ble\"\nversion = \"0.1.0\"\ndependencies = [\n \"tc32emu\",\n]\n\n[[package]]\nname = \"libm\"\nversion = \"0.2.8\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"4ec2a862134d2a7d32d7983ddcdd1c4923530833c9f2ea1a44fc5fa473989058\"\n\n[[package]]\nname = \"webemu\"\nversion = \"0.1.0\"\n\n[metadata]\nx = 1\n";

    fn meta(licenses: &[(&str, &str, Option<&str>)]) -> Value {
        json!({ "packages": licenses.iter().map(|(n, v, l)| json!({ "name": n, "version": v, "license": l })).collect::<Vec<_>>() })
    }

    #[test]
    fn every_package_of_the_lock_is_read() {
        let l = parse_lock(LOCK).unwrap();
        assert_eq!(l.iter().map(|p| (p.name.as_str(), p.version.as_str())).collect::<Vec<_>>(), [("ble", "0.1.0"), ("libm", "0.2.8"), ("webemu", "0.1.0")]);
        assert_eq!(l[1].source.as_deref(), Some("registry+https://github.com/rust-lang/crates.io-index"));
        assert_eq!(l[0].source, None);
        let e = parse_lock("[[package]]\nname = \"x\"\n").unwrap_err().to_string();
        assert!(e.starts_with("Cargo.lock: a package without its name or version"), "{e}");
    }

    #[test]
    fn licenses_compatible_with_gpl3_and_not() {
        for ok in ["MIT", "Apache-2.0", "MIT OR Apache-2.0", "MIT/Apache-2.0", "(MIT OR Apache-2.0) AND Unicode-3.0", "Apache-2.0 WITH LLVM-exception", "GPL-3.0-or-later", "Unlicense OR MIT", "GPL-2.0-only OR MIT"] {
            assert!(compatible(ok), "{ok}");
        }
        for no in ["", "GPL-2.0-only", "Proprietary", "MIT AND GPL-2.0-only", "SSPL-1.0", "Apache-2.0 WITH Commons-Clause", "BUSL-1.1", "CC-BY-NC-4.0"] {
            assert!(!compatible(no), "{no}");
        }
    }

    #[test]
    fn the_list_has_an_entry_for_every_package_of_the_lock() {
        let l = parse_lock(LOCK).unwrap();
        let v = list(&l, &meta(&[("ble", "0.1.0", Some("Apache-2.0")), ("libm", "0.2.8", Some("MIT OR Apache-2.0")), ("webemu", "0.1.0", Some("GPL-3.0-or-later")), ("other", "1.0.0", Some("BUSL-1.1"))])).unwrap();
        let p = v["packages"].as_array().unwrap();
        assert_eq!(p.len(), l.len());
        assert_eq!(p[1], json!({ "name": "libm", "version": "0.2.8", "license": "MIT OR Apache-2.0", "source": "registry+https://github.com/rust-lang/crates.io-index" }));
        assert_eq!(p[0]["source"], "this repository");
        assert_eq!((v["schema"].clone(), v["license"].clone()), (json!(1), json!("GPL-3.0-or-later")));
    }

    #[test]
    fn a_license_off_the_list_or_missing_is_an_error_naming_the_package() {
        let l = parse_lock(LOCK).unwrap();
        let e = list(&l, &meta(&[("ble", "0.1.0", Some("Apache-2.0")), ("libm", "0.2.8", Some("SSPL-1.0")), ("webemu", "0.1.0", None)])).unwrap_err().to_string();
        assert!(e.starts_with("the module would carry code under a license not on the list of those compatible with GPL-3.0"), "{e}");
        assert!(e.ends_with("\nlibm 0.2.8: SSPL-1.0\nwebemu 0.1.0: no license field"), "{e}");
        let e = list(&l, &meta(&[("ble", "0.1.0", Some("MIT"))])).unwrap_err().to_string();
        assert_eq!(e, "libm 0.2.8: in Cargo.lock, not in cargo metadata");
        let e = list(&l, &meta(&[("ble", "0.1.0", Some("MIT")), ("libm", "0.2.9", Some("MIT")), ("webemu", "0.1.0", Some("MIT"))])).unwrap_err().to_string();
        assert_eq!(e, "libm 0.2.8: in Cargo.lock, not in cargo metadata");
        assert_eq!(list(&l, &json!({})).unwrap_err().to_string(), "cargo metadata: no packages");
    }

    #[test]
    fn a_lock_that_is_missing_or_a_list_that_cannot_be_written_is_an_error_naming_the_file() {
        use crate::sh::fake::{Fake, Tmp};
        let t = Tmp::new("licenses");
        let metadata = meta(&[("ble", "0.1.0", Some("Apache-2.0")), ("libm", "0.2.8", Some("MIT")), ("webemu", "0.1.0", Some("GPL-3.0-or-later"))]).to_string();
        let mut fake = Fake::new(move |_: &Command| (0, metadata.clone()));
        let e = write(&mut fake, "cargo", &t.path("Cargo.toml"), &t.path("out.json")).unwrap_err();
        assert_eq!(e.to_string(), t.path("Cargo.lock").display().to_string());
        t.put("Cargo.lock", LOCK);
        std::fs::create_dir_all(t.path("out.json")).unwrap();
        let e = write(&mut fake, "cargo", &t.path("Cargo.toml"), &t.path("out.json")).unwrap_err();
        assert_eq!(e.to_string(), t.path("out.json").display().to_string());
        assert_eq!(write(&mut fake, "cargo", &t.path("Cargo.toml"), &t.path("list.json")).unwrap(), 3);
    }
}
