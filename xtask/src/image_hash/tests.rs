use super::*;
use crate::build::tests::{code, Rig};
use crate::sh::fake::env;

const DIMM: &str = "ESMLFzm_w6_Dimm-4.63";
const TW: &str = "ESMLFzm_w6_TW-4.63";

fn parse(extra: &[&str]) -> Result<Args, clap::Error> {
    use clap::Parser;
    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        a: Args,
    }
    Cli::try_parse_from(std::iter::once(&"image-hash").chain(extra)).map(|c| c.a)
}

fn args(extra: &[&str]) -> Args {
    parse(extra).unwrap()
}

fn images(lines: &[(&str, &str, &str)]) -> Images {
    lines.iter().map(|(b, p, s)| ((b.to_string(), p.to_string()), s.to_string())).collect()
}

fn builds(log: &[String]) -> Vec<&String> {
    log.iter().filter(|l| l.contains(" build --release")).collect()
}

#[test]
fn one_image_is_built_with_the_fixed_version_and_no_key() {
    let mut r = Rig::new("hash-one");
    r.set("TOUCHLINK_MASTER_KEY", "00112233");
    r.set("BULB_FILE_VERSION", "02000001");
    let (res, log) = r.go(|c| run_in(c, &args(&["--board", TW, "--no-ble"])));
    res.unwrap();
    let cargo = builds(&log);
    assert_eq!(cargo.len(), 1);
    assert!(cargo[0].contains(" BULB_BOARD=ESMLFzm_w6_TW-4.63 BULB_FILE_VERSION=01000000 BULB_VERSION=1.0.0 "), "{}", cargo[0]);
    assert!(cargo[0].contains(" -u TOUCHLINK_MASTER_KEY "), "{}", cargo[0]);
    assert!(cargo[0].contains(" --features=sense,zigbee/profile-router-light "), "{}", cargo[0]);
    assert_eq!(log.iter().filter(|l| l.ends_with("rustc -vV")).count(), 1);
    assert_eq!(std::fs::read(r.t.path("target/image-hash/tc32-tw-noble/bulb-tc32.bin")).unwrap(), code());
    assert!(!r.t.path("target/tc32-tw-noble").exists());
    assert!(!r.t.path("xtask/image.lock").exists());
    let (res, log) = r.go(|c| run_in(c, &args(&[])));
    res.unwrap();
    assert!(builds(&log)[0].contains(" BULB_BOARD=ESMLFzm_w6_Dimm-4.63 "));
    assert!(r.t.path("target/image-hash/tc32/bulb-tc32.bin").exists());
}

