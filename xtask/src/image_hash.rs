use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};

use crate::build::{self, Choice, Ctx, Variant};

pub const FILE_VERSION: &str = "01000000";
const KEY: &str = "TOUCHLINK_MASTER_KEY";
const LOCK: &str = "xtask/image.lock";
const HEADER: &str = "# cargo xtask image-hash --check: the SHA-256 of bulb-tc32.bin of these images, built in the Nix shell\n\
                      # with file version 01000000 and no touchlink master key. A commit that changes an image on purpose\n\
                      # rewrites its line with `cargo xtask image-hash --update` and says why.\n\
                      board\tprofile\tsha256\n";

const LOCKED: [(&str, &str); 3] = [(build::DEFAULT_BOARD, "bulb"), ("ESMLFzm_w6_TW-4.63", "bulb"), (build::DEFAULT_BOARD, "bulb-trace")];

#[derive(clap::Args)]
pub struct Args {
    #[doc = " the board (crates/bulb-tc32/boards.tsv); default the dimmable filament bulb"]
    #[arg(long)]
    board: Option<String>,
    #[command(flatten)]
    choice: Choice,
    #[doc = " build the images of xtask/image.lock and fail when one differs from its line"]
    #[arg(long, conflicts_with_all = ["update", "board", "profile", "no_ble", "trace", "no_sense"])]
    check: bool,
    #[doc = " build the images of xtask/image.lock and write their lines: the commit declares that it changes the image"]
    #[arg(long, conflicts_with_all = ["board", "profile", "no_ble", "trace", "no_sense"])]
    update: bool,
}

pub type Images = BTreeMap<(String, String), String>;

pub fn run(a: Args) -> Result<()> {
    build::with_real(|c| run_in(c, &a))
}

pub fn out_dir(root: &Path, board: &str, variant: &Variant) -> PathBuf {
    root.join("target/image-hash").join(format!("{}{}", build::dir_name(board), variant.suffix()))
}

pub fn keyless<T>(c: &mut Ctx, f: impl FnOnce(&mut Ctx) -> Result<T>) -> Result<T> {
    let env = c.env;
    let hidden = |k: &str| env(k).filter(|_| k != KEY);
    let mut inner = Ctx { root: c.root.clone(), sh: &mut *c.sh, env: &hidden, exe: c.exe.clone(), toolchain: c.toolchain.clone() };
    f(&mut inner)
}

pub fn sha256(data: &[u8]) -> String {
    Sha256::digest(data).iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

type Image = ((String, String), String);

fn hash(c: &mut Ctx, board: &str, variant: &Variant) -> Result<Image> {
    hash_of(c, board, variant, |c, out| build::image(c, board, variant, FILE_VERSION, out))
}

fn hash_of(c: &mut Ctx, board: &str, variant: &Variant, build: impl FnOnce(&mut Ctx, &Path) -> Result<()>) -> Result<Image> {
    let out = out_dir(&c.root, board, variant);
    keyless(c, |c| build(c, &out))?;
    let bin = out.join("bulb-tc32.bin");
    let data = std::fs::read(&bin).with_context(|| bin.display().to_string())?;
    Ok(((board.to_string(), variant.profile.clone()), sha256(&data)))
}

pub fn parse_lock(s: &str) -> Result<Images> {
    s.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#') && !l.starts_with("board\t"))
        .map(|(i, l)| match l.split('\t').collect::<Vec<_>>().as_slice() {
            [board, profile, sha] => Ok(((board.to_string(), profile.to_string()), sha.to_string())),
            _ => bail!("{LOCK} line {}: expected board, profile, sha256", i + 1),
        })
        .collect()
}

pub fn format_lock(images: &Images) -> String {
    images.iter().fold(String::from(HEADER), |s, line| s + &row(line) + "\n")
}

fn row(((board, profile), sha): (&(String, String), &String)) -> String {
    format!("{board}\t{profile}\t{sha}")
}

pub fn differences(locked: &Images, built: &Images) -> Vec<String> {
    let changed = built.iter().filter_map(|((board, profile), sha)| match locked.get(&(board.clone(), profile.clone())) {
        Some(was) if was == sha => None,
        Some(was) => Some(format!("{board} {profile}: sha256 {sha}, {LOCK} has {was}")),
        None => Some(format!("{board} {profile}: sha256 {sha}, no line in {LOCK}")),
    });
    let stale = locked.keys().filter(|k| !built.contains_key(k)).map(|(board, profile)| format!("{board} {profile}: a line in {LOCK}, but no such image is built"));
    changed.chain(stale).collect()
}

pub fn run_in(c: &mut Ctx, a: &Args) -> Result<()> {
    let locked_set = a.check || a.update;
    let (wanted, other_rustc): (Vec<(String, Variant)>, Vec<String>) = match locked_set {
        true => (LOCKED.iter().map(|(b, p)| Ok((b.to_string(), Variant::named(p)?))).collect::<Result<_>>()?, build::other_rustc(c)?),
        false => {
            a.choice.warn(&mut std::io::stderr());
            (vec![(a.board.clone().unwrap_or_else(|| build::DEFAULT_BOARD.into()), a.choice.variant()?)], Vec::new())
        }
    };
    if a.update && !other_rustc.is_empty() {
        bail!("{LOCK} is written only with the pinned rustc (in `nix develop`); this one: {}", other_rustc.join(", "));
    }
    let built = wanted.iter().map(|(b, v)| hash(c, b, v)).collect::<Result<Images>>()?;
    built.iter().for_each(|line| println!("{}", row(line)));
    let path = c.root.join(LOCK);
    match (a.check, a.update) {
        (false, false) => Ok(()),
        (_, true) => {
            std::fs::write(&path, format_lock(&built))?;
            println!("written to {}", path.display());
            Ok(())
        }
        (true, false) => {
            let locked = parse_lock(&std::fs::read_to_string(&path).with_context(|| path.display().to_string())?)?;
            verdict(&differences(&locked, &built), &other_rustc)
        }
    }
}

pub fn verdict(diffs: &[String], other_rustc: &[String]) -> Result<()> {
    diffs.iter().for_each(|d| eprintln!("{d}"));
    match (diffs.is_empty(), other_rustc.is_empty()) {
        (true, _) => println!("every image is the one of {LOCK}"),
        (false, false) => eprintln!("WARNING: not the pinned rustc ({}), so the images are not compared with {LOCK}", other_rustc.join(", ")),
        (false, true) => bail!(
            "the image changed. A change that only adds a feature or a #[cfg] must leave it byte for byte the same; \
             a change meant to alter it declares that with `cargo xtask image-hash --update` (commit message: `Image: changed (R), <reason>`). \
             What changed, by crate and module: `cargo xtask size --dir target/image-hash/<image> --against <size.json of the image before>`"
        ),
    }
    Ok(())
}

#[cfg(test)]
mod tests;
