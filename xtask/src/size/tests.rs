use super::*;
use crate::build::tests::Rig;

const MAP: &str = include_str!("map.txt");
const SYMBOLS: &str = "\ntarget/tc32/bulb-tc32.elf:\tfile format elf32-littlearm\n\nSYMBOL TABLE:\n\
                       00000012 l       *ABS*\t00000000 MODE_IRQ\n\
                       0002dcec g       .rodata\t00000000 _bin_size_\n\
                       0006d278 g     F .text\t00000008 main\n\
                       0084fc00 g       *ABS*\t00000000 _stack_end_\n\
                       00841600 g       .data\t00000000 _start_data_\n\
                       0084814c g       .bss\t00000000 _end_bss_\n";
const STATICS: &str = "static\tsection\tram\nbulb_tc32::zb::LINK\t.bss\t17104\n";
const DIMM: &str = "ESMLFzm_w6_Dimm-4.63";
const TW: &str = "ESMLFzm_w6_TW-4.63";

fn buckets(rows: &[(&str, [i64; 3])]) -> Buckets {
    rows.iter().map(|(name, cols)| (name.to_string(), Sizes::of(*cols))).collect()
}

fn report(board: &str, rows: &[(&str, [i64; 3])]) -> Report {
    let buckets = buckets(rows);
    Report { board: board.into(), profile: "bulb".into(), totals: total(&buckets), margins: Margins { flash: 100, stack: 200 }, buckets }
}

fn json(r: &Report) -> String {
    serde_json::to_string(r).unwrap()
}

fn args(extra: &[&str]) -> Args {
    use clap::Parser;
    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        a: Args,
    }
    Cli::try_parse_from(std::iter::once(&"size").chain(extra)).unwrap().a
}

#[test]
fn the_excerpt_of_a_real_map() {
    let r = measure(MAP, SYMBOLS, DIMM, "bulb").unwrap();
    assert_eq!(
        r.buckets,
        buckets(&[
            ("ble", [1072, 0, 0]),
            ("bulb_tc32", [1531, 252, 17734]),
            ("core", [62, 0, 0]),
            ("other", [183835, 2876, 9734]),
            ("zb_crypto", [256, 0, 0]),
            ("zigbee::stack", [20, 0, 0]),
            ("zigbee::stack::diag", [120, 0, 0]),
            ("zigbee::stack::gp", [504, 0, 0]),
            ("zigbee::stack::net", [96, 0, 0]),
            ("zigbee::stack::zcl", [132, 0, 0]),
        ])
    );
    assert_eq!(r.totals, Sizes { flash: 187628, ram_code: 3128, ram: 27468 });
    assert_eq!(r.totals.flash, 0x2dcec);
    assert_eq!(r.margins, Margins { flash: 409520 - 187628, stack: 31412 });
    assert_eq!((r.board.as_str(), r.profile.as_str()), (DIMM, "bulb"));
}

