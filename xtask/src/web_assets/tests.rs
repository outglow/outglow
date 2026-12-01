use serde_json::json;

use super::*;
use crate::build::tests::{code, tc32_elf_with};
use crate::emu::Source;
use crate::sh::fake::Tmp;

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const OTHER: &str = "fedcba9876543210fedcba9876543210fedcba98";

fn ours(board_name: &str, body: &[u8]) -> Vec<u8> {
    let mut bin = body.to_vec();
    bin.extend_from_slice(format!("outglow-board:{board_name}\0").as_bytes());
    bin
}

fn add(t: &Tmp, id: &str, board_name: &str, bin: &[u8], source: &Source) -> Value {
    let known = board::known(board_name).unwrap();
    let elf = tc32_elf_with(&code(), &[("FW_OFFSET", known.fw_offset, 0), ("bulb_idle", 0x101, 4)]);
    let m = emu::manifest(&elf, bin, known, &["ble", "sense"], source).unwrap();
    let (b, mp) = (format!("images/{id}-1234.bin"), format!("images/{id}-1234.emu.json"));
    t.put(&format!("a/{b}"), bin);
    t.put(&format!("a/{mp}"), serde_json::to_string_pretty(&m).unwrap());
    json!({ "id": id, "board": board_name, "kind": m["kind"], "variant": m["variant"], "bin": b, "manifest": mp, "size": bin.len(), "sha256": m["sha256"], "source_commit": m["source_commit"] })
}

fn index(t: &Tmp, images: &[Value], commit: &str) {
    let i = json!({ "schema": 1, "module": "webemu-abcd.wasm", "licenses": "licenses.json", "license": "GPL-3.0-or-later", "source_commit": commit, "source_dirty": false, "default": null, "images": images });
    t.put("a/index.json", serde_json::to_string_pretty(&i).unwrap());
}

fn good(name: &str) -> Tmp {
    let t = Tmp::new(name);
    t.put("a/webemu-abcd.wasm", crate::web::MAGIC);
    t.put("a/licenses.json", "{\"packages\": []}");
    let clean = Source { commit: Some(COMMIT.into()), dirty: Some(false) };
    let lily = add(&t, "LILYGO_T_ZigBee-1.00", "LILYGO_T_ZigBee-1.00", &ours("LILYGO_T_ZigBee-1.00", b"lily"), &clean);
    let dimm = add(&t, "ESMLFzm_w6_Dimm-4.63", "ESMLFzm_w6_Dimm-4.63", &ours("ESMLFzm_w6_Dimm-4.63", b"dimm"), &clean);
    index(&t, &[lily, dimm], COMMIT);
    t
}

fn known_hashes() -> Vec<Forbidden> {
    forbidden(Path::new("/nonexistent"), &[]).unwrap()
}

fn err(t: &Tmp, commit: &str, allow_dirty: bool, f: &[Forbidden]) -> String {
    check(&t.path("a"), commit, allow_dirty, f).unwrap_err().to_string()
}

#[test]
fn a_set_of_our_images_of_this_commit_passes() {
    let t = good("assets-good");
    let r = check(&t.path("a"), COMMIT, false, &known_hashes()).unwrap();
    assert_eq!(
        r,
        format!(
            "{}: 2 image(s) of commit 0123456789ab, each with its manifest and our board tag, the module and licenses.json; none of 5 original images, nothing under or pointing to original/",
            t.path("a").display()
        )
    );
}

