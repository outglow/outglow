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
    let m = manifest(&elf, &code(), lilygo(), &["ble", "sense", "trace"], Some("ab12")).unwrap();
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
            "variant": ["ble", "sense", "trace"],
            "symbols": {"ZB_TRACE": 0x84_1200},
        })
    );
}

#[test]
fn without_its_idle_loop_or_commit_the_manifest_says_null() {
    let elf = tc32_elf_with(&code(), &[("FW_OFFSET", 0x6a000, 0)]);
    let m = manifest(&elf, &code(), dimm(), &["ble"], None).unwrap();
    assert_eq!((m["idle"].clone(), m["source_commit"].clone(), m["symbols"].clone()), (Value::Null, Value::Null, json!({})));
    assert_eq!(m["flash_offset"], 0x6a000);
}

#[test]
fn an_elf_linked_elsewhere_than_its_board_or_without_an_offset_is_refused() {
    let elf = tc32_elf_with(&code(), &[("FW_OFFSET", 0x6a000, 0)]);
    let e = manifest(&elf, &code(), lilygo(), &[], None).unwrap_err().to_string();
    assert_eq!(e, "the ELF is linked at 0x6a000, the board LILYGO_T_ZigBee-1.00 at 0x0");
    let e = manifest(&tc32_elf_with(&code(), &[]), &code(), lilygo(), &[], None).unwrap_err().to_string();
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
        let m = manifest(&elf, &bin, known, &["ble", "sense"], None).unwrap();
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