#[test]
fn update_writes_the_lock_and_check_compares_with_it() {
    let mut r = Rig::new("hash-lock");
    r.t.put("xtask/keep", "");
    let lock = r.t.path("xtask/image.lock");
    let e = r.go(|c| run_in(c, &args(&["--check"]))).0.unwrap_err();
    assert_eq!(e.to_string(), lock.display().to_string());
    let (res, log) = r.go(|c| run_in(c, &args(&["--update"])));
    res.unwrap();
    assert_eq!(log[0], "rustc -vV");
    let cargo = builds(&log);
    assert_eq!(cargo.len(), 3);
    assert!(cargo[0].contains(" BULB_BOARD=ESMLFzm_w6_Dimm-4.63 ") && cargo[0].contains(" --features=ble,sense,zigbee/profile-router-light "), "{}", cargo[0]);
    assert!(cargo[1].contains(" BULB_BOARD=ESMLFzm_w6_TW-4.63 ") && cargo[1].contains(" --features=ble,sense,zigbee/profile-router-light "), "{}", cargo[1]);
    assert!(cargo[2].contains(" BULB_BOARD=ESMLFzm_w6_Dimm-4.63 ") && cargo[2].contains(" --features=ble,sense,trace,zigbee/profile-router-light "), "{}", cargo[2]);
    assert!(log.iter().any(|l| l.contains("-o ROOT/target/image-hash/tc32-trace/bulb-tc32.elf")));
    let sha = sha256(&code());
    let written = std::fs::read_to_string(&lock).unwrap();
    assert_eq!(written, format!("{HEADER}{DIMM}\tbulb\t{sha}\n{DIMM}\tbulb-trace\t{sha}\n{TW}\tbulb\t{sha}\n"));
    r.go(|c| run_in(c, &args(&["--check"]))).0.unwrap();
    std::fs::write(&lock, written.replace(&format!("{TW}\tbulb\t{sha}"), &format!("{TW}\tbulb\t00"))).unwrap();
    let e = r.go(|c| run_in(c, &args(&["--check"]))).0.unwrap_err().to_string();
    assert!(e.starts_with("the image changed. ") && e.contains("`cargo xtask image-hash --update`"), "{e}");
    r.tools.vv = "rustc 1.90.0\nrelease: 1.90.0\n".into();
    r.go(|c| run_in(c, &args(&["--check"]))).0.unwrap();
    let (res, log) = r.go(|c| run_in(c, &args(&["--update"])));
    let e = res.unwrap_err().to_string();
    assert!(e.starts_with("xtask/image.lock is written only with the pinned rustc (in `nix develop`); this one: release 1.90.0 (pinned 1.99.0), "), "{e}");
    assert_eq!(log, ["rustc -vV"]);
    assert!(std::fs::read_to_string(&lock).unwrap().contains("\t00\n"));
    std::fs::write(&lock, "one\ttwo\n").unwrap();
    let e = r.go(|c| run_in(c, &args(&["--check"]))).0.unwrap_err().to_string();
    assert_eq!(e, "xtask/image.lock line 1: expected board, profile, sha256");
    r.tools.fail = "rustc";
    let (res, log) = r.go(|c| run_in(c, &args(&["--check"])));
    assert_eq!(res.unwrap_err().to_string(), "\"rustc\" failed: broken");
    assert_eq!(log, ["rustc -vV"]);
}

#[test]
fn a_build_that_fails_or_leaves_no_image() {
    let mut r = Rig::new("hash-fail");
    r.tools.fail = "cargo";
    let e = format!("{:#}", r.go(|c| run_in(c, &args(&[]))).0.unwrap_err());
    assert!(e.starts_with("board ESMLFzm_w6_Dimm-4.63 bulb [ble,sense,zigbee/profile-router-light]: "), "{e}");
    let r = Rig::new("hash-gone");
    let e = r.go(|c| hash_of(c, DIMM, &Variant::bulb(), |_, _| Ok(()))).0.unwrap_err();
    assert_eq!(e.to_string(), r.t.path("target/image-hash/tc32/bulb-tc32.bin").display().to_string());
}

#[test]
fn the_verdict_of_a_check() {
    let diff = ["a b: changed".to_string()];
    let other = ["release 1.90.0 (pinned 1.99.0)".to_string()];
    verdict(&[], &[]).unwrap();
    verdict(&[], &other).unwrap();
    verdict(&diff, &other).unwrap();
    assert!(verdict(&diff, &[]).is_err());
}

#[test]
fn the_lock_file() {
    let a = images(&[(DIMM, "bulb", "aa"), (TW, "bulb", "bb")]);
    let text = format_lock(&a);
    assert_eq!(text, format!("{HEADER}{DIMM}\tbulb\taa\n{TW}\tbulb\tbb\n"));
    assert_eq!(parse_lock(&text).unwrap(), a);
    assert_eq!(parse_lock("\n# note\nboard\tprofile\tsha256\n  \nx\tbulb\t01\n").unwrap(), images(&[("x", "bulb", "01")]));
    assert_eq!(parse_lock("# a\nx\tbulb\n").unwrap_err().to_string(), "xtask/image.lock line 2: expected board, profile, sha256");
    assert_eq!(parse_lock("x\tbulb\t01\t02\n").unwrap_err().to_string(), "xtask/image.lock line 1: expected board, profile, sha256");
    assert!(HEADER.lines().take(3).all(|l| l.starts_with("# ")));
    assert_eq!(HEADER.lines().count(), 4);
}