#[test]
fn the_known_original_images_are_refused_under_any_name() {
    assert!(ORIGINAL.iter().any(|(h, w)| *h == "6355f9a8a30b1a652a86c950369285e5b2b614407dbe75adf01a254415a10ca6" && w.contains("sampleGW_8258_20220302.bin")));
    assert!(ORIGINAL.iter().all(|(h, _)| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())));
    let t = good("assets-stock");
    let stock = b"KNLT an original image".to_vec();
    let f = vec![Forbidden { sha256: emu::sha256(&stock), what: "the factory image of a test".into() }];
    t.put("a/images/LILYGO_T_ZigBee-1.00-1234.bin", &stock);
    let e = err(&t, COMMIT, false, &f);
    assert!(e.contains("\nimages/LILYGO_T_ZigBee-1.00-1234.bin: the factory image of a test (SHA-256 "), "{e}");
    assert!(e.contains("\nimages/LILYGO_T_ZigBee-1.00-1234.bin: carries no Outglow board tag of \"LILYGO_T_ZigBee-1.00\""), "{e}");
    let t = good("assets-stock-tagged");
    let tagged = ours("ESMLFzm_w6_Dimm-4.63", b"an original image with our tag");
    let clean = Source { commit: Some(COMMIT.into()), dirty: Some(false) };
    let disguised = add(&t, "x", "ESMLFzm_w6_Dimm-4.63", &tagged, &clean);
    index(&t, &[disguised], COMMIT);
    let f = vec![Forbidden { sha256: emu::sha256(&tagged), what: "the original firmware of a test".into() }];
    let e = err(&t, COMMIT, false, &f);
    assert!(e.contains("\nimages/x-1234.bin: the original firmware of a test (SHA-256 "), "{e}");
}

#[test]
fn the_lilygo_factory_image_when_at_hand_is_refused_under_any_name() {
    let Some(p) = std::env::var_os("OUTGLOW_SAMPLEGW").map(PathBuf::from).filter(|p| p.is_file()) else {
        eprintln!("skipped: OUTGLOW_SAMPLEGW names no copy of sampleGW_8258_20220302.bin");
        return;
    };
    let t = good("assets-samplegw");
    t.put("a/images/ESMLFzm_w6_Dimm-4.63-1234.bin", std::fs::read(p).unwrap());
    let e = err(&t, COMMIT, false, &known_hashes());
    assert!(e.contains("\nimages/ESMLFzm_w6_Dimm-4.63-1234.bin: the LILYGO T-ZigBee's factory image sampleGW_8258_20220302.bin (SHA-256 6355f9a8a30b…)"), "{e}");
}

#[test]
fn the_original_images_of_the_comparison_and_of_a_stock_directory_are_refused() {
    let t = good("assets-sources");
    let dimm = std::fs::read(t.path("a/images/ESMLFzm_w6_Dimm-4.63-1234.bin")).unwrap();
    t.put(
        "root/site/public/compare.json",
        json!({ "targets": [{ "board": "ESMLFzm_w6_Dimm-4.63", "stock": { "firmware_version": "3.0.2_1610", "sha256": emu::sha256(&dimm) } }, { "board": "x" }] }).to_string(),
    );
    let f = forbidden(&t.path("root"), &[]).unwrap();
    assert_eq!(f.len(), ORIGINAL.len() + 1);
    t.put("root/site/public/compare.json", json!({ "targets": [{ "board": "ESMLFzm_w6_Dimm-4.63", "stock": { "sha256": ORIGINAL[3].0 } }] }).to_string());
    assert_eq!(forbidden(&t.path("root"), &[]).unwrap(), known_hashes(), "an image known twice is counted once, by its first name");
    t.put(
        "root/site/public/compare.json",
        json!({ "targets": [{ "board": "ESMLFzm_w6_Dimm-4.63", "stock": { "firmware_version": "3.0.2_1610", "sha256": emu::sha256(&dimm) } }] }).to_string(),
    );
    let e = err(&t, COMMIT, false, &f);
    assert!(e.contains("\nimages/ESMLFzm_w6_Dimm-4.63-1234.bin: the original firmware 3.0.2_1610 of ESMLFzm_w6_Dimm-4.63 (site/public/compare.json) (SHA-256 "), "{e}");
    let lily = std::fs::read(t.path("a/images/LILYGO_T_ZigBee-1.00-1234.bin")).unwrap();
    t.put("stock/manifest.json", "{}");
    t.put("stock/firmware/LILYGO.bin", &lily);
    let f = forbidden(Path::new("/nonexistent"), &[t.path("stock")]).unwrap();
    assert_eq!(f.len(), ORIGINAL.len() + 2);
    let e = err(&t, COMMIT, false, &f);
    assert!(e.contains(&format!("\nimages/LILYGO_T_ZigBee-1.00-1234.bin: {} of the original firmware (SHA-256 ", t.path("stock/firmware/LILYGO.bin").display())), "{e}");
    let e = forbidden(Path::new("/nonexistent"), &[t.path("none")]).unwrap_err().to_string();
    assert!(e.ends_with("none: the original firmware to keep out"), "{e}");
    t.put("root/site/public/compare.json", "not json");
    assert!(forbidden(&t.path("root"), &[]).is_err());
}

