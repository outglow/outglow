use std::path::{Path, PathBuf};

use super::*;
use crate::build::tests::{code, tc32_elf_with};
use crate::sh::fake::Tmp;

fn lilygo() -> &'static board::Known {
    board::known("LILYGO_T_ZigBee-1.00").unwrap()
}

fn dimm() -> &'static board::Known {
    board::known("ESMLFzm_w6_Dimm-4.63").unwrap()
}

#[test]
fn a_manifest_from_the_elf_of_the_image() {
    let elf = tc32_elf_with(&code(), &[("FW_OFFSET", 0, 0), ("bulb_idle", 0x2345, 0x30), ("ZB_TRACE", 0x84_1200, 0x210)]);
    let m = manifest(&elf, &code(), lilygo(), &["ble", "sense", "trace"], &Source { commit: Some("ab12".into()), dirty: Some(false) }).unwrap();
    assert_eq!(
        m,
        json!({
            "schema": 1,
            "board": "LILYGO_T_ZigBee-1.00",
            "kind": "outglow-dimm",
            "chip": "8258",
            "flash_offset": 0,
            "idle": [0x2344, 0x2374],
            "size": 64,
            "sha256": sha256(&code()),
            "source_commit": "ab12",
            "source_dirty": false,
            "variant": ["ble", "sense", "trace"],
            "symbols": {"ZB_TRACE": 0x84_1200},
        })
    );
}

#[test]
fn without_its_idle_loop_or_commit_the_manifest_says_null() {
    let elf = tc32_elf_with(&code(), &[("FW_OFFSET", 0x6a000, 0)]);
    let m = manifest(&elf, &code(), dimm(), &["ble"], &Source::default()).unwrap();
    assert_eq!((m["idle"].clone(), m["source_commit"].clone(), m["source_dirty"].clone(), m["symbols"].clone()), (Value::Null, Value::Null, Value::Null, json!({})));
    assert_eq!(m["flash_offset"], 0x6a000);
}

#[test]
fn an_elf_linked_elsewhere_than_its_board_or_without_an_offset_is_refused() {
    let elf = tc32_elf_with(&code(), &[("FW_OFFSET", 0x6a000, 0)]);
    let e = manifest(&elf, &code(), lilygo(), &[], &Source::default()).unwrap_err().to_string();
    assert_eq!(e, "the ELF is linked at 0x6a000, the board LILYGO_T_ZigBee-1.00 at 0x0");
    let e = manifest(&tc32_elf_with(&code(), &[]), &code(), lilygo(), &[], &Source::default()).unwrap_err().to_string();
    assert!(e.contains("no FW_OFFSET"), "{e}");
}

#[test]
fn the_manifest_sits_beside_its_image() {
    assert_eq!(path_of(Path::new("/t/bulb-tc32.bin")), Path::new("/t/bulb-tc32.emu.json"));
    assert_eq!(path_of(Path::new("x")), Path::new("x.emu.json"));
}

fn built(dir: &str) -> Option<(Vec<u8>, Vec<u8>, Option<Value>)> {
    let d = crate::root().join("target").join(dir);
    let bin = std::fs::read(d.join("bulb-tc32.bin")).ok()?;
    let elf = std::fs::read(d.join("bulb-tc32.elf")).ok()?;
    let m = std::fs::read_to_string(d.join("bulb-tc32.emu.json")).ok().map(|s| serde_json::from_str(&s).unwrap());
    Some((bin, elf, m))
}

#[test]
fn the_built_images_lie_where_their_boards_say_and_idle_in_bulb_idle() {
    for (dir, known, offset) in [("tc32", dimm(), 0x6a000), ("tc32-lilygo_t_zigbee-1.00", lilygo(), 0)] {
        let Some((bin, elf, written)) = built(dir) else {
            eprintln!("skipped: no image in target/{dir} (cargo xtask build --board {})", known.name);
            continue;
        };
        let m = manifest(&elf, &bin, known, &["ble", "sense"], &Source::default()).unwrap();
        assert_eq!(m["flash_offset"], offset, "{dir}");
        let (at, size) = elf::symbol(&elf, "bulb_idle").unwrap();
        assert!(size > 0, "{dir}");
        assert_eq!(m["idle"], json!([at & !1, (at & !1) + size]), "{dir}");
        if let Some(w) = written {
            for k in ["board", "flash_offset", "idle", "sha256", "size", "symbols"] {
                assert_eq!(w[k], m[k], "{dir}: {k} of bulb-tc32.emu.json");
            }
        }
    }
}

