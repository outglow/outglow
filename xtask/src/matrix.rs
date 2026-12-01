use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use anyhow::{bail, Context, Result};

use crate::build::{self, Ctx};
use crate::profiles::{Profile, CHECKED_LIMITS, FEATURES, NONE, PROFILES};
use crate::sh;

#[derive(clap::Args)]
#[command(about = "The host tests of the Zigbee stack and of the lamp on it (zigbee, zigbee-light) once per profile of xtask/src/profiles.rs and once without features, each in its own target directory (target/profiles/<name>)")]
pub struct TestArgs {
    #[arg(long = "profile", value_name = "NAME", help = "Only this profile (repeatable; `none` is the stack without features)")]
    profiles: Vec<String>,
    #[arg(long, help = "Print the table of profiles and stop")]
    list: bool,
}

#[derive(Debug, PartialEq)]
pub struct Set {
    pub name: String,
    pub args: Vec<String>,
    pub limits: &'static [(&'static str, usize)],
}

pub type Checked = (&'static str, &'static [&'static str], &'static [(&'static str, usize)]);

fn named(names: &[&str]) -> Vec<String> {
    vec!["--features".into(), names.join(",")]
}

fn set(name: &str, args: Vec<String>) -> Set {
    Set { name: name.into(), args, limits: &[] }
}

pub fn test_sets(profiles: &[Profile]) -> Vec<Set> {
    profiles.iter().map(|p| Set { limits: p.limits, ..set(p.name, named(p.zigbee)) }).chain([set(NONE, Vec::new())]).collect()
}

pub fn check_sets(profiles: &[Profile], features: &[&str], checked: &[Checked]) -> Vec<Set> {
    let alone = features.iter().map(|f| set(&format!("only {f}"), named(&[f])));
    let all = set("all", vec!["--all-features".into()]);
    let sized = checked.iter().map(|(name, features, limits)| Set { limits, ..set(name, named(features)) });
    test_sets(profiles).into_iter().chain(alone).chain([all]).chain(sized).collect()
}

fn arguments(s: &Set) -> String {
    let limits = s.limits.iter().map(|(name, n)| format!("ZIGBEE_{name}={n}"));
    let words: Vec<String> = limits.chain(s.args.iter().cloned()).collect();
    if words.is_empty() { "-".into() } else { words.join(" ") }
}

fn chosen(sets: Vec<Set>, names: &[String]) -> Result<Vec<Set>> {
    let known: Vec<&str> = sets.iter().map(|s| s.name.as_str()).collect();
    if let Some(bad) = names.iter().find(|n| !known.contains(&n.as_str())) {
        bail!("unknown profile {bad}; the profiles: {}", known.join(", "));
    }
    Ok(sets.into_iter().filter(|s| names.is_empty() || names.contains(&s.name)).collect())
}

fn words(list: &[&str]) -> String {
    match list {
        [] => "-".into(),
        _ => list.join(","),
    }
}

pub fn listing(profiles: &[Profile]) -> String {
    let rows: Vec<[String; 4]> = profiles
        .iter()
        .map(|p| [p.name.into(), words(p.zigbee), words(p.firmware), if p.tc32 { "TC32 image" } else { "-" }.into()])
        .collect();
    columns(&[["profile".into(), "zigbee features".into(), "firmware features".into(), "image".into()]], &rows)
}

fn columns<const N: usize>(head: &[[String; N]], rows: &[[String; N]]) -> String {
    let all: Vec<&[String; N]> = head.iter().chain(rows).collect();
    let widths: Vec<usize> = (0..N).map(|i| all.iter().map(|r| r[i].len()).max().unwrap_or(0)).collect();
    all.iter()
        .map(|r| r.iter().zip(&widths).map(|(cell, w)| format!("{cell:<w$}")).collect::<Vec<_>>().join("  ").trim_end().to_string() + "\n")
        .collect()
}

fn report(sets: &[Set], ok: &[bool]) -> String {
    let rows: Vec<[String; 3]> = sets
        .iter()
        .zip(ok)
        .map(|(s, ok)| [s.name.clone(), arguments(s), if *ok { "ok" } else { "FAILED" }.into()])
        .collect();
    columns(&[["set".into(), "cargo arguments".into(), "result".into()]], &rows)
}

fn run_sets(c: &mut Ctx, task: &str, sets: &[Set], mut command: impl FnMut(&Set) -> Command) -> Result<String> {
    let ok = sets
        .iter()
        .map(|s| {
            println!("== {task}: {}", s.name);
            let started = Instant::now();
            let st = c.sh.status(&mut command(s)).with_context(|| format!("starting cargo for {}", s.name))?;
            println!("== {task}: {} {} ({:.0} s)", s.name, if st.success() { "ok" } else { "FAILED" }, started.elapsed().as_secs_f64());
            Ok(st.success())
        })
        .collect::<Result<Vec<bool>>>()?;
    verdict(task, sets, &ok)
}

fn run_sets_together(c: &mut Ctx, task: &str, sets: &[Set], command: impl FnMut(&Set) -> Command) -> Result<String> {
    let names: Vec<&str> = sets.iter().map(|s| s.name.as_str()).collect();
    println!("== {task}: {} at once", names.join(", "));
    let started = Instant::now();
    let mut cmds: Vec<Command> = sets.iter().map(command).collect();
    let ok = c
        .sh
        .statuses(&mut cmds)
        .into_iter()
        .zip(sets)
        .map(|(st, s)| st.map(|st| st.success()).with_context(|| format!("starting cargo for {}", s.name)))
        .collect::<Result<Vec<bool>>>()?;
    let ok: Vec<bool> = ok.into_iter().chain(std::iter::repeat(false)).take(sets.len()).collect();
    println!("== {task}: done ({:.0} s)", started.elapsed().as_secs_f64());
    verdict(task, sets, &ok)
}

fn verdict(task: &str, sets: &[Set], ok: &[bool]) -> Result<String> {
    let table = report(sets, ok);
    let failed: Vec<&str> = sets.iter().zip(ok).filter(|(_, ok)| !**ok).map(|(s, _)| s.name.as_str()).collect();
    if !failed.is_empty() {
        print!("{table}");
        bail!("{task}: {} failed", failed.join(", "));
    }
    Ok(table)
}

fn cargo(c: &Ctx) -> String {
    sh::var(c.env, "CARGO").unwrap_or_else(|| "cargo".into())
}

const STACK_CRATES: [&str; 2] = ["zigbee", "zigbee-light"];

fn zigbee(cargo: &str, verb: &str, root: &Path, target: &Path) -> Command {
    let mut cmd = Command::new(cargo);
    cmd.arg(verb).arg("--manifest-path").arg(root.join("Cargo.toml")).args(STACK_CRATES.iter().flat_map(|c| ["-p", c])).env("CARGO_TARGET_DIR", target);
    cmd
}

pub fn test_run(a: TestArgs) -> Result<()> {
    if a.list {
        print!("{}", listing(PROFILES));
        return Ok(());
    }
    let sets = chosen(test_sets(PROFILES), &a.profiles)?;
    crate::build::with_real(|c| test_in(c, &sets)).map(|r| print!("{r}"))
}

pub fn test_in(c: &mut Ctx, sets: &[Set]) -> Result<String> {
    let (cargo, root) = (cargo(c), c.root.clone());
    let dir: PathBuf = crate::coverage::target_dir(c.env, &root).join("profiles");
    run_sets_together(c, "test-profiles", sets, |s| {
        let mut cmd = zigbee(&cargo, "test", &root, &dir.join(&s.name));
        build::with_limits(&mut cmd, s.limits).arg("--no-default-features").args(&s.args);
        cmd
    })
}

pub fn check_run() -> Result<()> {
    crate::build::with_real(|c| check_in(c, &check_sets(PROFILES, FEATURES, CHECKED_LIMITS))).map(|r| print!("{r}"))
}

pub fn check_in(c: &mut Ctx, sets: &[Set]) -> Result<String> {
    let (cargo, root) = (cargo(c), c.root.clone());
    let dir = crate::coverage::target_dir(c.env, &root).join("check-profiles");
    let rust_src = build::rust_lib_src(c)?;
    run_sets(c, "check-profiles", sets, |s| {
        let mut cmd = zigbee(&cargo, "check", &root, &dir);
        build::with_limits(build::for_target(&mut cmd, &rust_src), s.limits).args(["--target", build::TARGET, "--no-default-features"]).args(&s.args).args(build::BUILD_STD);
        cmd
    })
}

#[cfg(test)]
mod tests;