#[test]
fn nothing_under_original_or_pointing_to_it() {
    let t = good("assets-original");
    t.put("a/original/manifest.json", "{}");
    t.put("a/images/Original/x.bin", "x");
    let e = err(&t, COMMIT, false, &known_hashes());
    assert!(e.contains("\noriginal/manifest.json: under original/, the original firmware's place of the flasher\n"), "{e}");
    assert!(e.contains("\noriginal/manifest.json: not listed in index.json; only what it lists is published"), "{e}");
    assert!(e.contains("\nimages/Original/x.bin: under original/"), "{e}");
    let t = good("assets-points");
    t.put("a/licenses.json", "{\"see\": \"../original/firmware/x.bin\"}");
    let e = err(&t, COMMIT, false, &known_hashes());
    assert_eq!(e, format!("{}: 1 problem(s) in the emulator's assets\nlicenses.json: points to original/", t.path("a").display()));
    let t = good("assets-link");
    std::os::unix::fs::symlink("/etc/hostname", t.path("a/images/link.bin")).unwrap();
    let e = err(&t, COMMIT, false, &known_hashes());
    assert!(e.contains("\nimages/link.bin: a link, the assets are files\n"), "{e}");
}

#[test]
fn an_image_without_a_manifest_or_not_listed_is_refused() {
    let t = good("assets-unlisted");
    t.put("a/images/extra.bin", ours("ESMLFzm_w6_Dimm-4.63", b"extra"));
    let e = err(&t, COMMIT, false, &known_hashes());
    assert_eq!(e, format!("{}: 1 problem(s) in the emulator's assets\nimages/extra.bin: not listed in index.json; only what it lists is published", t.path("a").display()));
    let t = good("assets-no-manifest");
    std::fs::remove_file(t.path("a/images/ESMLFzm_w6_Dimm-4.63-1234.emu.json")).unwrap();
    let e = err(&t, COMMIT, false, &known_hashes());
    assert!(e.contains("\nimages/ESMLFzm_w6_Dimm-4.63-1234.bin: no manifest images/ESMLFzm_w6_Dimm-4.63-1234.emu.json ("), "{e}");
    let t = good("assets-other-bin");
    t.put("a/images/ESMLFzm_w6_Dimm-4.63-1234.bin", ours("ESMLFzm_w6_Dimm-4.63", b"older"));
    let e = err(&t, COMMIT, false, &known_hashes());
    assert!(e.contains("\nimages/ESMLFzm_w6_Dimm-4.63-1234.bin: images/ESMLFzm_w6_Dimm-4.63-1234.emu.json does not describe it"), "{e}");
    for (field, other) in [("schema", json!(99)), ("sha256", json!(emu::sha256(b"same size")))] {
        let t = good(&format!("assets-other-{field}"));
        let mut m: Value = serde_json::from_str(&std::fs::read_to_string(t.path("a/images/ESMLFzm_w6_Dimm-4.63-1234.emu.json")).unwrap()).unwrap();
        m[field] = other;
        t.put("a/images/ESMLFzm_w6_Dimm-4.63-1234.emu.json", m.to_string());
        let e = err(&t, COMMIT, false, &known_hashes());
        assert!(e.contains("\nimages/ESMLFzm_w6_Dimm-4.63-1234.bin: images/ESMLFzm_w6_Dimm-4.63-1234.emu.json does not describe it"), "{field}: {e}");
    }
    let t = good("assets-missing");
    std::fs::remove_file(t.path("a/images/ESMLFzm_w6_Dimm-4.63-1234.bin")).unwrap();
    std::fs::remove_file(t.path("a/webemu-abcd.wasm")).unwrap();
    let e = err(&t, COMMIT, false, &known_hashes());
    assert!(e.contains("\nindex.json: the module (module) is not a file of this directory\n"), "{e}");
    assert!(e.contains("\nimages/ESMLFzm_w6_Dimm-4.63-1234.bin: No such file"), "{e}");
    let t = good("assets-escape");
    let mut i: Value = serde_json::from_str(&std::fs::read_to_string(t.path("a/index.json")).unwrap()).unwrap();
    i["images"][0]["bin"] = json!("../outside.bin");
    i["module"] = json!("/abs.wasm");
    t.put("a/index.json", i.to_string());
    let e = err(&t, COMMIT, false, &known_hashes());
    assert!(e.contains("\nindex.json: the image LILYGO_T_ZigBee-1.00 names no bin and manifest of this directory"), "{e}");
    assert!(e.contains("\nindex.json: the module (module) is not a file of this directory"), "{e}");
    let t = good("assets-not-wasm");
    t.put("a/webemu-abcd.wasm", "PK");
    assert!(err(&t, COMMIT, false, &known_hashes()).ends_with("\nwebemu-abcd.wasm: not a WebAssembly module"));
    let t = Tmp::new("assets-no-index");
    t.put("a/x", "");
    assert!(err(&t, COMMIT, false, &known_hashes()).contains(": no index.json ("));
}