#[test]
fn the_commit_checked_out_in_a_repository_or_a_worktree() {
    let h = "0123456789abcdef0123456789abcdef01234567";
    let t = Tmp::new("emu-git");
    t.put("repo/.git/HEAD", "ref: refs/heads/main\n");
    t.put("repo/.git/refs/heads/main", format!("{h}\n"));
    assert_eq!(source_commit(&t.path("repo")).as_deref(), Some(h));
    t.put("repo/.git/worktrees/w/HEAD", "ref: refs/heads/side\n");
    t.put("repo/.git/worktrees/w/commondir", "../..\n");
    t.put("repo/.git/packed-refs", format!("# pack-refs\n{h} refs/heads/side\n"));
    t.put("wt/.git", format!("gitdir: {}\n", t.path("repo/.git/worktrees/w").display()));
    assert_eq!(source_commit(&t.path("wt")).as_deref(), Some(h));
    t.put("detached/.git/HEAD", format!("{h}\n"));
    assert_eq!(source_commit(&t.path("detached")).as_deref(), Some(h));
    for bad in [&h[1..], "0123456789abcdef0123456789abcdef0123456g"] {
        t.put("odd/.git/HEAD", format!("{bad}\n"));
        assert_eq!(source_commit(&t.path("odd")), None, "{bad}");
    }
    t.put("broken/.git/HEAD", "ref: refs/heads/none\n");
    assert_eq!(source_commit(&t.path("broken")), None);
    assert_eq!(source_commit(&t.path("nothing")), None);
}

#[test]
fn the_source_is_dirty_with_any_change_git_reports_and_unknown_without_git() {
    use crate::sh::fake::Fake;
    let h = "0123456789abcdef0123456789abcdef01234567";
    let t = Tmp::new("emu-dirty");
    t.put(".git/HEAD", format!("{h}\n"));
    let r = t.0.display().to_string();
    for (status, dirty) in [("", Some(false)), ("\n", Some(false)), (" M crates/bulb-tc32/src/main.rs\n", Some(true)), ("?? new.rs\n", Some(true))] {
        let mut fake = Fake::new(|_: &Command| (0, status.into()));
        assert_eq!(Source::of(&mut fake, &t.0), Source { commit: Some(h.into()), dirty }, "{status:?}");
        assert_eq!(fake.log, [format!("git -C {r} status --porcelain")]);
    }
    let mut fake = Fake::new(|_: &Command| (0, " M a\n?? b\n".into()));
    assert_eq!(changes(&mut fake, &t.0).unwrap(), [" M a", "?? b"]);
    let mut fake = Fake::new(|_: &Command| (128, "not a git repository".into()));
    assert_eq!(Source::of(&mut fake, &t.path("nothing")), Source { commit: None, dirty: None });
}

const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";
const OLD: &str = "fedcba9876543210fedcba9876543210fedcba98";

fn clean() -> Source {
    Source { commit: Some(HEAD.into()), dirty: Some(false) }
}

fn put_image(t: &Tmp, dir: &str, board_name: &str, variant: &[&str], body: &[u8], source: &Source) -> Vec<u8> {
    let mut bin = body.to_vec();
    bin.extend_from_slice(format!("outglow-board:{board_name}\0").as_bytes());
    let elf = tc32_elf_with(&code(), &[("FW_OFFSET", board::known(board_name).unwrap().fw_offset, 0), ("bulb_idle", 0x101, 4)]);
    let m = manifest(&elf, &bin, board::known(board_name).unwrap(), variant, source).unwrap();
    t.put(&format!("target/{dir}/bulb-tc32.bin"), &bin);
    t.put(&format!("target/{dir}/bulb-tc32.emu.json"), serde_json::to_string(&m).unwrap());
    bin
}