#[test]
fn the_lines_of_the_map() {
    let outs = parse(MAP);
    let names: Vec<&str> = outs.iter().map(|o| o.name).collect();
    assert_eq!(names, [".vectors", ".ram_code", ".text", ".rodata", ".data", ".noinit", ".bss", ".ARM.attributes", ".symtab", ".shstrtab", ".strtab"]);
    let text = &outs[2];
    assert_eq!((text.vma, text.lma, text.size, text.inputs.len()), (0x6ac40, 0xc40, 0x28d92, 14));
    assert_eq!(text.inputs[0], In { name: ".text.__aeabi_idivmod", size: 14, symbols: vec![("$t", 0), ("__aeabi_idivmod", 14)] });
    let ram_code = &outs[1].inputs[0];
    assert_eq!((ram_code.name, ram_code.size, ram_code.symbols.len()), (".ram_code", 0xb2c, 9));
    assert_eq!(ram_code.symbols[1], ("irq_handler", 0x400));
    assert_eq!(ram_code.symbols[4], ("bulb_tc32::radio::set_state", 0x8c));
    let rodata: Vec<&str> = outs[3].inputs.iter().map(|i| i.name).collect();
    assert_eq!(rodata[..2], [".rodata..Lalloc_58e252e80e2cf1f8ff089afe55663286", ".rodata.cst8"]);
    assert_eq!(outs[4].inputs.len(), 2);
    assert_eq!(outs[4].inputs[1].symbols.last(), Some(&("bulb_tc32::radio::CHILDREN", 0x40)));
    assert_eq!(outs[9].inputs, []);
    let stray = "      10       20       30     1                 early\n      10       20       30     1         /x.o:(.text.early)\n       a        b        c     4 .text\n       a        b        4     1                 lone\n       a        b        4     1         /y.o:(.text.f)\n       a        b        4     1         . = ALIGN(4)\n not a line\n\n       a        b\n       a        b        c\n       a        b        c     4\n       z        b        c     4 .bad\n       a        z        c     4 .bad\n       a        b        z     4 .bad\n";
    assert_eq!(parse(stray), [Out { name: ".text", vma: 10, lma: 11, size: 12, inputs: vec![In { name: ".text.f", size: 4, symbols: vec![] }] }]);
    assert_eq!(parse("1 2 3 4        7 spaces\n1 2 3 4                15 spaces:(.x)\n"), []);
    assert_eq!(parse("1 2 3 4 .a\n1 2 3 4         f:(.x)\n1 2 3 4                 s"), [Out { name: ".a", vma: 1, lma: 2, size: 3, inputs: vec![In { name: ".x", size: 3, symbols: vec![("s", 3)] }] }]);
    assert_eq!(input_name("a.o:(.text.f)"), Some(".text.f"));
    assert_eq!(input_name("a.o:(.text.f) "), None);
    assert_eq!(input_name(". = ALIGN(4)"), None);
    assert_eq!(input_name("x:(a):(.b)"), Some(".b"));
}

