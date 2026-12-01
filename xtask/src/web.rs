use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{anyhow, bail, Context, Result};
use sha2::{Digest, Sha256};

use crate::build::{self, Ctx, WASM_TARGET as TARGET};
use crate::{licenses, sh};

const MANIFEST: &str = "emulator/rs/web/Cargo.toml";
const MODULE: &str = "webemu.wasm";
const BUDGET: &str = "xtask/web-size.tsv";
const BUDGET_HEADER: &str = "# cargo xtask web: the website's emulator module (emulator/rs/web) after wasm-opt -O3 and gzipped (octets)\n\
                             # may not exceed its line. A commit that needs more rewrites it with `cargo xtask web --write-budget`\n\
                             # and says why.\n\
                             module\twasm_opt\tgzip\n";
pub const MAGIC: [u8; 8] = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
const IMPORTS: u8 = 2;

#[derive(clap::Args)]
pub struct Args {
    #[doc = " the directory of webemu.wasm; default emulator/rs/web/pkg"]
    #[arg(long)]
    out_dir: Option<PathBuf>,
    #[doc = " the module as rustc links it, without wasm-opt, and so not held to xtask/web-size.tsv"]
    #[arg(long, conflicts_with = "write_budget")]
    no_opt: bool,
    #[doc = " write xtask/web-size.tsv: the commit declares that the module may be this large"]
    #[arg(long)]
    write_budget: bool,
    #[doc = " also put the module and our images of the emulator's list built in target/ (each with its manifest of the"]
    #[doc = " commit checked out and its board tag) into site/public/emulator/ with their index.json, for the emulator page;"]
    #[doc = " refused from a tree with changes, and an image built from another commit or from changes is refused"]
    #[arg(long)]
    site: bool,
    #[doc = " with --site: a tree with changes and images built from it pass, for a local look only (index.json says so)"]
    #[arg(long, requires = "site")]
    allow_dirty: bool,
    #[doc = " with --site: every image of the emulator's list (EMULATOR_IMAGES, xtask/src/emu.rs) must be there, as in CI"]
    #[arg(long, requires = "site")]
    all_images: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sizes {
    pub wasm_opt: u64,
    pub gzip: u64,
}

pub fn run(a: Args) -> Result<()> {
    build::with_real(|c| run_in(c, &a)).map(|report| println!("{report}"))
}

fn remaps(env: sh::Env, root: &Path) -> String {
    let cargo_home = sh::var(env, "CARGO_HOME").map(PathBuf::from).or_else(|| sh::var(env, "HOME").map(|h| Path::new(&h).join(".cargo")));
    let mut flags: Vec<String> = cargo_home.map(|h| format!("--remap-path-prefix={}=cargo", h.display())).into_iter().collect();
    flags.push(format!("--remap-path-prefix={}=outglow", root.display()));
    flags.join("\x1f")
}

pub fn run_in(c: &mut Ctx, a: &Args) -> Result<String> {
    let site = if a.site { Some(site_source(c, a)?) } else { None };
    let cargo = sh::var(c.env, "CARGO").unwrap_or_else(|| "cargo".into());
    let target_dir = c.root.join("emulator/rs/web/target");
    let mut cmd = Command::new(&cargo);
    cmd.arg("build").arg("--manifest-path").arg(c.root.join(MANIFEST)).args(["--release", "--target", TARGET, "--lib", "--target-dir"]).arg(&target_dir);
    cmd.env("CARGO_ENCODED_RUSTFLAGS", remaps(c.env, &c.root))
        .env("RUSTC_WRAPPER", &c.exe)
        .env(build::WRAPPER_ENV, "1")
        .env_remove("RUSTC_WORKSPACE_WRAPPER");
    sh::run(c.sh, &mut cmd).context("building webemu for wasm32-unknown-unknown")?;
    let linked = target_dir.join(TARGET).join("release").join(MODULE);
    let out_dir = a.out_dir.clone().unwrap_or_else(|| c.root.join("emulator/rs/web/pkg"));
    std::fs::create_dir_all(&out_dir).with_context(|| out_dir.display().to_string())?;
    let out = out_dir.join(MODULE);
    let raw = std::fs::metadata(&linked).with_context(|| format!("{}: not linked", linked.display()))?.len();
    if a.no_opt {
        std::fs::copy(&linked, &out).with_context(|| out.display().to_string())?;
    } else {
        let mut opt = Command::new("wasm-opt");
        opt.arg("-O3").arg(&linked).arg("-o").arg(&out);
        sh::run(c.sh, &mut opt).context("wasm-opt (binaryen, in `nix develop`; or --no-opt)")?;
    }
    let module = std::fs::read(&out).with_context(|| out.display().to_string())?;
    let imported = imports(&module).with_context(|| out.display().to_string())?;
    if !imported.is_empty() {
        bail!("{MODULE} imports {}: something of std that needs a system (a thread, a file, a clock) is on the page's path", imported.join(", "));
    }
    let gzip = gzip_size(c, &out)?;
    let sizes = Sizes { wasm_opt: module.len() as u64, gzip };
    let hash: String = Sha256::digest(&module).iter().map(|b| format!("{b:02x}")).collect();
    let opt_label = if a.no_opt { "not optimized" } else { "after wasm-opt -O3" };
    let mut report = format!("{}: {raw} B linked, {} B {opt_label}, {} B gzipped, no imports\nsha256 {hash}", out.display(), sizes.wasm_opt, sizes.gzip);
    let path = c.root.join(BUDGET);
    if a.no_opt {
        let _ = write!(report, "\nnot held to {BUDGET} (--no-opt)");
    } else if a.write_budget {
        std::fs::write(&path, format_budget(sizes)).with_context(|| path.display().to_string())?;
        let _ = write!(report, "\nwritten to {}", path.display());
    } else {
        let budget = parse_budget(&std::fs::read_to_string(&path).with_context(|| path.display().to_string())?)?;
        judge(sizes, budget)?;
        let _ = write!(report, "\nwithin the budget of {BUDGET}");
    }
    let listed = out_dir.join(licenses::FILE);
    let n = licenses::write(c.sh, &cargo, &c.root.join(MANIFEST), &listed)?;
    let _ = write!(report, "\n{}: {n} packages of Cargo.lock, each under a license compatible with GPL-3.0", listed.display());
    if let Some(p) = site {
        let _ = write!(report, "\n{}", crate::emu::publish(&c.root, &out, &c.root.join("site/public/emulator"), &p)?);
    }
    Ok(report)
}

fn site_source(c: &mut Ctx, a: &Args) -> Result<crate::emu::Publish> {
    let commit = crate::emu::source_commit(&c.root).ok_or_else(|| anyhow!("{}: no commit checked out, and the site's images must name theirs", c.root.display()))?;
    let changes = crate::emu::changes(c.sh, &c.root).ok_or_else(|| anyhow!("git status: cannot tell whether the tree has changes, and the site's images come from a clean one"))?;
    if !changes.is_empty() && !a.allow_dirty {
        let shown: Vec<&str> = changes.iter().take(10).map(String::as_str).collect();
        let more = if changes.len() > shown.len() { format!("\n  and {} more", changes.len() - shown.len()) } else { String::new() };
        bail!(
            "the tree has changes beside commit {}, and the site's images are those of a commit: commit them or put them aside, \
             or --allow-dirty for a local look only\n  {}{more}",
            &commit[..12],
            shown.join("\n  ")
        );
    }
    let stock = [sh::var(c.env, "OUTGLOW_STOCK_DIR").map(PathBuf::from), Some(c.root.join("stock")), Some(c.root.join("site/public/original"))];
    Ok(crate::emu::Publish {
        commit,
        tree_dirty: !changes.is_empty(),
        allow_dirty: a.allow_dirty,
        all_images: a.all_images,
        stock: stock.into_iter().flatten().filter(|d| d.is_dir()).collect(),
    })
}

fn gzip_size(c: &mut Ctx, file: &Path) -> Result<u64> {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", "gzip -9 -n -c \"$0\" | wc -c"]).arg(file);
    let text = sh::output(c.sh, &mut cmd).context("gzip")?;
    text.trim().parse().map_err(|_| anyhow!("gzip | wc -c printed {:?}", text.trim()))
}