#[test]
fn a_stale_image_or_one_of_a_tree_with_changes_is_refused() {
    let t = good("assets-stale");
    let e = err(&t, OTHER, false, &known_hashes());
    assert!(e.contains("\nindex.json: of commit 0123456789ab, not of fedcba987654\n"), "{e}");
    assert!(e.contains("\nimages/LILYGO_T_ZigBee-1.00-1234.bin: built from commit 0123456789ab, not from fedcba987654 (a stale image: build it again)"), "{e}");
    let clean = Source { commit: Some(COMMIT.into()), dirty: Some(false) };
    let old = Source { commit: Some(OTHER.into()), dirty: Some(false) };
    let lily = add(&t, "LILYGO_T_ZigBee-1.00", "LILYGO_T_ZigBee-1.00", &ours("LILYGO_T_ZigBee-1.00", b"lily"), &clean);
    let dimm = add(&t, "ESMLFzm_w6_Dimm-4.63", "ESMLFzm_w6_Dimm-4.63", &ours("ESMLFzm_w6_Dimm-4.63", b"old dimm"), &old);
    index(&t, &[lily.clone(), dimm], COMMIT);
    let e = err(&t, COMMIT, false, &known_hashes());
    assert_eq!(
        e,
        format!(
            "{}: 1 problem(s) in the emulator's assets\nimages/ESMLFzm_w6_Dimm-4.63-1234.bin: built from commit fedcba987654, not from 0123456789ab (a stale image: build it again)",
            t.path("a").display()
        )
    );
    assert!(err(&t, COMMIT, true, &known_hashes()).contains("a stale image"));
    let dirty = Source { commit: Some(COMMIT.into()), dirty: Some(true) };
    let dimm = add(&t, "ESMLFzm_w6_Dimm-4.63", "ESMLFzm_w6_Dimm-4.63", &ours("ESMLFzm_w6_Dimm-4.63", b"dirty dimm"), &dirty);
    index(&t, &[lily.clone(), dimm], COMMIT);
    let e = err(&t, COMMIT, false, &known_hashes());
    assert!(e.ends_with("\nimages/ESMLFzm_w6_Dimm-4.63-1234.bin: built from commit 0123456789ab with changes in the tree (--allow-dirty for a local look only)"), "{e}");
    check(&t.path("a"), COMMIT, true, &known_hashes()).unwrap();
    let unknown = Source { commit: Some(COMMIT.into()), dirty: None };
    let dimm = add(&t, "ESMLFzm_w6_Dimm-4.63", "ESMLFzm_w6_Dimm-4.63", &ours("ESMLFzm_w6_Dimm-4.63", b"dimm"), &unknown);
    index(&t, &[lily.clone(), dimm], COMMIT);
    assert!(err(&t, COMMIT, false, &known_hashes()).ends_with("its manifest does not say whether the tree had changes (source_dirty): build it again"));
    let none = Source { commit: None, dirty: Some(false) };
    let dimm = add(&t, "ESMLFzm_w6_Dimm-4.63", "ESMLFzm_w6_Dimm-4.63", &ours("ESMLFzm_w6_Dimm-4.63", b"dimm"), &none);
    index(&t, &[lily.clone(), dimm], COMMIT);
    assert!(err(&t, COMMIT, false, &known_hashes()).ends_with("its manifest names no commit, it must be 0123456789ab"));
    let mut i: Value = serde_json::from_str(&std::fs::read_to_string(t.path("a/index.json")).unwrap()).unwrap();
    i["images"] = json!([lily]);
    i["source_dirty"] = json!(true);
    std::fs::remove_file(t.path("a/images/ESMLFzm_w6_Dimm-4.63-1234.bin")).unwrap();
    std::fs::remove_file(t.path("a/images/ESMLFzm_w6_Dimm-4.63-1234.emu.json")).unwrap();
    t.put("a/index.json", i.to_string());
    assert!(err(&t, COMMIT, false, &known_hashes()).ends_with("\nindex.json: of commit 0123456789ab with changes in the tree (--allow-dirty for a local look only)"));
    check(&t.path("a"), COMMIT, true, &known_hashes()).unwrap();
    for field in ["sha256", "board", "source_commit"] {
        let mut other = i.clone();
        other["images"][0][field] = json!("00");
        t.put("a/index.json", other.to_string());
        let e = err(&t, COMMIT, true, &known_hashes());
        assert!(e.ends_with("index.json says another sha256, board or source_commit than images/LILYGO_T_ZigBee-1.00-1234.emu.json"), "{field}: {e}");
    }
}