#[test]
fn the_modules_of_a_mangled_name() {
    let some = |v: &[&'static str]| Some(v.to_vec());
    for (name, want) in [
        ("_RNvCskQ6lcSvD5u4_3ble4kind", some(&["ble"])),
        ("_RNvMNtCskQ6lcSvD5u4_3ble2llNtB2_4Link5drift", some(&["ble", "ll"])),
        ("_RNCNvNtCskQ6lcSvD5u4_3ble3pdu12next_channel0B5_", some(&["ble", "pdu"])),
        ("_RNCNvNtCskQ6lcSvD5u4_3ble3pdu12next_channel0", some(&["ble", "pdu"])),
        ("_RINvNvNtCs1SGCbVjsdvo_4core3ptr25swap_nonoverlapping_bytes26swap_nonoverlapping_chunksKj4_ECskQ6lcSvD5u4_3ble", some(&["core", "ptr"])),
        ("_RNvMNtNtCsdKAHTBPaNMK_6zigbee5stack3netINtB4_5StackNtNtCs4BCmEso0s9G_9bulb_tc322zb7Tc32HalE6ext_ofBR_", some(&["zigbee", "stack", "net"])),
        ("_RNvMs0_NtNtCsdKAHTBPaNMK_6zigbee5stack4diagNtB5_4Diag5event", some(&["zigbee", "stack", "diag"])),
        ("_RNvXs_NtCs4BCmEso0s9G_9bulb_tc322zbNtB4_7Tc32HalNtNtCsdKAHTBPaNMK_6zigbee3hal3Hal6now_ms", some(&["bulb_tc32", "zb"])),
        ("_RNvXsZ_NtNtCs1SGCbVjsdvo_4core3cmp5implstNtBb_3Ord5clamp", some(&["core", "cmp", "impls"])),
        ("_RNvYNCNvMs9_NtCsdKAHTBPaNMK_6zigbee5stackINtBa_5StackNtNtCs4BCmEso0s9G_9bulb_tc322zb7Tc32HalE9set_lights0_0INtNtNtCs1SGCbVjsdvo_4core3ops8function6FnOnceTRNtNtCs71V6raCYYoU_9bulb_core7command7CommandEE9call_onceBT_", some(&["zigbee", "stack"])),
        ("_RNvYINtNtCs1SGCbVjsdvo_4core6option6OptionRShENtNtB7_3cmp9PartialEq2neCs4BCmEso0s9G_9bulb_tc32", some(&["core", "option", "Option"])),
        ("_RNvNtCs4UB2q0Y6qxh_9zb_crypto3aes4SBOX", some(&["zb_crypto", "aes"])),
        ("_RNvNtC5crate4__m0d1f", some(&["crate", "_m0d"])),
        ("_RNvNtC5crate1_3f", some(&["crate", "3"])),
        ("_RNvNtC5crateu3abc1f", some(&["crate", "abc"])),
        ("_RNtNvC5crate1f1T", some(&["crate"])),
        ("_RNtNtC1a1b1c", some(&["a", "b", "c"])),
        ("_RC1a", some(&["a"])),
        ("_RNvYhNtC1a1T1f", None),
        ("_RNvB2_1f", None),
        ("_ZN3ble4kind17h0123456789abcdefE", None),
        ("main", None),
        ("_R", None),
        ("_RN", None),
        ("_RNv", None),
        ("_RNvMs0", None),
        ("_RNvC", None),
        ("_RNvCs1SGC", None),
        ("_RNvC9ble", None),
        ("_RNtC3ble9pdu", None),
        ("_RNtC3ble", None),
        ("_RNtC3blex", None),
    ] {
        assert_eq!(v0_modules(name), want, "{name}");
    }
    assert_eq!(ident("3bleX"), Some(("ble", "X")));
    assert_eq!(ident("s_3bleX"), Some(("ble", "X")));
    assert_eq!(ident("0"), Some(("", "")));
    assert_eq!(ident("2ab"), Some(("ab", "")));
    assert_eq!(ident("3ab"), None);
    assert_eq!(ident("ab"), None);
    assert_eq!(ident("s1"), None);
    assert_eq!(ident("2\u{e9}"), Some(("\u{e9}", "")));
    assert_eq!(ident("1\u{e9}"), None);
}

#[test]
fn the_modules_of_a_demangled_name_and_the_buckets() {
    for (name, want) in [
        ("bulb_tc32::radio::set_state", &["bulb_tc32", "radio"][..]),
        ("irq_handler", &[]),
        ("BULB_NET", &[]),
        ("$t", &[]),
        ("", &[]),
        ("<ble::ll::Link>::drift", &["ble", "ll"]),
        ("<<zigbee::stack::Stack<bulb_tc32::zb::Tc32Hal>>::set_light::{closure#2} as core::ops::function::FnOnce<()>>::call_once", &["zigbee", "stack"]),
        ("<u16 as core::cmp::Ord>::clamp::do_panic::runtime (.10)", &[]),
        ("core::ptr::swap_nonoverlapping_bytes::swap_nonoverlapping_chunks::<4>", &["core", "ptr", "swap_nonoverlapping_bytes", "swap_nonoverlapping_chunks"]),
        ("a_1::B", &["a_1"]),
    ] {
        assert_eq!(shown_modules(name), want, "{name}");
    }
    for (modules, want) in [
        (&["zigbee", "stack", "net"][..], "zigbee::stack::net"),
        (&["zigbee", "stack", "zcl", "color"], "zigbee::stack::zcl"),
        (&["zigbee", "stack"], "zigbee::stack"),
        (&["zigbee", "mac"], "zigbee"),
        (&["zigbee"], "zigbee"),
        (&["zigbee_light", "zcl", "color"], "zigbee_light::zcl"),
        (&["zigbee_light"], "zigbee_light"),
        (&["ble", "stack", "net"], "ble"),
        (&["zigbee", "aps", "stack"], "zigbee"),
        (&["core"], "core"),
        (&[], "other"),
    ] {
        assert_eq!(bucket(modules), want, "{modules:?}");
    }
    assert_eq!(mangled(".text.unlikely._RNvC1a1f.10"), Some("_RNvC1a1f"));
    assert_eq!(mangled(".bss..L_MergedGlobals.2"), None);
    assert_eq!(mangled(".text.x_R"), None);
    let pathless = In { name: ".data..L_MergedGlobals", size: 9, symbols: vec![("a::X", 2), ("Y", 3)] };
    assert_eq!(shares(&pathless), [("a".to_string(), 2), ("other".to_string(), 3)]);
    let named = In { name: ".text._RNvC1b1f", size: 9, symbols: vec![("a::f", 9)] };
    assert_eq!(shares(&named), [("b".to_string(), 9)]);
    let unread = In { name: ".text._RNvB2_1f", size: 9, symbols: vec![("a::f", 8)] };
    assert_eq!(shares(&unread), [("a".to_string(), 8)]);
}

#[test]
fn the_sections_are_those_of_the_link_script() {
    let script = std::fs::read_to_string(crate::root().join("crates/bulb-tc32/boot/link.ld")).unwrap();
    let named: Vec<&str> = script.lines().filter_map(|l| l.strip_prefix("    .")).filter_map(|l| l.split([' ', ':']).next()).filter(|name| !name.is_empty()).collect();
    assert_eq!(named, ["vectors", "ram_code", "text", "rodata", "data", "noinit", "bss"]);
    assert_eq!(SECTIONS.map(|(name, _)| &name[1..]).to_vec(), named);
    assert_eq!(SECTIONS.map(|(_, cols)| cols), [
        [true, true, false],
        [true, true, false],
        [true, false, false],
        [true, false, false],
        [true, false, true],
        [false, false, true],
        [false, false, true]
    ]);
    assert_eq!(COLUMNS, [("flash", 64), ("RAM code", 16), ("RAM", 16)]);
}

#[test]
fn the_gaps_between_sections_are_other() {
    let out = |name, vma, lma, size| Out { name, vma, lma, size, inputs: vec![In { name: ".x._RNvC1a1f", size: size - 1, symbols: vec![] }] };
    let outs = [out(".vectors", 0, 0, 16), out(".ram_code", 20, 16, 16), out(".text", 1000, 40, 32), out(".debug", 0, 0, 99), out(".data", 5000, 72, 8), out(".bss", 5010, 80, 8)];
    assert_eq!(account(&outs), buckets(&[("a", [15 + 15 + 31 + 7, 30, 14]), ("other", [4 + 8, 2 + 4, 2 + 2])]));
    assert_eq!(account(&[]), buckets(&[("other", [0, 0, 0])]));
    assert_eq!(total(&buckets(&[("a", [1, 2, 3]), ("b", [10, 20, 30])])), Sizes { flash: 11, ram_code: 22, ram: 33 });
    assert_eq!(Sizes::of([1, 2, 3]).cols(), [1, 2, 3]);
    assert_eq!(Sizes::of([1, 2, 3]), Sizes { flash: 1, ram_code: 2, ram: 3 });
}

#[test]
fn the_symbols_of_the_image() {
    assert_eq!(symbol(SYMBOLS, "_bin_size_"), Some(0x2dcec));
    assert_eq!(symbol(SYMBOLS, "_stack_end_"), Some(0x84fc00));
    assert_eq!(symbol(SYMBOLS, "main"), Some(0x6d278));
    assert_eq!(symbol(SYMBOLS, "_end_"), None);
    assert_eq!(symbol(SYMBOLS, "TABLE:"), None);
    assert_eq!(symbol("zz g _a\n10 g _a\n", "_a"), Some(16));
    assert_eq!(symbol("_a\n", "_a"), None);
    let without = |name: &str| SYMBOLS.replace(name, "_gone_");
    for name in ["_bin_size_", "_start_data_", "_end_bss_", "_stack_end_"] {
        assert_eq!(measure(MAP, &without(name), DIMM, "bulb").unwrap_err().to_string(), format!("no symbol {name} in the image"));
    }
    let e = measure(MAP, &SYMBOLS.replace("0002dcec", "0002dced"), DIMM, "bulb").unwrap_err().to_string();
    assert_eq!(
        e,
        "the sections of the linker map add up to 187628 B of flash and 27468 B of RAM, the image has 187629 B and 27468 B: a section that xtask/src/size.rs does not know?"
    );
    let e = measure(MAP, &SYMBOLS.replace("0084814c", "00848150"), DIMM, "bulb").unwrap_err().to_string();
    assert!(e.contains("and 27468 B of RAM, the image has 187628 B and 27472 B"), "{e}");
}

#[test]
fn the_tables() {
    let r = report("B", &[("a", [10, 0, 4]), ("b", [30, 2, 0]), ("c", [10, 1, 1])]);
    assert_eq!(tsv(&r), "bucket\tflash\tram_code\tram\nb\t30\t2\t0\na\t10\t0\t4\nc\t10\t1\t1\n");
    assert_eq!(
        render(&r),
        format!(
            "### Size of B (bulb), octets\n\n| bucket | flash | RAM code | RAM |\n|---|---:|---:|---:|\n| b | 30 | 2 | 0 |\n| a | 10 | 0 | 4 |\n| c | 10 | 1 | 1 |\n\
             | **total** | 50 | 3 | 5 |\n\n100 B of flash left for an OTA image (409520 B at most), 200 B of RAM for the main stack. {NOTE}\n\n"
        )
    );
    let was = report("B0", &[("a", [26, 0, 4]), ("b", [15, 2, 16]), ("c", [0, 16, 1]), ("gone", [3, 0, 0]), ("old", [16, 0, 0])]);
    assert_eq!(
        delta(&r.buckets, &was.buckets),
        buckets(&[("a", [-16, 0, 0]), ("b", [15, 0, -16]), ("c", [10, -15, 0]), ("gone", [-3, 0, 0]), ("old", [-16, 0, 0])])
    );
    assert_eq!(
        render_delta(&r, &was),
        format!(
            "### B (bulb) against B0 (bulb), octets\n\n| bucket | flash | RAM code | RAM |\n|---|---:|---:|---:|\n| b | +15 | +0 | -16 |\n| a | -16 | +0 | +0 |\n| old | -16 | +0 | +0 |\n\
             | **total** | -10 | -15 | -16 |\n\nBuckets that differ by less than 16 octets are not listed. {NOTE}\n\n"
        )
    );
    assert!(render_delta(&r, &r).contains("|---|---:|---:|---:|\n| **total** | +0 | +0 | +0 |\n"));
}

#[test]
fn the_budget_file() {
    let b: Budget = [((DIMM.to_string(), "bulb".to_string()), buckets(&[("a", [10, 0, 4]), ("b", [30, 2, 0])])), ((TW.to_string(), "bulb".to_string()), buckets(&[("a", [1, 2, 3])]))].into();
    let text = format_budget(&b);
    assert_eq!(text, format!("{BUDGET_HEADER}{DIMM}\tbulb\tb\t30\t2\t0\n{DIMM}\tbulb\ta\t10\t0\t4\n{TW}\tbulb\ta\t1\t2\t3\n"));
    assert_eq!(parse_budget(&text).unwrap(), b);
    assert_eq!(parse_budget("\n# x\n  \nboard\tprofile\tbucket\tflash\tram_code\tram\n").unwrap(), Budget::new());
    assert!(BUDGET_HEADER.lines().take(3).all(|l| l.starts_with("# ")));
    assert_eq!(BUDGET_HEADER.lines().count(), 4);
    for bad in ["x\tbulb\ta\t1\t2", "x\tbulb\ta\t1\t2\t3\t4", "x\tbulb\ta\tz\t2\t3", "x\tbulb\ta\t1\tz\t3", "x\tbulb\ta\t1\t2\tz"] {
        let e = parse_budget(&format!("# first\n{bad}\n")).unwrap_err().to_string();
        assert_eq!(e, "xtask/size.tsv line 2: expected board, profile, bucket, flash, ram_code, ram", "{bad}");
    }
}

#[test]
fn what_is_over_the_budget() {
    let allowed = buckets(&[("net", [1000, 0, 0]), ("zcl", [500, 100, 300]), ("gone", [40, 0, 0])]);
    let within = buckets(&[("net", [1070, 0, 0]), ("zcl", [534, 116, 316])]);
    assert_eq!(over(&within, &allowed), Vec::<String>::new());
    assert_eq!(over(&allowed, &allowed), Vec::<String>::new());
    let flash = buckets(&[("net", [1070, 0, 0]), ("zcl", [535, 100, 300])]);
    assert_eq!(over(&flash, &allowed), ["flash: 1605 B, 65 B more than the 1540 B of xtask/size.tsv (tolerance 64 B); net grew most, by 70 B"]);
    let ram = buckets(&[("net", [1000, 0, 0]), ("zcl", [500, 100, 300]), ("gone", [40, 0, 0]), ("new", [0, 17, 17]), ("new2", [0, 0, 17])]);
    assert_eq!(
        over(&ram, &allowed),
        [
            "RAM code: 117 B, 17 B more than the 100 B of xtask/size.tsv (tolerance 16 B); new grew most, by 17 B",
            "RAM: 334 B, 34 B more than the 300 B of xtask/size.tsv (tolerance 16 B); new2 grew most, by 17 B"
        ]
    );
    verdict(&["a".into()], &["release 1.90.0 (pinned 1.99.0)".into()]).unwrap();
    assert!(verdict(&["a".into()], &[]).unwrap_err().to_string().starts_with("the image is over its budget. "));
}

#[test]
fn the_report_of_a_build_is_shown_compared_and_held_to_the_budget() {
    let mut r = Rig::new("size");
    let now = report(DIMM, &[("net", [1070, 0, 0]), ("zcl", [535, 100, 300])]);
    let e = r.go(|c| run_in(c, &args(&[]))).0.unwrap_err().to_string();
    assert_eq!(e, format!("{}: no size report (`cargo xtask build` writes it)", r.t.path("target/tc32/size.json").display()));
    r.t.put("target/tc32/size.json", json(&now));
    r.t.put("target/tc32/statics.tsv", STATICS);
    let summary = r.t.put("summary.md", "before\n");
    r.set("GITHUB_STEP_SUMMARY", summary.to_str().unwrap());
    let (res, log) = r.go(|c| run_in(c, &args(&[])));
    res.unwrap();
    assert!(log.is_empty());
    assert_eq!(std::fs::read_to_string(&summary).unwrap(), format!("before\n{}", render(&now)));
    let was = report("B0", &[("net", [1000, 0, 0]), ("zcl", [500, 100, 300])]);
    let other = r.t.put("was/size.json", json(&was));
    r.go(|c| run_in(c, &args(&["--against", other.to_str().unwrap()]))).0.unwrap();
    assert_eq!(std::fs::read_to_string(&summary).unwrap(), format!("before\n{}{}", render(&now), render_delta(&now, &was)));
    r.set("GITHUB_STEP_SUMMARY", r.t.path("no/such/dir/summary.md").to_str().unwrap());
    assert!(r.go(|c| run_in(c, &args(&[]))).0.is_err());
    r.unset("GITHUB_STEP_SUMMARY");
    let e = r.go(|c| run_in(c, &args(&["--against", "/nonexistent/size.json"]))).0.unwrap_err().to_string();
    assert_eq!(e, "/nonexistent/size.json: no size report (`cargo xtask build` writes it)");
    let broken = r.t.put("broken/size.json", "{");
    let e = r.go(|c| run_in(c, &args(&["--dir", broken.parent().unwrap().to_str().unwrap()]))).0.unwrap_err().to_string();
    assert_eq!(e, broken.display().to_string());

    r.t.put("xtask/keep", "");
    let file = r.t.path("xtask/size.tsv");
    let e = r.go(|c| run_in(c, &args(&["--budget"]))).0.unwrap_err().to_string();
    assert_eq!(e, file.display().to_string());
    std::fs::write(&file, format!("{TW}\tbulb\ta\t1\t2\t3\n{DIMM}\tbulb\told\t1\t2\t3\n")).unwrap();
    let (res, log) = r.go(|c| run_in(c, &args(&["--update"])));
    res.unwrap();
    assert_eq!(log, ["rustc -vV"]);
    let lines = format!("{DIMM}\tbulb\tnet\t1070\t0\t0\n{DIMM}\tbulb\tzcl\t535\t100\t300\n");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{BUDGET_HEADER}{lines}{TW}\tbulb\ta\t1\t2\t3\n"));
    let (res, log) = r.go(|c| run_in(c, &args(&["--budget"])));
    res.unwrap();
    assert!(log.is_empty());
    std::fs::remove_file(&file).unwrap();
    r.go(|c| run_in(c, &args(&["--update"]))).0.unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{BUDGET_HEADER}{lines}"));

    r.t.put("target/tc32-tw-trace/size.json", json(&Report { profile: "bulb-trace".into(), ..report(TW, &[("net", [1, 0, 0])]) }));
    let e = r.go(|c| run_in(c, &args(&["--board", TW, "--trace", "--budget"]))).0.unwrap_err().to_string();
    assert_eq!(e, "no lines for ESMLFzm_w6_TW-4.63 bulb-trace in xtask/size.tsv (`cargo xtask size --update` writes them)");
    r.t.put("grown/size.json", json(&report(DIMM, &[("net", [1070, 0, 0]), ("zcl", [600, 100, 300])])));
    r.t.put("grown/statics.tsv", STATICS);
    let grown = r.t.path("grown");
    let (res, log) = r.go(|c| run_in(c, &args(&["--dir", grown.to_str().unwrap(), "--budget"])));
    assert!(res.unwrap_err().to_string().starts_with("the image is over its budget. "));
    assert_eq!(log, ["rustc -vV"]);
    std::fs::write(&file, "bad\n").unwrap();
    assert!(r.go(|c| run_in(c, &args(&["--budget"]))).0.unwrap_err().to_string().starts_with("xtask/size.tsv line 1: "));
    assert!(r.go(|c| run_in(c, &args(&["--update"]))).0.unwrap_err().to_string().starts_with("xtask/size.tsv line 1: "));
    std::fs::write(&file, format!("{BUDGET_HEADER}{lines}")).unwrap();
    r.tools.vv = "rustc 1.90.0\nrelease: 1.90.0\n".into();
    r.go(|c| run_in(c, &args(&["--dir", grown.to_str().unwrap(), "--budget"]))).0.unwrap();
    let e = r.go(|c| run_in(c, &args(&["--dir", grown.to_str().unwrap(), "--update"]))).0.unwrap_err().to_string();
    assert!(e.starts_with("xtask/size.tsv is written only with the pinned rustc (in `nix develop`); this one: release 1.90.0 (pinned 1.99.0), "), "{e}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{BUDGET_HEADER}{lines}"));
    r.tools.fail = "rustc";
    assert_eq!(r.go(|c| run_in(c, &args(&["--dir", grown.to_str().unwrap(), "--budget"]))).0.unwrap_err().to_string(), "\"rustc\" failed: broken");
    assert_eq!(r.go(|c| run_in(c, &args(&["--update"]))).0.unwrap_err().to_string(), "\"rustc\" failed: broken");
}