pub fn judge(is: Sizes, may: Sizes) -> Result<()> {
    let over: Vec<String> = [("after wasm-opt", is.wasm_opt, may.wasm_opt), ("gzipped", is.gzip, may.gzip)]
        .into_iter()
        .filter(|(_, is, may)| is > may)
        .map(|(label, is, may)| format!("{MODULE} {label}: {is} B, {} B more than the {may} B of {BUDGET}", is - may))
        .collect();
    match over.is_empty() {
        true => Ok(()),
        false => bail!("{}\nmake it smaller, or declare the growth with `cargo xtask web --write-budget` and say why in the commit", over.join("\n")),
    }
}

pub fn format_budget(s: Sizes) -> String {
    format!("{BUDGET_HEADER}webemu\t{}\t{}\n", s.wasm_opt, s.gzip)
}

pub fn parse_budget(text: &str) -> Result<Sizes> {
    let mut lines = text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).skip(1);
    let line = lines.next().ok_or_else(|| anyhow!("{BUDGET}: no line for webemu (`cargo xtask web --write-budget` writes it)"))?;
    let bad = || anyhow!("{BUDGET}: expected module, wasm_opt, gzip; got {line:?}");
    let f: Vec<&str> = line.split('\t').collect();
    let [name, wasm_opt, gzip] = f[..] else { return Err(bad()) };
    if name != "webemu" || lines.next().is_some() {
        return Err(bad());
    }
    Ok(Sizes { wasm_opt: wasm_opt.parse().map_err(|_| bad())?, gzip: gzip.parse().map_err(|_| bad())? })
}