fn site(t: &Tmp) -> PathBuf {
    t.put("pkg/licenses.json", "{}");
    t.put("pkg/webemu.wasm", crate::web::MAGIC)
}

fn publishing() -> Publish {
    Publish { commit: HEAD.into(), tree_dirty: false, allow_dirty: false, all_images: false, stock: Vec::new() }
}

fn all_built(t: &Tmp, dimm: &Source) {
    put_image(t, "tc32", "ESMLFzm_w6_Dimm-4.63", &["ble", "sense"], b"dimm", dimm);
    put_image(t, "tc32-trace", "ESMLFzm_w6_Dimm-4.63", &["ble", "sense", "trace"], b"dimt", &clean());
    put_image(t, "tc32-lilygo_t_zigbee-1.00", "LILYGO_T_ZigBee-1.00", &["ble", "sense"], b"lily", &clean());
    put_image(t, "tc32-lilygo_t_zigbee-1.00-trace", "LILYGO_T_ZigBee-1.00", &["ble", "sense", "trace"], b"lilt", &clean());
    put_image(t, "tc32-lilygo_t_zigbee-1.00-sensor", "LILYGO_T_ZigBee-1.00", &["sensor"], b"sens", &clean());
    put_image(t, "tc32-eglo_zm_tw-4.60", "EGLO_ZM_TW-4.60", &["ble", "sense"], b"tw", &clean());
    put_image(t, "tc32-eglo_zm_rgb_tw-4.60", "EGLO_ZM_RGB_TW-4.60", &["ble", "sense"], b"rgb", &clean());
}