#[test]
fn a_report_is_written_beside_the_image() {
    let r = Rig::new("size-write");
    let out = r.t.path("out");
    r.t.put("out/bulb-tc32.map", MAP);
    let tools = |c: &Command| (0, format!("{SYMBOLS}# {}", crate::sh::fake::describe(c)));
    let mut fake = crate::sh::fake::Fake::new(tools);
    let e = crate::sh::fake::env(&[]);
    let mut c = Ctx { root: r.t.0.clone(), sh: &mut fake, env: &e, exe: "/bin/xtask".into(), toolchain: "/t".into() };
    write(&mut c, Path::new("/llvm"), DIMM, "bulb", &out).unwrap();
    assert_eq!(fake.log, [format!("/llvm/llvm-objdump -t {}", out.join("bulb-tc32.elf").display())]);
    let written: Report = serde_json::from_str(&std::fs::read_to_string(out.join("size.json")).unwrap()).unwrap();
    assert_eq!(written, measure(MAP, SYMBOLS, DIMM, "bulb").unwrap());
    assert!(std::fs::read_to_string(out.join("size.json")).unwrap().ends_with("}\n"));
    assert_eq!(std::fs::read_to_string(out.join("size.tsv")).unwrap(), tsv(&written));
    assert_eq!(std::fs::read_to_string(out.join("statics.tsv")).unwrap(), statics::tsv(&statics::list(&parse(MAP))));
    assert!(tsv(&written).starts_with("bucket\tflash\tram_code\tram\nother\t183835\t2876\t9734\nbulb_tc32\t1531\t252\t17734\nble\t1072\t0\t0\n"));
    let mut c = Ctx { root: r.t.0.clone(), sh: &mut fake, env: &e, exe: "/bin/xtask".into(), toolchain: "/t".into() };
    assert!(write(&mut c, Path::new("/llvm"), DIMM, "bulb", &r.t.path("empty")).is_err());
}

#[test]
fn the_committed_budget_holds_the_default_image() {
    let text = std::fs::read_to_string(crate::root().join(BUDGET)).unwrap();
    let budget = parse_budget(&text).unwrap();
    assert_eq!(format_budget(&budget), text);
    let dimm = &budget[&(DIMM.to_string(), "bulb".to_string())];
    for name in ["zigbee::stack::net", "zigbee::stack::parent", "zigbee::stack::gp", "zigbee::stack::zcl", "zigbee::stack::diag", "zigbee::stack::ota", "zigbee::stack::touchlink", "zigbee::stack::frag", "ble", "bulb_core", "core"] {
        assert!(dimm[name].flash > 0, "{name}");
    }
    assert!(total(dimm).flash <= ota::IMAGE_LIMIT as i64);
}

#[test]
fn the_limits_of_the_stack_are_for_profiles_of_the_table_and_an_image_only_where_it_has_one() {
    for l in &statics::LIMITS {
        let p = crate::profiles::PROFILES.iter().find(|p| p.zigbee[0] == l.zigbee).unwrap();
        assert_eq!(l.image.is_some(), p.tc32, "{}", l.zigbee);
    }
}
