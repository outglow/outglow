use super::*;
use crate::sh::fake::{describe, env, Fake};

const DEMO: &[Profile] = &[
    Profile { name: "big", zigbee: &["profile-big", "extra"], firmware: &["ble"], tc32: true, limits: &[], image_limits: &[("HEARD", 0)] },
    Profile { name: "small", zigbee: &["profile-small"], firmware: &[], tc32: false, limits: &[("BTT", 9)], image_limits: &[] },
];

const SIZED: &[Checked] = &[("tiny", &["profile-small"], &[("CHILDREN", 0)])];

fn unset() -> String {
    crate::build::tests::unset_limits()
}

fn names(sets: &[Set]) -> Vec<&str> {
    sets.iter().map(|s| s.name.as_str()).collect()
}

fn go(vars: &[(&str, &str)], fail: &[&str], f: impl FnOnce(&mut Ctx) -> Result<String>) -> (Result<String>, Vec<String>) {
    let e = env(vars);
    let mut fake = Fake::new(|c: &Command| (i32::from(fail.iter().any(|f| describe(c).contains(f))), String::new()));
    let mut c = Ctx { root: "/r".into(), sh: &mut fake, env: &e, exe: "/x".into(), toolchain: "/t".into() };
    let r = f(&mut c);
    (r, fake.log)
}

#[test]
fn the_sets_of_the_tests_are_the_profiles_then_none() {
    let sets = test_sets(DEMO);
    assert_eq!(
        sets,
        [
            Set { name: "big".into(), args: vec!["--features".into(), "profile-big,extra".into()], limits: &[] },
            Set { name: "small".into(), args: vec!["--features".into(), "profile-small".into()], limits: &[("BTT", 9)] },
            Set { name: "none".into(), args: vec![], limits: &[] },
        ]
    );
    assert_eq!(names(&test_sets(PROFILES)), ["router-light", "router", "end-device", "sleepy-sensor", "none"]);
    assert_eq!(test_sets(PROFILES)[0].args, ["--features", "profile-router-light"]);
}

#[test]
fn the_sets_of_the_check_add_every_feature_alone_and_all_of_them() {
    let sets = check_sets(DEMO, &["a", "b"], SIZED);
    assert_eq!(names(&sets), ["big", "small", "none", "only a", "only b", "all", "tiny"]);
    assert_eq!(sets[3].args, ["--features", "a"]);
    assert_eq!(sets[5].args, ["--all-features"]);
    assert_eq!((sets[6].args.clone(), sets[6].limits), (vec!["--features".to_string(), "profile-small".into()], &[("CHILDREN", 0)][..]));
    assert_eq!(check_sets(PROFILES, FEATURES, CHECKED_LIMITS).len(), 4 + 1 + 16 + 1 + 1);
    assert_eq!(CHECKED_LIMITS, [("router without children", &["profile-router"][..], &[("CHILDREN", 0)][..])]);
}

#[test]
fn profiles_are_chosen_by_name() {
    assert_eq!(names(&chosen(test_sets(DEMO), &[]).unwrap()), ["big", "small", "none"]);
    assert_eq!(names(&chosen(test_sets(DEMO), &["none".into(), "big".into()]).unwrap()), ["big", "none"]);
    let e = chosen(test_sets(DEMO), &["big".into(), "huge".into()]).unwrap_err().to_string();
    assert_eq!(e, "unknown profile huge; the profiles: big, small, none");
}

#[test]
fn the_table_of_profiles() {
    assert_eq!(
        listing(DEMO),
        "profile  zigbee features    firmware features  image\n\
         big      profile-big,extra  ble                TC32 image\n\
         small    profile-small      -                  -\n"
    );
    assert!(listing(PROFILES).starts_with("profile        zigbee features"));
}