#[test]
fn a_trace_link_names_a_listed_trace_build_of_the_same_board() {
    let t = good("assets-trace");
    let clean = Source { commit: Some(COMMIT.into()), dirty: Some(false) };
    let known = board::known("LILYGO_T_ZigBee-1.00").unwrap();
    let elf = tc32_elf_with(&code(), &[("FW_OFFSET", known.fw_offset, 0), ("bulb_idle", 0x101, 4), ("ZB_TRACE", 0x84_1200, 0x2008)]);
    let bin = ours("LILYGO_T_ZigBee-1.00", b"lilt");
    let m = emu::manifest(&elf, &bin, known, &["ble", "sense", "trace"], &clean).unwrap();
    t.put("a/images/LILYGO_T_ZigBee-1.00-trace-1234.bin", &bin);
    t.put("a/images/LILYGO_T_ZigBee-1.00-trace-1234.emu.json", m.to_string());
    let trace = json!({ "id": "LILYGO_T_ZigBee-1.00-trace", "board": "LILYGO_T_ZigBee-1.00", "variant": m["variant"], "bin": "images/LILYGO_T_ZigBee-1.00-trace-1234.bin", "manifest": "images/LILYGO_T_ZigBee-1.00-trace-1234.emu.json", "sha256": m["sha256"], "source_commit": COMMIT });
    let mut i: Value = serde_json::from_str(&std::fs::read_to_string(t.path("a/index.json")).unwrap()).unwrap();
    i["images"].as_array_mut().unwrap().push(trace);
    i["images"][0]["trace"] = json!("LILYGO_T_ZigBee-1.00-trace");
    i["images"][1]["trace"] = Value::Null;
    t.put("a/index.json", i.to_string());
    assert!(check(&t.path("a"), COMMIT, false, &known_hashes()).unwrap().contains(": 3 image(s) of commit"));
    i["images"][1]["trace"] = json!("LILYGO_T_ZigBee-1.00-trace");
    i["images"][0]["trace"] = json!("ESMLFzm_w6_Dimm-4.63");
    t.put("a/index.json", i.to_string());
    let e = err(&t, COMMIT, false, &known_hashes());
    assert!(e.contains("\nindex.json: the image LILYGO_T_ZigBee-1.00 names \"ESMLFzm_w6_Dimm-4.63\" as its trace build, which is no trace build of its board listed here"), "{e}");
    assert!(e.contains("\nindex.json: the image ESMLFzm_w6_Dimm-4.63 names \"LILYGO_T_ZigBee-1.00-trace\" as its trace build"), "{e}");
    i["images"][1]["trace"] = Value::Null;
    i["images"][0]["trace"] = json!("LILYGO_T_ZigBee-1.00");
    t.put("a/index.json", i.to_string());
    let e = err(&t, COMMIT, false, &known_hashes());
    assert!(e.ends_with("\nindex.json: the image LILYGO_T_ZigBee-1.00 names \"LILYGO_T_ZigBee-1.00\" as its trace build, which is no trace build of its board listed here"), "{e}");
}