#[test]
fn what_differs_from_the_lock() {
    let locked = images(&[(DIMM, "bulb", "aa"), (TW, "bulb", "bb"), ("old", "bulb", "cc")]);
    let built = images(&[(DIMM, "bulb", "aa"), (TW, "bulb", "b0"), (DIMM, "bulb-trace", "dd")]);
    assert_eq!(
        differences(&locked, &built),
        [
            "ESMLFzm_w6_Dimm-4.63 bulb-trace: sha256 dd, no line in xtask/image.lock",
            "ESMLFzm_w6_TW-4.63 bulb: sha256 b0, xtask/image.lock has bb",
            "old bulb: a line in xtask/image.lock, but no such image is built",
        ]
    );
    assert!(differences(&locked, &locked).is_empty());
}

#[test]
fn the_digest_and_the_directories() {
    assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(out_dir(Path::new("/r"), TW, &Variant::named("bulb-trace").unwrap()), PathBuf::from("/r/target/image-hash/tc32-tw-trace"));
    assert_eq!(out_dir(Path::new("/r"), DIMM, &Variant::bulb()), PathBuf::from("/r/target/image-hash/tc32"));
    assert_eq!(args(&["--no-ble", "--no-sense"]).choice.variant().unwrap().profile, "bulb-noble-nosense");
    assert_eq!(args(&["--profile", "bulb-nosense"]).choice.variant().unwrap().profile, "bulb-nosense");
}

#[test]
fn the_key_is_hidden_from_the_build() {
    let r = Rig::new("hash-key");
    let e = env(&[("TOUCHLINK_MASTER_KEY", "0011"), ("HOME", "/home/u")]);
    let mut fake = crate::sh::fake::Fake::new(|_| (0, String::new()));
    let mut c = Ctx { root: r.t.0.clone(), sh: &mut fake, env: &e, exe: "/bin/xtask".into(), toolchain: "/t".into() };
    let seen = keyless(&mut c, |c| {
        crate::sh::run(c.sh, &mut std::process::Command::new("tool"))?;
        Ok(((c.env)("TOUCHLINK_MASTER_KEY"), (c.env)("HOME"), c.root.clone(), c.exe.clone(), c.toolchain.clone()))
    })
    .unwrap();
    assert_eq!(seen, (None, Some("/home/u".into()), r.t.0.clone(), PathBuf::from("/bin/xtask"), PathBuf::from("/t")));
    assert_eq!(fake.log, ["tool"]);
}

#[test]
fn check_and_update_take_no_board() {
    for bad in [
        &["--check", "--update"][..],
        &["--check", "--board", TW],
        &["--update", "--trace"],
        &["--check", "--no-ble"],
        &["--update", "--no-sense"],
        &["--check", "--profile", "bulb"],
        &["--update", "--profile", "bulb-trace"],
    ] {
        assert_eq!(parse(bad).err().map(|e| e.kind()), Some(clap::error::ErrorKind::ArgumentConflict), "{bad:?}");
    }
    assert!(args(&["--check"]).check && args(&["--update"]).update);
}

#[test]
fn the_committed_lock_names_the_locked_images() {
    let text = std::fs::read_to_string(crate::root().join(LOCK)).unwrap();
    let locked = parse_lock(&text).unwrap();
    let keys: Vec<(String, String)> = LOCKED.iter().map(|(b, p)| (b.to_string(), Variant::named(p).unwrap().profile)).collect();
    assert_eq!(keys, [(DIMM.to_string(), "bulb".to_string()), (TW.into(), "bulb".into()), (DIMM.into(), "bulb-trace".into())]);
    assert_eq!(locked.keys().cloned().collect::<std::collections::BTreeSet<_>>(), keys.into_iter().collect());
    assert!(locked.values().all(|s| s.len() == 64 && s.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))));
    assert_eq!(format_lock(&locked), text);
}