#[test]
fn the_images_of_the_emulators_list_and_the_module_are_published_for_the_page() {
    let t = Tmp::new("emu-publish");
    put_image(&t, "tc32", "ESMLFzm_w6_Dimm-4.63", &["ble", "sense"], b"dimm", &clean());
    let lily = put_image(&t, "tc32-lilygo_t_zigbee-1.00", "LILYGO_T_ZigBee-1.00", &["ble", "sense"], b"lily", &clean());
    put_image(&t, "tc32-lilygo_t_zigbee-1.00-trace", "LILYGO_T_ZigBee-1.00", &["ble", "sense", "trace"], b"lilt", &clean());
    put_image(&t, "tc32-esmlzm_c9-4.62", "ESMLzm_c9-4.62", &["ble", "sense"], b"other", &Source { commit: Some(OLD.into()), dirty: Some(true) });
    t.put("target/tc32-cargo/x", "");
    let module = site(&t);
    t.put("out/stale", "");
    let report = publish(&t.0, &module, &t.path("out"), &publishing()).unwrap();
    let r = t.0.display().to_string();
    assert!(report.starts_with(&format!(
        "{r}/target/tc32-lilygo_t_zigbee-1.00-sensor: not built (cargo xtask build --board LILYGO_T_ZigBee-1.00 --profile sensor), left out\n\
         {r}/target/tc32-trace: not built (cargo xtask build --board ESMLFzm_w6_Dimm-4.63 --profile bulb-trace), left out\n\
         {r}/target/tc32-eglo_zm_tw-4.60: not built (cargo xtask build --board EGLO_ZM_TW-4.60), left out\n\
         {r}/target/tc32-eglo_zm_rgb_tw-4.60: not built (cargo xtask build --board EGLO_ZM_RGB_TW-4.60), left out\n\
         LILYGO_T_ZigBee-1.00: "
    )), "{report}");
    assert!(report.contains(&format!("\n{r}/out: 3 image(s) of commit 0123456789ab, each with its manifest and our board tag")), "{report}");
    assert!(report.ends_with(&format!("3 image(s) and the module in {r}/out")), "{report}");
    assert!(!t.path("out/stale").exists());
    let index: Value = serde_json::from_str(&std::fs::read_to_string(t.path("out/index.json")).unwrap()).unwrap();
    let module_name = format!("webemu-{}.wasm", &sha256(&crate::web::MAGIC)[..12]);
    assert_eq!(index["module"], module_name.as_str());
    assert_eq!(std::fs::read(t.path("out").join(&module_name)).unwrap(), crate::web::MAGIC);
    assert_eq!(index["schema"], 1);
    assert_eq!(index["default"], "LILYGO_T_ZigBee-1.00");
    assert_eq!((index["source_commit"].as_str(), index["source_dirty"].as_bool()), (Some(HEAD), Some(false)));
    assert_eq!((index["license"].as_str(), index["licenses"].as_str()), (Some("GPL-3.0-or-later"), Some("licenses.json")));
    assert_eq!(std::fs::read_to_string(t.path("out/licenses.json")).unwrap(), "{}");
    let ids: Vec<&str> = index["images"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["LILYGO_T_ZigBee-1.00", "LILYGO_T_ZigBee-1.00-trace", "ESMLFzm_w6_Dimm-4.63"]);
    let l = &index["images"][0];
    assert_eq!(l["trace"], "LILYGO_T_ZigBee-1.00-trace");
    assert_eq!((index["images"][1].get("trace"), index["images"][2].get("trace")), (None, None));
    assert!(report.contains("ESMLFzm_w6_Dimm-4.63: no trace build beside it for the page's firmware log (cargo xtask build --board ESMLFzm_w6_Dimm-4.63 --profile bulb-trace)"), "{report}");
    let name = format!("images/LILYGO_T_ZigBee-1.00-{}", &sha256(&lily)[..12]);
    assert_eq!(l["bin"], format!("{name}.bin"));
    assert_eq!(l["manifest"], format!("{name}.emu.json"));
    assert_eq!(std::fs::read(t.path("out").join(format!("{name}.bin"))).unwrap(), lily);
    assert_eq!((l["sha256"].as_str(), l["source_commit"].as_str()), (Some(sha256(&lily).as_str()), Some(HEAD)));
    let m: Value = serde_json::from_str(&std::fs::read_to_string(t.path("out").join(format!("{name}.emu.json"))).unwrap()).unwrap();
    assert_eq!((m["sha256"].as_str(), m["source_dirty"].as_bool()), (Some(sha256(&lily).as_str()), Some(false)));
    let mut files: Vec<String> = std::fs::read_dir(t.path("out/images")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    files.sort();
    assert_eq!(files.len(), 6, "{files:?}");
    let all = Publish { all_images: true, ..publishing() };
    let e = publish(&t.0, &module, &t.path("out"), &all).unwrap_err().to_string();
    assert!(e.starts_with("not published, 4 image(s) of the emulator's list refused:\n"), "{e}");
    assert!(e.ends_with("tc32-eglo_zm_rgb_tw-4.60: not built (cargo xtask build --board EGLO_ZM_RGB_TW-4.60)"), "{e}");
    assert!(!t.path("out").exists());
    all_built(&t, &clean());
    let report = publish(&t.0, &module, &t.path("out"), &all).unwrap();
    assert!(report.contains("\n7 image(s) and the module in "), "{report}");
    assert!(report.contains("LILYGO_T_ZigBee-1.00-sensor: no trace build, as the trace ring does not fit beside the sensor's statics in the 32 KB a deep sleep keeps"), "{report}");
    let index: Value = serde_json::from_str(&std::fs::read_to_string(t.path("out/index.json")).unwrap()).unwrap();
    let traces: Vec<(&str, &Value)> = index["images"].as_array().unwrap().iter().map(|i| (i["id"].as_str().unwrap(), &i["trace"])).collect();
    assert_eq!(traces[2], ("LILYGO_T_ZigBee-1.00-sensor", &Value::Null));
    assert_eq!(traces[3], ("ESMLFzm_w6_Dimm-4.63", &json!("ESMLFzm_w6_Dimm-4.63-trace")));
    assert_eq!(index["default"], "LILYGO_T_ZigBee-1.00");
}

#[test]
fn a_stale_image_is_refused_with_its_commit_and_how_to_build_it_again() {
    let t = Tmp::new("emu-stale");
    let module = site(&t);
    all_built(&t, &Source { commit: Some(OLD.into()), dirty: Some(false) });
    t.put("out/index.json", "{}");
    let e = publish(&t.0, &module, &t.path("out"), &publishing()).unwrap_err().to_string();
    assert_eq!(
        e,
        format!(
            "not published, 1 image(s) of the emulator's list refused:\n{}/target/tc32/bulb-tc32.bin: built from commit fedcba987654, the checkout is at 0123456789ab: \
             a stale image (did its build fail?); cargo xtask build --board ESMLFzm_w6_Dimm-4.63",
            t.0.display()
        )
    );
    assert!(!t.path("out").exists(), "nothing of an earlier --site stays");
    let allowed = Publish { allow_dirty: true, ..publishing() };
    assert!(publish(&t.0, &module, &t.path("out"), &allowed).unwrap_err().to_string().contains("a stale image"));
    put_image(&t, "tc32", "ESMLFzm_w6_Dimm-4.63", &["ble"], b"dimm", &Source::default());
    let e = publish(&t.0, &module, &t.path("out"), &publishing()).unwrap_err().to_string();
    assert!(e.contains("/target/tc32/bulb-tc32.bin: built from commit unknown, the checkout is at 0123456789ab"), "{e}");
    put_image(&t, "tc32-lilygo_t_zigbee-1.00-trace", "LILYGO_T_ZigBee-1.00", &["ble", "sense", "trace"], b"lilt", &Source { commit: Some(OLD.into()), dirty: None });
    let e = publish(&t.0, &module, &t.path("out"), &publishing()).unwrap_err().to_string();
    assert!(e.starts_with("not published, 2 image(s)"), "{e}");
    assert!(e.contains("cargo xtask build --board LILYGO_T_ZigBee-1.00 --profile bulb-trace\n"), "{e}");
    all_built(&t, &clean());
    put_image(&t, "tc32-trace", "ESMLFzm_w6_Dimm-4.63", &["ble", "sense", "trace"], b"dimt", &Source { commit: Some(OLD.into()), dirty: Some(false) });
    let e = publish(&t.0, &module, &t.path("out"), &publishing()).unwrap_err().to_string();
    assert_eq!(
        e,
        format!(
            "not published, 1 image(s) of the emulator's list refused:\n{}/target/tc32-trace/bulb-tc32.bin: built from commit fedcba987654, the checkout is at 0123456789ab: \
             a stale image (did its build fail?); cargo xtask build --board ESMLFzm_w6_Dimm-4.63 --profile bulb-trace",
            t.0.display()
        )
    );
}

#[test]
fn an_image_of_a_tree_with_changes_is_refused_but_for_a_local_look() {
    let t = Tmp::new("emu-dirty-image");
    let module = site(&t);
    all_built(&t, &Source { commit: Some(HEAD.into()), dirty: Some(true) });
    let e = publish(&t.0, &module, &t.path("out"), &publishing()).unwrap_err().to_string();
    assert!(
        e.ends_with(
            "/target/tc32/bulb-tc32.bin: built from commit 0123456789ab with changes in the tree: cargo xtask build --board ESMLFzm_w6_Dimm-4.63 \
             from a clean tree (or --allow-dirty for a local look only)"
        ),
        "{e}"
    );
    let local = Publish { allow_dirty: true, tree_dirty: true, ..publishing() };
    publish(&t.0, &module, &t.path("out"), &local).unwrap();
    let index: Value = serde_json::from_str(&std::fs::read_to_string(t.path("out/index.json")).unwrap()).unwrap();
    assert_eq!(index["source_dirty"], true);
    all_built(&t, &Source { commit: Some(HEAD.into()), dirty: None });
    let e = publish(&t.0, &module, &t.path("out"), &publishing()).unwrap_err().to_string();
    assert!(e.contains("built from commit 0123456789ab from a tree that git could not tell clean"), "{e}");
}

#[test]
fn an_image_without_our_board_tag_or_not_matching_its_manifest_is_never_published() {
    let t = Tmp::new("emu-refuse");
    let module = site(&t);
    put_image(&t, "tc32", "ESMLFzm_w6_Dimm-4.63", &["ble"], b"dimm", &clean());
    t.put("target/tc32/bulb-tc32.bin", "a stock image, no tag");
    let e = publish(&t.0, &module, &t.path("out"), &publishing()).unwrap_err().to_string();
    assert!(e.contains("does not describe"), "{e}");
    put_image(&t, "tc32", "ESMLFzm_w6_Dimm-4.63", &["ble"], b"dimm", &clean());
    let m: Value = serde_json::from_str(&std::fs::read_to_string(t.path("target/tc32/bulb-tc32.emu.json")).unwrap()).unwrap();
    for (field, other) in [("schema", json!(99)), ("sha256", json!(sha256(b"same size")))] {
        let mut m = m.clone();
        m[field] = other;
        t.put("target/tc32/bulb-tc32.emu.json", m.to_string());
        let e = publish(&t.0, &module, &t.path("out"), &publishing()).unwrap_err().to_string();
        assert!(e.contains("/target/tc32/bulb-tc32.emu.json: does not describe "), "{field}: {e}");
    }
    let elf = tc32_elf_with(&code(), &[("FW_OFFSET", 0x6a000, 0)]);
    let stock = b"KNLT a stock image".to_vec();
    t.put("target/tc32/bulb-tc32.bin", &stock);
    t.put("target/tc32/bulb-tc32.emu.json", serde_json::to_string(&manifest(&elf, &stock, dimm(), &[], &clean()).unwrap()).unwrap());
    let e = publish(&t.0, &module, &t.path("out"), &publishing()).unwrap_err().to_string();
    assert!(e.contains("carries no Outglow board tag of \"ESMLFzm_w6_Dimm-4.63\": only our own images go on the site"), "{e}");
    let mut stranger = b"dimm".to_vec();
    stranger.extend_from_slice(b"outglow-board:Nobody-1.00\0");
    let mut m = manifest(&elf, &stranger, dimm(), &[], &clean()).unwrap();
    m["board"] = json!("Nobody-1.00");
    t.put("target/tc32/bulb-tc32.bin", &stranger);
    t.put("target/tc32/bulb-tc32.emu.json", serde_json::to_string(&m).unwrap());
    let e = publish(&t.0, &module, &t.path("out"), &publishing()).unwrap_err().to_string();
    assert!(e.contains("carries no Outglow board tag of \"Nobody-1.00\": only our own images go on the site"), "{e}");
}

#[test]
fn an_image_without_its_manifest_or_a_manifest_without_its_image_is_not_built() {
    let t = Tmp::new("emu-half");
    let module = site(&t);
    let r = t.0.display().to_string();
    put_image(&t, "tc32-lilygo_t_zigbee-1.00", "LILYGO_T_ZigBee-1.00", &["ble", "sense"], b"lily", &clean());
    put_image(&t, "tc32", "ESMLFzm_w6_Dimm-4.63", &["ble", "sense"], b"dimm", &clean());
    put_image(&t, "tc32-eglo_zm_tw-4.60", "EGLO_ZM_TW-4.60", &["ble", "sense"], b"tw", &clean());
    std::fs::remove_file(t.path("target/tc32/bulb-tc32.emu.json")).unwrap();
    std::fs::remove_file(t.path("target/tc32-eglo_zm_tw-4.60/bulb-tc32.bin")).unwrap();
    let report = publish(&t.0, &module, &t.path("out"), &publishing()).unwrap();
    assert!(report.contains(&format!("{r}/target/tc32: not built (cargo xtask build --board ESMLFzm_w6_Dimm-4.63), left out\n")), "{report}");
    assert!(report.contains(&format!("{r}/target/tc32-eglo_zm_tw-4.60: not built (cargo xtask build --board EGLO_ZM_TW-4.60), left out\n")), "{report}");
    assert!(report.ends_with(&format!("1 image(s) and the module in {r}/out")), "{report}");
}

#[test]
fn the_page_opens_on_the_first_image_of_the_default_board_that_is_no_trace_build() {
    let t = Tmp::new("emu-default");
    let module = site(&t);
    put_image(&t, "tc32-lilygo_t_zigbee-1.00-trace", "LILYGO_T_ZigBee-1.00", &["ble", "sense", "trace"], b"lilt", &clean());
    put_image(&t, "tc32-lilygo_t_zigbee-1.00-sensor", "LILYGO_T_ZigBee-1.00", &["sensor"], b"sens", &clean());
    put_image(&t, "tc32", "ESMLFzm_w6_Dimm-4.63", &["ble", "sense"], b"dimm", &clean());
    publish(&t.0, &module, &t.path("out"), &publishing()).unwrap();
    let index: Value = serde_json::from_str(&std::fs::read_to_string(t.path("out/index.json")).unwrap()).unwrap();
    let ids: Vec<&str> = index["images"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["LILYGO_T_ZigBee-1.00-trace", "LILYGO_T_ZigBee-1.00-sensor", "ESMLFzm_w6_Dimm-4.63"]);
    assert_eq!(index["default"], "LILYGO_T_ZigBee-1.00-sensor");
    std::fs::remove_dir_all(t.path("target/tc32-lilygo_t_zigbee-1.00-sensor")).unwrap();
    publish(&t.0, &module, &t.path("out"), &publishing()).unwrap();
    let index: Value = serde_json::from_str(&std::fs::read_to_string(t.path("out/index.json")).unwrap()).unwrap();
    assert_eq!(index["default"], "LILYGO_T_ZigBee-1.00-trace", "none but a trace build: the first image");
}

#[test]
fn assets_that_fail_the_guard_are_removed() {
    let t = Tmp::new("emu-guard");
    let module = site(&t);
    let lily = put_image(&t, "tc32-lilygo_t_zigbee-1.00", "LILYGO_T_ZigBee-1.00", &["ble", "sense"], b"lily", &clean());
    t.put("stock/firmware/x.bin", &lily);
    let p = Publish { stock: vec![t.path("stock")], ..publishing() };
    let e = format!("{:#}", publish(&t.0, &module, &t.path("out"), &p).unwrap_err());
    assert!(e.starts_with("the assets written fail their check, and are removed: "), "{e}");
    assert!(e.contains(" of the original firmware (SHA-256 "), "{e}");
    assert!(!t.path("out").exists());
}

#[test]
fn an_image_is_named_after_its_board_and_variant() {
    let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(image_id("B-1.00", &v(&["ble", "sense"])), "B-1.00");
    assert_eq!(image_id("B-1.00", &v(&["sense", "trace"])), "B-1.00-noble-trace");
    assert_eq!(image_id("B-1.00", &v(&[])), "B-1.00-noble-nosense");
    assert_eq!(image_id("B-1.00", &v(&["sensor"])), "B-1.00-sensor");
    assert_eq!(image_id("B-1.00", &v(&["sensor", "trace"])), "B-1.00-sensor-trace");
}

#[test]
fn a_module_without_its_list_of_licenses_beside_it_is_not_published() {
    let t = Tmp::new("emu-no-licenses");
    put_image(&t, "tc32-lilygo_t_zigbee-1.00", "LILYGO_T_ZigBee-1.00", &["ble", "sense"], b"lily", &clean());
    let module = t.put("pkg/webemu.wasm", crate::web::MAGIC);
    let e = publish(&t.0, &module, &t.path("out"), &publishing()).unwrap_err().to_string();
    assert!(e.starts_with(&format!("{}: ", t.path("pkg/licenses.json").display())) && e.ends_with(" (cargo xtask web writes it beside the module)"), "{e}");
}