#[test]
fn every_profile_is_tested_in_a_target_directory_of_its_own() {
    let (r, log) = go(&[], &[], |c| test_in(c, &test_sets(DEMO)));
    assert_eq!(
        r.unwrap(),
        "set    cargo arguments                        result\n\
         big    --features profile-big,extra           ok\n\
         small  ZIGBEE_BTT=9 --features profile-small  ok\n\
         none   -                                      ok\n"
    );
    let u = unset();
    let run = |dir: &str, rest: &str| format!("CARGO_TARGET_DIR=/r/target/profiles/{dir} {u}cargo test --manifest-path /r/Cargo.toml -p zigbee -p zigbee-light --no-default-features{rest}");
    let small = run("small", " --features profile-small").replace("-u ZIGBEE_BTT ", "ZIGBEE_BTT=9 ");
    assert_eq!(log, [run("big", " --features profile-big,extra"), small, run("none", "")]);
    let (_, log) = go(&[("CARGO", "/bin/cargo"), ("CARGO_TARGET_DIR", "/t")], &[], |c| test_in(c, &test_sets(&DEMO[..1])));
    assert_eq!(log[0], format!("CARGO_TARGET_DIR=/t/profiles/big {u}/bin/cargo test --manifest-path /r/Cargo.toml -p zigbee -p zigbee-light --no-default-features --features profile-big,extra"));
}

#[test]
fn a_failed_profile_fails_the_run_after_every_other_was_run() {
    let (r, log) = go(&[], &["profile-big", "profiles/none"], |c| test_in(c, &test_sets(DEMO)));
    assert_eq!(r.unwrap_err().to_string(), "test-profiles: big, none failed");
    assert_eq!(log.len(), 3);
    let (r, _) = go(&[], &["profiles/small"], |c| test_in(c, &test_sets(DEMO)));
    assert_eq!(r.unwrap_err().to_string(), "test-profiles: small failed");
}

#[test]
fn the_check_is_for_the_chip_with_the_environment_of_the_build() {
    let (r, log) = go(&[("RUST_LIB_SRC", "/src")], &[], |c| check_in(c, &check_sets(&DEMO[..1], &["a"], SIZED)));
    assert_eq!(
        r.unwrap(),
        "set     cargo arguments                             result\n\
         big     --features profile-big,extra                ok\n\
         none    -                                           ok\n\
         only a  --features a                                ok\n\
         all     --all-features                              ok\n\
         tiny    ZIGBEE_CHILDREN=0 --features profile-small  ok\n"
    );
    let u = unset();
    let check = |rest: &str| {
        format!(
            "CARGO_TARGET_DIR=/r/target/check-profiles RUSTC_BOOTSTRAP=1 {u}__CARGO_TESTS_ONLY_SRC_ROOT=/src cargo check --manifest-path /r/Cargo.toml -p zigbee -p zigbee-light \
             --target thumbv4t-none-eabi --no-default-features{rest} -Zbuild-std=core -Zbuild-std-features=compiler-builtins-mem"
        )
    };
    let tiny = check(" --features profile-small").replace("-u ZIGBEE_CHILDREN ", "ZIGBEE_CHILDREN=0 ");
    assert_eq!(log, [check(" --features profile-big,extra"), check(""), check(" --features a"), check(" --all-features"), tiny]);
    let (r, log) = go(&[("RUST_LIB_SRC", "/src")], &["--features a"], |c| check_in(c, &check_sets(&DEMO[1..], &["a"], &[])));
    assert_eq!(r.unwrap_err().to_string(), "check-profiles: only a failed");
    assert_eq!(log.len(), 4);
}

#[test]
fn a_missing_cargo() {
    let mut real = crate::sh::Real;
    let e = env(&[("CARGO", "/nonexistent/cargo"), ("RUST_LIB_SRC", "/src")]);
    let mut c = Ctx { root: "/r".into(), sh: &mut real, env: &e, exe: "/x".into(), toolchain: "/t".into() };
    assert_eq!(test_in(&mut c, &test_sets(DEMO)).unwrap_err().to_string(), "starting cargo for big");
    assert_eq!(check_in(&mut c, &test_sets(&DEMO[1..])).unwrap_err().to_string(), "starting cargo for small");
    let e = env(&[("RUSTC", "/nonexistent/rustc")]);
    let mut c = Ctx { root: "/r".into(), sh: &mut real, env: &e, exe: "/x".into(), toolchain: "/t".into() };
    assert!(check_in(&mut c, &test_sets(DEMO)).is_err());
}