fn byte(b: &[u8], at: &mut usize) -> Result<u8> {
    let v = *b.get(*at).ok_or_else(|| anyhow!("the module ends at {at}"))?;
    *at += 1;
    Ok(v)
}

fn leb(b: &[u8], at: &mut usize) -> Result<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let x = byte(b, at)?;
        v |= u64::from(x & 0x7f) << shift;
        if x & 0x80 == 0 {
            return Ok(v);
        }
    }
    bail!("a number longer than 64 bits ends at {at}")
}

fn name(b: &[u8], at: &mut usize) -> Result<String> {
    let n = usize::try_from(leb(b, at)?)?;
    let s = at.checked_add(n).and_then(|end| b.get(*at..end)).ok_or_else(|| anyhow!("a name of {n} B past the end at {at}"))?;
    *at += n;
    Ok(String::from_utf8_lossy(s).into_owned())
}

fn limits(b: &[u8], at: &mut usize) -> Result<()> {
    let flags = byte(b, at)?;
    leb(b, at)?;
    if flags & 1 != 0 {
        leb(b, at)?;
    }
    Ok(())
}

pub fn imports(b: &[u8]) -> Result<Vec<String>> {
    if b.get(..8) != Some(&MAGIC[..]) {
        bail!("not a WebAssembly module of version 1");
    }
    let mut at = 8;
    while at < b.len() {
        let id = byte(b, &mut at)?;
        let len = usize::try_from(leb(b, &mut at)?)?;
        let end = at.checked_add(len).filter(|&e| e <= b.len()).ok_or_else(|| anyhow!("section {id} of {len} B runs past the end"))?;
        if id != IMPORTS {
            at = end;
            continue;
        }
        let s = &b[..end];
        let mut out = Vec::new();
        for _ in 0..leb(s, &mut at)? {
            let module = name(s, &mut at)?;
            let field = name(s, &mut at)?;
            match byte(s, &mut at)? {
                0 => drop(leb(s, &mut at)?),
                1 => {
                    byte(s, &mut at)?;
                    limits(s, &mut at)?;
                }
                2 => limits(s, &mut at)?,
                3 => {
                    byte(s, &mut at)?;
                    byte(s, &mut at)?;
                }
                4 => {
                    byte(s, &mut at)?;
                    leb(s, &mut at)?;
                }
                k => bail!("import {module}.{field} of an unknown kind {k}"),
            }
            out.push(format!("{module}.{field}"));
        }
        return Ok(out);
    }
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sh::fake::{env, program, Fake, Tmp};

    fn section(id: u8, body: &[u8]) -> Vec<u8> {
        let mut s = vec![id, u8::try_from(body.len()).unwrap()];
        s.extend_from_slice(body);
        s
    }

    fn str(s: &str) -> Vec<u8> {
        [&[u8::try_from(s.len()).unwrap()][..], s.as_bytes()].concat()
    }

    fn module(imports: &[(&str, &str, &[u8])]) -> Vec<u8> {
        let mut m = MAGIC.to_vec();
        m.extend(section(1, &[1, 0x60, 0, 0]));
        if !imports.is_empty() {
            let mut body = vec![u8::try_from(imports.len()).unwrap()];
            for (module, field, desc) in imports {
                body.extend(str(module));
                body.extend(str(field));
                body.extend_from_slice(desc);
            }
            m.extend(section(IMPORTS, &body));
        }
        m.extend(section(7, &[1, 3, b'r', b'u', b'n', 0, 0]));
        m
    }

    #[test]
    fn a_module_without_an_import_section_imports_nothing() {
        assert_eq!(imports(&module(&[])).unwrap(), Vec::<String>::new());
        assert_eq!(imports(&MAGIC).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn imports_of_every_kind_are_named() {
        let m = module(&[
            ("wasi_snapshot_preview1", "fd_write", &[0, 0]),
            ("env", "table", &[1, 0x70, 1, 1, 0x80, 0x01]),
            ("env", "memory", &[2, 0, 17]),
            ("env", "g", &[3, 0x7f, 1]),
            ("env", "tag", &[4, 0, 0]),
        ]);
        assert_eq!(imports(&m).unwrap(), ["wasi_snapshot_preview1.fd_write", "env.table", "env.memory", "env.g", "env.tag"]);
    }

    #[test]
    fn a_broken_module_is_an_error() {
        assert_eq!(imports(b"\0asm\x02\0\0\0").unwrap_err().to_string(), "not a WebAssembly module of version 1");
        assert_eq!(imports(b"PK").unwrap_err().to_string(), "not a WebAssembly module of version 1");
        let m = module(&[("env", "now", &[0, 0])]);
        assert!(imports(&m[..m.len() - 10]).unwrap_err().to_string().starts_with("section 2 of "));
        let mut cut = MAGIC.to_vec();
        cut.extend([IMPORTS, 4, 1, 9, b'e', b'n']);
        assert_eq!(imports(&cut).unwrap_err().to_string(), "a name of 9 B past the end at 12");
        assert_eq!(imports(&module(&[("env", "x", &[9])])).unwrap_err().to_string(), "import env.x of an unknown kind 9");
        let mut long = MAGIC.to_vec();
        long.extend([IMPORTS, 0x80]);
        assert_eq!(imports(&long).unwrap_err().to_string(), "the module ends at 10");
        assert!(leb(&[0xff; 10], &mut 0).unwrap_err().to_string().starts_with("a number longer than 64 bits"));
        assert_eq!(leb(&[0xe5, 0x8e, 0x26], &mut 0).unwrap(), 624_485);
    }

    #[test]
    fn the_sources_of_the_repository_and_of_cargo_home_are_named_alike_on_every_machine() {
        let root = Path::new("/w/outglow");
        assert_eq!(remaps(&env(&[]), root), "--remap-path-prefix=/w/outglow=outglow");
        assert_eq!(remaps(&env(&[("HOME", "/home/u")]), root), "--remap-path-prefix=/home/u/.cargo=cargo\x1f--remap-path-prefix=/w/outglow=outglow");
        assert_eq!(remaps(&env(&[("HOME", "/home/u"), ("CARGO_HOME", "/c")]), root), "--remap-path-prefix=/c=cargo\x1f--remap-path-prefix=/w/outglow=outglow");
    }

    #[test]
    fn a_module_one_octet_over_its_budget_is_an_error_with_both_numbers() {
        let may = Sizes { wasm_opt: 459_215, gzip: 194_000 };
        judge(may, may).unwrap();
        judge(Sizes { wasm_opt: 400_000, gzip: 1 }, may).unwrap();
        let e = judge(Sizes { wasm_opt: 459_216, gzip: 194_000 }, may).unwrap_err().to_string();
        assert_eq!(
            e,
            "webemu.wasm after wasm-opt: 459216 B, 1 B more than the 459215 B of xtask/web-size.tsv\n\
             make it smaller, or declare the growth with `cargo xtask web --write-budget` and say why in the commit"
        );
        let e = judge(Sizes { wasm_opt: 459_216, gzip: 194_001 }, may).unwrap_err().to_string();
        assert!(e.starts_with("webemu.wasm after wasm-opt: 459216 B, 1 B more than the 459215 B of xtask/web-size.tsv\nwebemu.wasm gzipped: 194001 B, 1 B more than the 194000 B of"), "{e}");
    }

    #[test]
    fn the_budget_file() {
        let s = Sizes { wasm_opt: 1, gzip: 2 };
        assert_eq!(parse_budget(&format_budget(s)).unwrap(), s);
        assert!(format_budget(s).ends_with("module\twasm_opt\tgzip\nwebemu\t1\t2\n"));
        assert_eq!(parse_budget("# c\nmodule\twasm_opt\tgzip\n").unwrap_err().to_string(), "xtask/web-size.tsv: no line for webemu (`cargo xtask web --write-budget` writes it)");
        for bad in ["other\t1\t2", "webemu\t1", "webemu\tx\t2", "webemu\t1\ty", "webemu\t1\t2\nwebemu\t1\t2"] {
            let e = parse_budget(&format!("module\twasm_opt\tgzip\n{bad}\n")).unwrap_err().to_string();
            assert!(e.starts_with("xtask/web-size.tsv: expected module, wasm_opt, gzip; got "), "{bad}: {e}");
        }
        let committed = std::fs::read_to_string(crate::root().join(BUDGET)).unwrap();
        assert_eq!(format_budget(parse_budget(&committed).unwrap()), committed);
    }

    const LOCK: &str = "version = 4\n\n[[package]]\nname = \"tc32emu\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"webemu\"\nversion = \"0.1.0\"\n";
    const METADATA: &str = r#"{"packages":[{"name":"webemu","version":"0.1.0","license":"GPL-3.0-or-later"},{"name":"tc32emu","version":"0.1.0","license":"Apache-2.0"}]}"#;

    fn web(t: &Tmp, a: &Args, linked: &[u8], gzip: &str) -> (Result<String>, Vec<String>) {
        web_in(t, a, linked, gzip, "")
    }

    fn web_in(t: &Tmp, a: &Args, linked: &[u8], gzip: &str, git_status: &str) -> (Result<String>, Vec<String>) {
        t.put("emulator/rs/web/Cargo.lock", LOCK);
        let e = env(&[("CARGO", "/bin/cargo")]);
        let root = t.0.clone();
        let mut fake = Fake::new(|c: &Command| match program(c).as_str() {
            "cargo" if c.get_args().next().is_some_and(|a| a == "metadata") => (0, METADATA.into()),
            "cargo" => {
                t.put("emulator/rs/web/target/wasm32-unknown-unknown/release/webemu.wasm", linked);
                (0, String::new())
            }
            "wasm-opt" => {
                let args: Vec<_> = c.get_args().collect();
                std::fs::write(args[3], &linked[..linked.len() - 1]).unwrap();
                (0, String::new())
            }
            "sh" => (0, gzip.into()),
            _ => (0, git_status.into()),
        });
        let mut c = Ctx { root, sh: &mut fake, env: &e, exe: "/x".into(), toolchain: "/t".into() };
        let r = run_in(&mut c, a);
        (r, fake.log)
    }

    #[test]
    fn the_module_is_built_optimized_and_held_to_its_budget() {
        let t = Tmp::new("web");
        std::fs::create_dir_all(t.path("xtask")).unwrap();
        let r = t.0.display().to_string();
        let mut linked = module(&[]);
        linked.push(0);
        let n = linked.len() as u64 - 1;
        let a = Args { out_dir: None, no_opt: false, write_budget: true, site: false, allow_dirty: false, all_images: false };
        let (rep, log) = web(&t, &a, &linked, "7\n");
        let rep = rep.unwrap();
        assert!(rep.starts_with(&format!("{r}/emulator/rs/web/pkg/webemu.wasm: {} B linked, {n} B after wasm-opt -O3, 7 B gzipped, no imports\nsha256 ", n + 1)), "{rep}");
        assert!(rep.contains(&format!("\nwritten to {r}/xtask/web-size.tsv\n")), "{rep}");
        assert!(rep.ends_with(&format!("\n{r}/emulator/rs/web/pkg/licenses.json: 2 packages of Cargo.lock, each under a license compatible with GPL-3.0")), "{rep}");
        let listed: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(t.path("emulator/rs/web/pkg/licenses.json")).unwrap()).unwrap();
        assert_eq!(listed["packages"][0], serde_json::json!({ "name": "tc32emu", "version": "0.1.0", "license": "Apache-2.0", "source": "this repository" }));
        assert_eq!(
            log,
            [
                format!("CARGO_ENCODED_RUSTFLAGS=--remap-path-prefix={r}=outglow OUTGLOW_RUSTC_WRAPPER=1 -u RUSTC_WORKSPACE_WRAPPER RUSTC_WRAPPER=/x /bin/cargo build --manifest-path {r}/emulator/rs/web/Cargo.toml --release --target wasm32-unknown-unknown --lib --target-dir {r}/emulator/rs/web/target"),
                format!("wasm-opt -O3 {r}/emulator/rs/web/target/wasm32-unknown-unknown/release/webemu.wasm -o {r}/emulator/rs/web/pkg/webemu.wasm"),
                format!("sh -c gzip -9 -n -c \"$0\" | wc -c {r}/emulator/rs/web/pkg/webemu.wasm"),
                format!("/bin/cargo metadata --format-version 1 --locked --offline --manifest-path {r}/emulator/rs/web/Cargo.toml"),
            ]
        );
        assert_eq!(parse_budget(&std::fs::read_to_string(t.path(BUDGET)).unwrap()).unwrap(), Sizes { wasm_opt: n, gzip: 7 });
        let a = Args { write_budget: false, ..a };
        assert!(web(&t, &a, &linked, "7").0.unwrap().contains("\nwithin the budget of xtask/web-size.tsv\n"));
        let e = web(&t, &a, &linked, "8").0.unwrap_err().to_string();
        assert!(e.starts_with("webemu.wasm gzipped: 8 B, 1 B more than the 7 B of xtask/web-size.tsv\n"), "{e}");
        let e = web(&t, &a, &linked, "many").0.unwrap_err().to_string();
        assert_eq!(e, "gzip | wc -c printed \"many\"");
        let out = t.path("elsewhere");
        let a = Args { out_dir: Some(out.clone()), no_opt: true, write_budget: false, site: false, allow_dirty: false, all_images: false };
        let mut big = linked.clone();
        big.extend([0; 63]);
        let (rep, log) = web(&t, &a, &big, "99");
        let rep = rep.unwrap();
        assert!(rep.contains(&format!("{} B linked, {} B not optimized, 99 B gzipped", n + 64, n + 64)), "{rep}");
        assert!(rep.contains("\nnot held to xtask/web-size.tsv (--no-opt)\n"), "{rep}");
        assert_eq!(log.len(), 3);
        assert!(out.join(licenses::FILE).exists());
        assert_eq!(std::fs::read(out.join(MODULE)).unwrap(), big);
    }

    #[test]
    fn the_site_is_published_only_from_a_clean_tree_of_a_commit() {
        let t = Tmp::new("web-site");
        std::fs::create_dir_all(t.path("xtask")).unwrap();
        let r = t.0.display().to_string();
        let mut linked = module(&[]);
        linked.push(0);
        let site = Args { out_dir: None, no_opt: false, write_budget: true, site: true, allow_dirty: false, all_images: false };
        let (res, log) = web_in(&t, &site, &linked, "7", "");
        assert_eq!(res.unwrap_err().to_string(), format!("{r}: no commit checked out, and the site's images must name theirs"));
        assert!(log.is_empty(), "{log:?}");
        let h = "0123456789abcdef0123456789abcdef01234567";
        t.put(".git/HEAD", format!("{h}\n"));
        let changes: String = (0..12).map(|i| format!(" M crates/f{i}.rs\n")).collect();
        let (res, log) = web_in(&t, &site, &linked, "7", &changes);
        let e = res.unwrap_err().to_string();
        assert!(
            e.starts_with(
                "the tree has changes beside commit 0123456789ab, and the site's images are those of a commit: commit them or put them aside, \
                 or --allow-dirty for a local look only\n   M crates/f0.rs\n"
            ),
            "{e}"
        );
        assert!(e.ends_with("\n   M crates/f9.rs\n  and 2 more"), "{e}");
        let ten: String = (0..10).map(|i| format!(" M crates/f{i}.rs\n")).collect();
        let e = web_in(&t, &site, &linked, "7", &ten).0.unwrap_err().to_string();
        assert!(e.ends_with("\n   M crates/f9.rs"), "{e}");
        assert_eq!(log, [format!("git -C {r} status --porcelain")]);
        let out = |a: &Args, status: &str| web_in(&t, a, &linked, "7", status).0;
        let index = || -> serde_json::Value { serde_json::from_str(&std::fs::read_to_string(t.path("site/public/emulator/index.json")).unwrap()).unwrap() };
        let rep = out(&site, "").unwrap();
        assert!(rep.contains(&format!("\n{r}/target/tc32: not built (cargo xtask build --board ESMLFzm_w6_Dimm-4.63), left out\n")), "{rep}");
        assert!(rep.ends_with(&format!("0 image(s) and the module in {r}/site/public/emulator")), "{rep}");
        assert_eq!((index()["source_commit"].as_str(), index()["source_dirty"].as_bool()), (Some(h), Some(false)));
        let local = Args { out_dir: None, no_opt: false, write_budget: true, site: true, allow_dirty: true, all_images: false };
        out(&local, " M a.rs\n").unwrap();
        assert_eq!(index()["source_dirty"], true);
        let every = Args { out_dir: None, no_opt: false, write_budget: true, site: true, allow_dirty: false, all_images: true };
        assert!(out(&every, "").unwrap_err().to_string().starts_with("not published, 7 image(s) of the emulator's list refused:\n"));
        let mut fake = Fake::new(|_: &Command| (128, "fatal".into()));
        let e = env(&[]);
        let mut c = Ctx { root: t.0.clone(), sh: &mut fake, env: &e, exe: "/x".into(), toolchain: "/t".into() };
        let err = run_in(&mut c, &site).unwrap_err().to_string();
        assert_eq!(err, "git status: cannot tell whether the tree has changes, and the site's images come from a clean one");
    }

    #[test]
    fn a_module_with_an_import_is_refused_with_its_name() {
        let t = Tmp::new("web-import");
        let mut linked = module(&[("env", "now", &[0, 0]), ("wasi_snapshot_preview1", "fd_write", &[0, 0])]);
        linked.push(0);
        let a = Args { out_dir: None, no_opt: false, write_budget: true, site: false, allow_dirty: false, all_images: false };
        let e = web(&t, &a, &linked, "1").0.unwrap_err().to_string();
        assert_eq!(e, "webemu.wasm imports env.now, wasi_snapshot_preview1.fd_write: something of std that needs a system (a thread, a file, a clock) is on the page's path");
        assert!(!t.path(BUDGET).exists());
    }

    #[test]
    fn failures_of_the_tools() {
        let t = Tmp::new("web-fail");
        let e = env(&[]);
        let mut fake = Fake::new(|_: &Command| (101, String::new()));
        let mut c = Ctx { root: t.0.clone(), sh: &mut fake, env: &e, exe: "/x".into(), toolchain: "/t".into() };
        let a = Args { out_dir: None, no_opt: false, write_budget: false, site: false, allow_dirty: false, all_images: false };
        assert_eq!(format!("{:#}", run_in(&mut c, &a).unwrap_err()), "building webemu for wasm32-unknown-unknown: \"cargo\" failed (exit status: 101)");
        assert_eq!(fake.log.len(), 1);
        t.put("emulator/rs/web/target/wasm32-unknown-unknown/release/webemu.wasm", MAGIC);
        let mut fake = Fake::new(|c: &Command| (i32::from(program(c) == "wasm-opt"), String::new()));
        let mut c = Ctx { root: t.0.clone(), sh: &mut fake, env: &e, exe: "/x".into(), toolchain: "/t".into() };
        assert_eq!(format!("{:#}", run_in(&mut c, &a).unwrap_err()), "wasm-opt (binaryen, in `nix develop`; or --no-opt): \"wasm-opt\" failed (exit status: 1)");
        let mut fake = Fake::new(|c: &Command| {
            if program(c) == "wasm-opt" {
                std::fs::write(c.get_args().nth(3).unwrap(), MAGIC).unwrap();
            }
            (0, "1".into())
        });
        let mut c = Ctx { root: t.0.clone(), sh: &mut fake, env: &e, exe: "/x".into(), toolchain: "/t".into() };
        let err = format!("{:#}", run_in(&mut c, &a).unwrap_err());
        assert!(err.starts_with(&format!("{}/xtask/web-size.tsv: ", t.0.display())), "{err}");
    }

    fn files_fail(t: &Tmp, a: &Args, opt_writes: Option<&'static [u8]>) -> String {
        let e = env(&[]);
        let mut fake = Fake::new(move |c: &Command| {
            if let (true, Some(b)) = (program(c) == "wasm-opt", opt_writes) {
                std::fs::write(c.get_args().nth(3).unwrap(), b).unwrap();
            }
            (0, "1".into())
        });
        let mut c = Ctx { root: t.0.clone(), sh: &mut fake, env: &e, exe: "/x".into(), toolchain: "/t".into() };
        format!("{:#}", run_in(&mut c, a).unwrap_err())
    }

    #[test]
    fn files_that_cannot_be_made_read_or_written_are_errors_naming_them() {
        let t = Tmp::new("web-files");
        let r = t.0.display().to_string();
        let a = Args { out_dir: None, no_opt: false, write_budget: false, site: false, allow_dirty: false, all_images: false };
        let e = files_fail(&t, &a, None);
        assert!(e.starts_with(&format!("{r}/emulator/rs/web/target/wasm32-unknown-unknown/release/webemu.wasm: not linked: ")), "{e}");
        t.put("emulator/rs/web/target/wasm32-unknown-unknown/release/webemu.wasm", MAGIC);
        t.put("taken", "a file");
        let e = files_fail(&t, &Args { out_dir: Some(t.path("taken")), ..a }, None);
        assert!(e.starts_with(&format!("{r}/taken: ")), "{e}");
        std::fs::create_dir_all(t.path("dir/webemu.wasm")).unwrap();
        let e = files_fail(&t, &Args { out_dir: Some(t.path("dir")), no_opt: true, ..a }, None);
        assert!(e.starts_with(&format!("{r}/dir/webemu.wasm: ")), "{e}");
        let e = files_fail(&t, &a, None);
        assert!(e.starts_with(&format!("{r}/emulator/rs/web/pkg/webemu.wasm: ")), "nothing written by wasm-opt: {e}");
        let e = files_fail(&t, &a, Some(b"no module"));
        assert!(e.starts_with(&format!("{r}/emulator/rs/web/pkg/webemu.wasm: ")), "not a module: {e}");
        std::fs::create_dir_all(t.path("xtask/web-size.tsv")).unwrap();
        let e = files_fail(&t, &Args { write_budget: true, ..a }, Some(&MAGIC));
        assert!(e.starts_with(&format!("{r}/xtask/web-size.tsv: ")), "{e}");
    }
}
