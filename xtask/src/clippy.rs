use std::path::Path;
use std::process::{Command, ExitStatus};

use anyhow::{bail, Context, Result};

use crate::build::Ctx;
use crate::sh;

pub struct Unit {
    pub name: &'static str,
    pub manifest: &'static str,
    pub runs: &'static [&'static [&'static str]],
    pub env: &'static [(&'static str, &'static str)],
}

const HOST: &str = "Cargo.toml";
const TC32: &str = "crates/bulb-tc32/Cargo.toml";
const SENSOR: &[&str] = &["--no-default-features", "--features", "sensor,zigbee/profile-sleepy-sensor"];
const STACK: &[&[&str]] = &[
    &["-p", "zigbee"],
    &["-p", "zigbee", "--all-features"],
    &["-p", "zigbee", "--features", "profile-router-light"],
    &["-p", "zigbee", "--features", "profile-router"],
    &["-p", "zigbee", "--features", "profile-end-device"],
    &["-p", "zigbee", "--features", "profile-sleepy-sensor"],
];
const LIGHT: &[&[&str]] = &[
    &["-p", "zigbee-light"],
    &["-p", "zigbee-light", "--all-features"],
    &["-p", "zigbee-light", "--features", "profile-router-light"],
    &["-p", "zigbee-light", "--features", "profile-router"],
    &["-p", "zigbee-light", "--features", "profile-end-device"],
    &["-p", "zigbee-light", "--features", "profile-sleepy-sensor"],
];

const UNITS: &[Unit] = &[
    Unit { name: "memcap", manifest: HOST, runs: &[&["-p", "memcap"]], env: &[] },
    Unit { name: "bulb-core", manifest: HOST, runs: &[&["-p", "bulb-core"]], env: &[] },
    Unit { name: "bulb-sim", manifest: HOST, runs: &[&["-p", "bulb-sim"]], env: &[] },
    Unit { name: "zb-crypto", manifest: HOST, runs: &[&["-p", "zb-crypto"]], env: &[] },
    Unit { name: "zigbee", manifest: HOST, runs: STACK, env: &[] },
    Unit { name: "zigbee-light", manifest: HOST, runs: LIGHT, env: &[] },
    Unit { name: "zigbee-sim", manifest: HOST, runs: &[&["-p", "zigbee-sim"]], env: &[] },
    Unit { name: "ble", manifest: HOST, runs: &[&["-p", "ble"]], env: &[] },
    Unit { name: "sense", manifest: HOST, runs: &[&["-p", "sense"]], env: &[] },
    Unit { name: "zigbee-sense", manifest: HOST, runs: &[&["-p", "zigbee-sense"]], env: &[] },
    Unit { name: "zigbee-bulb", manifest: HOST, runs: &[&["-p", "zigbee-bulb"]], env: &[] },
    Unit { name: "zigbee-examples", manifest: HOST, runs: &[&["-p", "zigbee-examples"], &["-p", "zigbee-examples", "--all-features"]], env: &[] },
    Unit { name: "zigbee-sensors", manifest: HOST, runs: &[&["-p", "zigbee-sensors"], &["-p", "zigbee-sensors", "--all-features"]], env: &[] },
    Unit { name: "outglow-image", manifest: HOST, runs: &[&["-p", "outglow-image"]], env: &[] },
    Unit { name: "outglow", manifest: HOST, runs: &[&["-p", "outglow"]], env: &[] },
    Unit { name: "xtask", manifest: HOST, runs: &[&["-p", "xtask"]], env: &[] },
    Unit { name: "bulb-tc32", manifest: TC32, runs: &[&[], &["--no-default-features", "--features", "zigbee/profile-router-light"], &["--features", "trace"]], env: &[] },
    Unit { name: "sensor", manifest: TC32, runs: &[SENSOR], env: &[("BULB_BOARD", crate::build::BATTERY_BOARD)] },
    Unit { name: "emulator", manifest: "emulator/rs/Cargo.toml", runs: &[&["--workspace"]], env: &[] },
    Unit { name: "webemu", manifest: "emulator/rs/web/Cargo.toml", runs: &[&[]], env: &[] },
];

const NOT_YET: &[(&str, &str)] = &[];

const LINTS: [&str; 5] = ["--all-targets", "--no-deps", "--", "-D", "warnings"];

pub fn run() -> Result<()> {
    crate::build::with_real(|c| run_in(c, UNITS, NOT_YET)).map(|report| println!("{report}"))
}

fn waits(not_yet: &[(&str, &str)], name: &str) -> bool {
    not_yet.iter().any(|(n, _)| *n == name)
}

fn command(cargo: &str, root: &Path, unit: &Unit, run: &[&str]) -> Command {
    let mut cmd = Command::new(cargo);
    cmd.envs(unit.env.iter().copied()).arg("clippy").arg("--manifest-path").arg(root.join(unit.manifest)).args(run).args(LINTS);
    cmd
}

fn summary(clean: usize, not_yet: &[(&str, &str)]) -> String {
    let names: Vec<&str> = not_yet.iter().map(|(n, _)| *n).collect();
    match names.is_empty() {
        true => format!("clippy: {clean} clean under -D warnings"),
        false => format!("clippy: {clean} clean under -D warnings; not checked yet: {}", names.join(", ")),
    }
}

pub fn run_in(c: &mut Ctx, units: &[Unit], not_yet: &[(&str, &str)]) -> Result<String> {
    let cargo = sh::var(c.env, "CARGO").unwrap_or_else(|| "cargo".into());
    for (name, why) in not_yet {
        println!("clippy: {name} is not checked yet: {why}");
    }
    let checked: Vec<&Unit> = units.iter().filter(|u| !waits(not_yet, u.name)).collect();
    let mut dirty = Vec::new();
    for unit in &checked {
        println!("clippy: {}", unit.name);
        let statuses: std::io::Result<Vec<ExitStatus>> = unit.runs.iter().map(|run| c.sh.status(&mut command(&cargo, &c.root, unit, run))).collect();
        let statuses = statuses.with_context(|| format!("starting cargo clippy for {}", unit.name))?;
        if !statuses.iter().all(ExitStatus::success) {
            dirty.push(unit.name);
        }
    }
    if !dirty.is_empty() {
        bail!("clippy has findings in {} (fix them; a lint is switched off only in [workspace.lints.clippy], with its reason)", dirty.join(", "));
    }
    Ok(summary(checked.len(), not_yet))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sh::fake::{env, Fake};

    const A: Unit = Unit { name: "a", manifest: "Cargo.toml", runs: &[&["-p", "a"]], env: &[] };
    const B: Unit = Unit { name: "b", manifest: "b/Cargo.toml", runs: &[&[], &["--features", "x"], &["--features", "y"]], env: &[] };
    const C: Unit = Unit { name: "c", manifest: "c/Cargo.toml", runs: &[&["--workspace"]], env: &[("BOARD", "k")] };

    fn clippy(vars: &[(&str, &str)], units: &[Unit], not_yet: &[(&str, &str)], fail: &[&str]) -> (Result<String>, Vec<String>) {
        let e = env(vars);
        let mut fake = Fake::new(|c: &Command| {
            let line = crate::sh::fake::describe(c);
            (i32::from(fail.iter().any(|f| line.contains(f))), String::new())
        });
        let mut c = Ctx { root: "/r".into(), sh: &mut fake, env: &e, exe: "/x".into(), toolchain: "/t".into() };
        let r = run_in(&mut c, units, not_yet);
        (r, fake.log)
    }

    #[test]
    fn every_unit_that_does_not_wait_is_run_with_warnings_as_errors() {
        let (r, log) = clippy(&[], UNITS, NOT_YET, &[]);
        assert_eq!(r.unwrap(), "clippy: 20 clean under -D warnings");
        let host = |p: &str| format!("cargo clippy --manifest-path /r/Cargo.toml -p {p} --all-targets --no-deps -- -D warnings");
        let tc32 = |f: &str| format!("cargo clippy --manifest-path /r/crates/bulb-tc32/Cargo.toml {f}--all-targets --no-deps -- -D warnings");
        assert_eq!(
            log,
            [
                host("memcap"),
                host("bulb-core"),
                host("bulb-sim"),
                host("zb-crypto"),
                host("zigbee"),
                host("zigbee --all-features"),
                host("zigbee --features profile-router-light"),
                host("zigbee --features profile-router"),
                host("zigbee --features profile-end-device"),
                host("zigbee --features profile-sleepy-sensor"),
                host("zigbee-light"),
                host("zigbee-light --all-features"),
                host("zigbee-light --features profile-router-light"),
                host("zigbee-light --features profile-router"),
                host("zigbee-light --features profile-end-device"),
                host("zigbee-light --features profile-sleepy-sensor"),
                host("zigbee-sim"),
                host("ble"),
                host("sense"),
                host("zigbee-sense"),
                host("zigbee-bulb"),
                host("zigbee-examples"),
                host("zigbee-examples --all-features"),
                host("zigbee-sensors"),
                host("zigbee-sensors --all-features"),
                host("outglow-image"),
                host("outglow"),
                host("xtask"),
                tc32(""),
                tc32("--no-default-features --features zigbee/profile-router-light "),
                tc32("--features trace "),
                format!("BULB_BOARD=LILYGO_T_ZigBee-1.00 {}", tc32("--no-default-features --features sensor,zigbee/profile-sleepy-sensor ")),
                "cargo clippy --manifest-path /r/emulator/rs/Cargo.toml --workspace --all-targets --no-deps -- -D warnings".to_string(),
                "cargo clippy --manifest-path /r/emulator/rs/web/Cargo.toml --all-targets --no-deps -- -D warnings".to_string(),
            ]
        );
    }

    #[test]
    fn without_exclusions_every_unit_and_every_feature_set_is_run() {
        let (r, log) = clippy(&[("CARGO", "/bin/cargo")], &[A, B, C], &[], &[]);
        assert_eq!(r.unwrap(), "clippy: 3 clean under -D warnings");
        assert_eq!(
            log,
            [
                "/bin/cargo clippy --manifest-path /r/Cargo.toml -p a --all-targets --no-deps -- -D warnings",
                "/bin/cargo clippy --manifest-path /r/b/Cargo.toml --all-targets --no-deps -- -D warnings",
                "/bin/cargo clippy --manifest-path /r/b/Cargo.toml --features x --all-targets --no-deps -- -D warnings",
                "/bin/cargo clippy --manifest-path /r/b/Cargo.toml --features y --all-targets --no-deps -- -D warnings",
                "BOARD=k /bin/cargo clippy --manifest-path /r/c/Cargo.toml --workspace --all-targets --no-deps -- -D warnings",
            ]
        );
    }

    #[test]
    fn findings_fail_the_run_after_every_unit_was_checked() {
        let (r, log) = clippy(&[], &[A, B, C], &[], &["-p a"]);
        assert_eq!(r.unwrap_err().to_string(), "clippy has findings in a (fix them; a lint is switched off only in [workspace.lints.clippy], with its reason)");
        assert_eq!(log.len(), 5);
        for one in ["b/Cargo.toml --all-targets", "--features x", "--features y"] {
            let (r, log) = clippy(&[], &[A, B, C], &[], &[one, "--workspace"]);
            assert!(r.unwrap_err().to_string().starts_with("clippy has findings in b, c (fix them;"), "{one}");
            assert_eq!(log.len(), 5);
        }
    }

    #[test]
    fn a_unit_that_waits_is_not_run_and_is_named() {
        let (r, log) = clippy(&[], &[A, B, C], &[("b", "later")], &[]);
        assert_eq!(r.unwrap(), "clippy: 2 clean under -D warnings; not checked yet: b");
        assert_eq!(log.len(), 2);
        assert!(waits(&[("b", "later")], "b") && !waits(&[("b", "later")], "a") && !waits(&[], "b"));
        let (r, log) = clippy(&[], &[A, B, C], &[("a", "later"), ("b", "later"), ("c", "later")], &["clippy"]);
        assert_eq!(r.unwrap(), "clippy: 0 clean under -D warnings; not checked yet: a, b, c");
        assert!(log.is_empty());
    }

    #[test]
    fn a_missing_cargo() {
        let mut real = crate::sh::Real;
        let e = env(&[("CARGO", "/nonexistent/cargo")]);
        let mut c = Ctx { root: "/r".into(), sh: &mut real, env: &e, exe: "/x".into(), toolchain: "/t".into() };
        let err = run_in(&mut c, &[B], &[]).unwrap_err().to_string();
        assert_eq!(err, "starting cargo clippy for b");
    }

    #[test]
    fn the_table_names_every_crate_of_the_repository() {
        let root = crate::root();
        let manifest = std::fs::read_to_string(root.join(HOST)).unwrap();
        let members = manifest.lines().find_map(|l| l.strip_prefix("members = [")).unwrap().trim_end_matches(']');
        let members: Vec<&str> = members.split(", ").map(|m| m.trim_matches('"').rsplit('/').next().unwrap()).collect();
        let host: Vec<&Unit> = UNITS.iter().filter(|u| u.manifest == HOST).collect();
        assert_eq!(host.iter().map(|u| u.name).collect::<Vec<_>>(), members);
        assert!(host.iter().filter(|u| !matches!(u.name, "zigbee" | "zigbee-light" | "zigbee-examples" | "zigbee-sensors")).all(|u| u.runs.len() == 1 && u.runs[0] == ["-p", u.name] && u.env.is_empty()));
        let examples = host.iter().find(|u| u.name == "zigbee-examples").unwrap();
        assert_eq!(examples.runs, [&["-p", "zigbee-examples"][..], &["-p", "zigbee-examples", "--all-features"]], "the plug bare, the battery devices with their features");
        let other: Vec<(&str, &str)> = UNITS.iter().filter(|u| u.manifest != HOST).map(|u| (u.name, u.manifest)).collect();
        assert_eq!(other, [("bulb-tc32", TC32), ("sensor", TC32), ("emulator", "emulator/rs/Cargo.toml"), ("webemu", "emulator/rs/web/Cargo.toml")]);
        assert!(UNITS.iter().all(|u| root.join(u.manifest).is_file() && !u.runs.is_empty()));
        assert!(NOT_YET.is_empty(), "every crate is checked");
    }

    #[test]
    fn the_stack_and_the_lamp_are_checked_bare_with_every_feature_and_with_each_profile() {
        for name in ["zigbee", "zigbee-light"] {
            let mut want: Vec<Vec<String>> = vec![vec!["-p".into(), name.into()], vec!["-p".into(), name.into(), "--all-features".into()]];
            want.extend(crate::profiles::PROFILES.iter().map(|p| ["-p", name, "--features", &p.zigbee.join(",")].map(String::from).to_vec()));
            let unit = UNITS.iter().find(|u| u.name == name).unwrap();
            let have: Vec<Vec<String>> = unit.runs.iter().map(|r| r.iter().map(|a| a.to_string()).collect()).collect();
            assert_eq!(have, want, "{name}");
            assert!(unit.env.is_empty());
        }
    }

    #[test]
    fn the_firmware_is_checked_with_each_feature_set_its_tests_run_with_in_ci() {
        let ci = std::fs::read_to_string(crate::root().join(".github/workflows/ci.yml")).unwrap();
        let tc32: Vec<&Unit> = UNITS.iter().filter(|u| u.manifest == TC32).collect();
        for run in tc32.iter().flat_map(|u| u.runs) {
            let line = format!("cargo test --manifest-path {TC32} {}", run.join(" "));
            assert!(ci.lines().any(|l| l.trim() == line.trim()), "{line}");
        }
        assert_eq!(tc32.iter().map(|u| u.runs.len()).sum::<usize>(), ci.matches("cargo test --manifest-path crates/bulb-tc32/Cargo.toml").count());
        let sensor = crate::profiles::PROFILES.iter().find(|p| p.name == "sleepy-sensor").unwrap();
        assert_eq!(SENSOR[2], format!("{},zigbee/{}", sensor.firmware.join(","), sensor.zigbee.join(",")));
        assert_eq!(tc32[1].env, [("BULB_BOARD", "LILYGO_T_ZigBee-1.00")], "the sensor image is built for the battery board only");
    }
}
