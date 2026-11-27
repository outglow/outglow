use std::path::Path;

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

fn put_image(t: &Tmp, dir: &str, board_name: &str, variant: &[&str], body: &[u8]) {
    let mut bin = body.to_vec();
    bin.extend_from_slice(format!("outglow-board:{board_name}\0").as_bytes());
    let elf = tc32_elf_with(&code(), &[("FW_OFFSET", board::known(board_name).unwrap().fw_offset, 0), ("bulb_idle", 0x101, 4)]);
    let m = manifest(&elf, &bin, board::known(board_name).unwrap(), variant, &Source::default()).unwrap();
    t.put(&format!("target/{dir}/bulb-tc32.bin"), &bin);
    t.put(&format!("target/{dir}/bulb-tc32.emu.json"), serde_json::to_string(&m).unwrap());
}

#[test]
fn our_images_and_the_module_are_published_for_the_page() {
    let t = Tmp::new("emu-publish");
    put_image(&t, "tc32", "ESMLFzm_w6_Dimm-4.63", &["ble", "sense"], b"dimm");
    put_image(&t, "tc32-lilygo_t_zigbee-1.00", "LILYGO_T_ZigBee-1.00", &["ble", "sense"], b"lily");
    put_image(&t, "tc32-lilygo_t_zigbee-1.00-trace", "LILYGO_T_ZigBee-1.00", &["ble", "sense", "trace"], b"lilt");
    put_image(&t, "tc32-copy", "ESMLFzm_w6_Dimm-4.63", &["ble", "sense"], b"dimm2");
    t.put("target/tc32-cargo/x", "");
    t.put("target/no-manifest/bulb-tc32.bin", "x");
    let module = t.put("pkg/webemu.wasm", "\0asm");
    t.put("pkg/licenses.json", "{}");
    let h = "0123456789abcdef0123456789abcdef01234567";
    t.put(".git/HEAD", format!("{h}\n"));
    t.put("out/stale", "");
    let report = publish(&t.0, &module, &t.path("out")).unwrap();
    assert!(report.ends_with(&format!("3 image(s) and the module in {}", t.path("out").display())), "{report}");
    assert!(report.contains("tc32-copy: skipped, ESMLFzm_w6_Dimm-4.63 is already published"), "{report}");
    assert!(!t.path("out/stale").exists());
    assert_eq!(std::fs::read(t.path("out/webemu.wasm")).unwrap(), b"\0asm");
    let index: Value = serde_json::from_str(&std::fs::read_to_string(t.path("out/index.json")).unwrap()).unwrap();
    assert_eq!(index["schema"], 1);
    assert_eq!(index["default"], "LILYGO_T_ZigBee-1.00");
    assert_eq!((index["source_commit"].as_str(), index["license"].as_str(), index["licenses"].as_str()), (Some(h), Some("GPL-3.0-or-later"), Some("licenses.json")));
    assert_eq!(std::fs::read_to_string(t.path("out/licenses.json")).unwrap(), "{}");
    let ids: Vec<&str> = index["images"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["ESMLFzm_w6_Dimm-4.63", "LILYGO_T_ZigBee-1.00", "LILYGO_T_ZigBee-1.00-trace"]);
    let lily = &index["images"][1];
    assert_eq!(lily["trace"], "LILYGO_T_ZigBee-1.00-trace");
    assert_eq!((index["images"][0].get("trace"), index["images"][2].get("trace")), (None, None));
    assert!(report.contains("ESMLFzm_w6_Dimm-4.63: no trace build beside it for the page's firmware log (cargo xtask build --board ESMLFzm_w6_Dimm-4.63 --profile bulb-trace)"), "{report}");
    assert_eq!(lily["bin"], "images/LILYGO_T_ZigBee-1.00.bin");
    assert_eq!(lily["manifest"], "images/LILYGO_T_ZigBee-1.00.emu.json");
    let bin = std::fs::read(t.path("out/images/LILYGO_T_ZigBee-1.00.bin")).unwrap();
    assert!(bin.starts_with(b"lily"));
    assert_eq!(lily["sha256"], sha256(&bin));
    assert_eq!(lily["source_commit"], Value::Null);
    let m: Value = serde_json::from_str(&std::fs::read_to_string(t.path("out/images/LILYGO_T_ZigBee-1.00.emu.json")).unwrap()).unwrap();
    assert_eq!(m["sha256"], sha256(&bin));
}

#[test]
fn an_image_without_our_board_tag_or_not_matching_its_manifest_is_never_published() {
    let t = Tmp::new("emu-refuse");
    let module = t.put("pkg/webemu.wasm", "\0asm");
    t.put("pkg/licenses.json", "{}");
    put_image(&t, "tc32", "ESMLFzm_w6_Dimm-4.63", &["ble"], b"dimm");
    t.put("target/tc32/bulb-tc32.bin", "a stock image, no tag");
    let e = publish(&t.0, &module, &t.path("out")).unwrap_err().to_string();
    assert!(e.contains("does not describe"), "{e}");
    let elf = tc32_elf_with(&code(), &[("FW_OFFSET", 0x6a000, 0)]);
    let stock = b"KNLT a stock image".to_vec();
    t.put("target/tc32/bulb-tc32.bin", &stock);
    t.put("target/tc32/bulb-tc32.emu.json", serde_json::to_string(&manifest(&elf, &stock, dimm(), &[], &Source::default()).unwrap()).unwrap());
    let e = publish(&t.0, &module, &t.path("out")).unwrap_err().to_string();
    assert!(e.contains("carries no Outglow board tag of \"ESMLFzm_w6_Dimm-4.63\": only our own images go on the site"), "{e}");
}

#[test]
fn an_image_is_named_after_its_board_and_variant() {
    let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(image_id("B-1.00", &v(&["ble", "sense"])), "B-1.00");
    assert_eq!(image_id("B-1.00", &v(&["sense", "trace"])), "B-1.00-noble-trace");
    assert_eq!(image_id("B-1.00", &v(&[])), "B-1.00-noble-nosense");
}