#[test]
fn an_index_of_another_schema_is_refused() {
    let t = good("assets-schema");
    let mut i: Value = serde_json::from_str(&std::fs::read_to_string(t.path("a/index.json")).unwrap()).unwrap();
    i["schema"] = json!(2);
    t.put("a/index.json", i.to_string());
    assert!(err(&t, COMMIT, false, &known_hashes()).ends_with(&format!("\nindex.json: schema 2, not {}", emu::INDEX_SCHEMA)));
}

fn unreadable(p: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o000)).unwrap();
}

#[test]
fn files_that_cannot_be_read_or_parsed_are_errors_naming_them() {
    let t = good("assets-broken");
    let manifest = t.path("a/images/LILYGO_T_ZigBee-1.00-1234.emu.json");
    let kept = std::fs::read_to_string(&manifest).unwrap();
    t.put("a/images/LILYGO_T_ZigBee-1.00-1234.emu.json", "{");
    let e = err(&t, COMMIT, false, &known_hashes());
    assert!(e.contains("\nimages/LILYGO_T_ZigBee-1.00-1234.emu.json: EOF while parsing"), "{e}");
    t.put("a/images/LILYGO_T_ZigBee-1.00-1234.emu.json", &kept);
    let index = std::fs::read_to_string(t.path("a/index.json")).unwrap();
    t.put("a/index.json", "[");
    let e = err(&t, COMMIT, false, &known_hashes());
    assert!(e.starts_with(&format!("{}: index.json: ", t.path("a").display())), "{e}");
    t.put("a/index.json", &index);
    t.put("a/extra.txt", "x");
    unreadable(&t.path("a/extra.txt"));
    assert_eq!(err(&t, COMMIT, false, &known_hashes()), t.path("a/extra.txt").display().to_string());
    t.put("stock/fw.bin", "x");
    unreadable(&t.path("stock/fw.bin"));
    assert_eq!(forbidden(Path::new("/nonexistent"), &[t.path("stock")]).unwrap_err().to_string(), t.path("stock/fw.bin").display().to_string());
}

#[test]
fn the_task_checks_the_assets_of_the_commit_it_is_given_or_of_the_one_checked_out() {
    let t = good("assets-run");
    let a = |commit: Option<&str>| Args { check: t.path("a"), commit: commit.map(String::from), stock: vec![], allow_dirty: false };
    run(a(Some(COMMIT))).unwrap();
    let other = "fedcba9876543210fedcba9876543210fedcba98";
    t.put("repo/.git/HEAD", format!("{other}\n"));
    let e = run_at(&t.path("repo"), a(None)).unwrap_err().to_string();
    assert!(e.contains("\nindex.json: of commit 0123456789ab, not of fedcba987654\n"), "the commit checked out is not the one of the images: {e}");
    t.put("repo/.git/HEAD", format!("{COMMIT}\n"));
    run_at(&t.path("repo"), a(None)).unwrap();
    let root = t.path("no-checkout");
    std::fs::create_dir_all(&root).unwrap();
    let e = run_at(&root, a(None)).unwrap_err().to_string();
    assert_eq!(e, format!("{}: no commit checked out; say which with --commit", root.display()), "a tree without a .git has no commit to check against");
    run_at(&root, a(Some(COMMIT))).unwrap();
}
