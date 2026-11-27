use super::*;
use crate::sh::fake::Tmp;

const MAP: &str = "     VMA      LMA     Size Align Out     In      Symbol\n\
  \x20  6ac40      c40    28d92     4 .text\n\
  \x20  6ac40      c40        8     4         /outglow/target/tc32/rust.o:(.text.main)\n\
  \x20  6ac40      c40        8     1                 main\n\
  \x20 841600    2df20      118     4 .data\n\
  \x20 841600    2df20        0     1         _start_data_ = .\n\
  \x20 841600    2df20       70     4         /outglow/target/tc32/rust.o:(.data._RNvNtCs4BCmEso0s9G_9bulb_tc325radio13PENDING_SHORT)\n\
  \x20 841600    2df20       70     1                 bulb_tc32::radio::PENDING_SHORT\n\
  \x20 8416b0    2dfd0       68     4         /outglow/target/tc32/rust.o:(.data..L_MergedGlobals)\n\
  \x20 8416b0    2dfd0        1     1                 bulb_tc32::ble::TIDY\n\
  \x20 8416bc    2dfdc        8     1                 BULB_NET\n\
  \x20 8416c4    2dfe4        8     1                 bulb_tc32::ble_radio::EMPTY\n\
  \x20 841718    2e038      1e4     4 .noinit\n\
  \x20 841718    2e038      1e4     4         /outglow/target/tc32/rust.o:(.noinit)\n\
  \x20 841718    2e038      1e4     1                 bulb_tc32::zb::RETAINED\n\
  \x20 841900    2e220     685c     8 .bss\n\
  \x20 841900    2e220        0     1         _start_bss_ = .\n\
  \x20 841900    2e220     42d0     8         /outglow/target/tc32/rust.o:(.bss._RNvNtCs4BCmEso0s9G_9bulb_tc322zb4LINK)\n\
  \x20 841900    2e220     42d0     1                 bulb_tc32::zb::LINK\n\
  \x20 845bd0    324f0     175c     4         /outglow/target/tc32/rust.o:(.bss._RNvNtCs4BCmEso0s9G_9bulb_tc322zb9BLACK_BOX)\n\
  \x20 845bd0    324f0     175c     1                 bulb_tc32::zb::BLACK_BOX\n\
  \x20 847454    33d74      830     4         /outglow/target/tc32/rust.o:(.bss._RNvNtCs4BCmEso0s9G_9bulb_tc325radio5QUEUE)\n\
  \x20 847454    33d74      830     1                 bulb_tc32::radio::QUEUE\n\
  \x20 847f00    34820      120     4         /outglow/target/tc32/rust.o:(.bss._RNvNtCs4BCmEso0s9G_9bulb_tc329ble_radio8TX_QUEUE)\n\
  \x20 847f00    34820      120     1                 bulb_tc32::ble_radio::TX_QUEUE\n\
  \x20      0        0       32     1 .ARM.attributes\n\
  \x20      0        0       32     1         /outglow/target/tc32/start.o:(.ARM.attributes)\n\
  \x20      0        0       32     1                 attributes\n";

const ROWS: [(&str, &str, i64); 9] = [
    ("bulb_tc32::zb::LINK", ".bss", 17104),
    ("bulb_tc32::zb::BLACK_BOX", ".bss", 5980),
    ("bulb_tc32::radio::QUEUE", ".bss", 2096),
    ("bulb_tc32::zb::RETAINED", ".noinit", 484),
    ("bulb_tc32::ble_radio::TX_QUEUE", ".bss", 288),
    ("bulb_tc32::radio::PENDING_SHORT", ".data", 112),
    ("BULB_NET", ".data", 8),
    ("bulb_tc32::ble_radio::EMPTY", ".data", 8),
    ("bulb_tc32::ble::TIDY", ".data", 1),
];

fn statics(rows: &[(&str, &str, i64)]) -> Vec<Static> {
    rows.iter().map(|(name, section, octets)| Static { name: name.to_string(), section: section.to_string(), octets: *octets }).collect()
}

fn stack_of(octets: i64) -> Vec<Static> {
    statics(&[("bulb_tc32::radio::QUEUE", ".bss", 99999), (STACK, ".bss", octets)])
}

#[test]
fn the_statics_of_the_ram_sections_of_a_map_largest_first() {
    assert_eq!(list(&crate::size::parse(MAP)), statics(&ROWS));
    assert_eq!(list(&[]), []);
}

#[test]
fn the_file_reads_back() {
    let all = statics(&ROWS);
    let text = tsv(&all);
    assert!(text.starts_with("static\tsection\tram\nbulb_tc32::zb::LINK\t.bss\t17104\nbulb_tc32::zb::BLACK_BOX\t.bss\t5980\n"), "{text}");
    assert_eq!(text.lines().count(), 10);
    assert_eq!(from_tsv(&text).unwrap(), all);
    assert_eq!(from_tsv(HEADER).unwrap(), []);
    for bad in ["a\t.bss", "a\t.bss\t1\t2", "a\t.bss\tz"] {
        let e = from_tsv(&format!("{HEADER}{bad}\n")).unwrap_err().to_string();
        assert_eq!(e, format!("statics.tsv: expected static, section, ram in {bad:?}"));
    }
}

#[test]
fn the_line_of_a_build_names_the_stack_and_the_five_largest_others() {
    assert_eq!(
        headline(&statics(&ROWS)),
        "the static of the Zigbee stack bulb_tc32::zb::LINK 17104 B; the next largest bulb_tc32::zb::BLACK_BOX 5980 B, bulb_tc32::radio::QUEUE 2096 B, \
         bulb_tc32::zb::RETAINED 484 B, bulb_tc32::ble_radio::TX_QUEUE 288 B, bulb_tc32::radio::PENDING_SHORT 112 B"
    );
    assert_eq!(headline(&[]), "the static of the Zigbee stack ; the next largest ");
}

#[test]
fn a_build_writes_the_file_and_the_budget_reads_it() {
    let t = Tmp::new("statics");
    let out = t.put("out/keep", "");
    let out = out.parent().unwrap();
    write(out, &crate::size::parse(MAP)).unwrap();
    assert_eq!(std::fs::read_to_string(out.join("statics.tsv")).unwrap(), tsv(&statics(&ROWS)));
    assert_eq!(read(out).unwrap(), statics(&ROWS));
    assert!(write(&t.path("none"), &[]).is_err());
    let e = read(&t.path("none")).unwrap_err().to_string();
    assert_eq!(e, format!("{}: no list of statics (`cargo xtask build` writes it)", t.path("none/statics.tsv").display()));
}

#[test]
fn the_stack_of_each_image_is_held_to_the_limit_of_its_profile() {
    let (held, over) = judge(&stack_of(17104), "bulb");
    assert_eq!(held, ["profile-router-light (bulb): bulb_tc32::zb::LINK is 17104 B of the 17232 B it may be".to_string()]);
    assert_eq!(over, Vec::<String>::new());
    let (held, over) = judge(&stack_of(17232), "bulb");
    assert_eq!((held.len(), over.len()), (1, 0));
    let (held, over) = judge(&stack_of(17233), "bulb");
    assert_eq!(held, Vec::<String>::new());
    assert_eq!(over, ["profile-router-light (bulb): bulb_tc32::zb::LINK is 17233 B, 1 B more than the 17232 B of xtask/src/size/statics.rs"]);
    let (held, over) = judge(&statics(&ROWS[1..]), "bulb");
    assert_eq!(held, Vec::<String>::new());
    assert_eq!(over, ["profile-router-light (bulb): no bulb_tc32::zb::LINK in statics.tsv, so nothing to hold to its 17232 B"]);
    assert_eq!(judge(&stack_of(99999), "bulb-trace"), (vec![], vec![]));
    let sensor = |octets| statics(&[(SENSOR_STACK, ".bss", octets), (STACK, ".bss", 99999)]);
    assert_eq!(judge(&sensor(4096), "sensor").0, ["profile-sleepy-sensor (sensor): bulb_tc32::sensor::image::STACK is 4096 B of the 4096 B it may be"]);
    assert_eq!(judge(&sensor(13600), "sensor").1, ["profile-sleepy-sensor (sensor): bulb_tc32::sensor::image::STACK is 13600 B, 9504 B more than the 4096 B of xtask/src/size/statics.rs"]);
}

#[test]
fn the_limits_name_profiles_of_the_stack_and_images_of_the_build() {
    let manifest = std::fs::read_to_string(crate::root().join("crates/zigbee/Cargo.toml")).unwrap();
    for l in &LIMITS {
        assert!(manifest.lines().any(|line| line.starts_with(&format!("{} = [", l.zigbee))), "{} is no feature of the zigbee crate", l.zigbee);
    }
    let rows: Vec<_> = LIMITS.iter().map(|l| (l.zigbee, l.image, l.symbol, l.stack)).collect();
    assert_eq!(rows, [("profile-router-light", Some("bulb"), STACK, 17232), ("profile-sleepy-sensor", Some("sensor"), SENSOR_STACK, 4096)]);
    assert_eq!(LIMITS[0].image.map(String::from), Some(crate::build::Variant::bulb().profile));
    let zb = std::fs::read_to_string(crate::root().join("crates/bulb-tc32/src/zb.rs")).unwrap();
    assert!(zb.contains("static LINK: TakeOnce<Link>"));
    assert_eq!(STACK, "bulb_tc32::zb::LINK");
    let sensor = std::fs::read_to_string(crate::root().join("crates/bulb-tc32/src/sensor.rs")).unwrap();
    assert!(sensor.contains("pub mod image {") && sensor.contains("static STACK: TakeOnce<Option<Node>>"));
    assert_eq!(SENSOR_STACK, "bulb_tc32::sensor::image::STACK");
}

#[test]
fn the_budget_of_an_image_fails_on_a_stack_over_its_limit_and_on_no_list_of_statics() {
    use crate::size::{format_budget, run_in, total, Args, Buckets, Budget, Margins, Report, Sizes};
    use clap::Parser;
    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        a: Args,
    }
    let r = crate::build::tests::Rig::new("statics-budget");
    let buckets: Buckets = [("net".to_string(), Sizes::of([1000, 0, 300]))].into();
    let report = Report { board: "B".into(), profile: "bulb".into(), totals: total(&buckets), margins: Margins { flash: 1, stack: 2 }, buckets: buckets.clone() };
    r.t.put("target/tc32/size.json", serde_json::to_string(&report).unwrap());
    r.t.put("xtask/size.tsv", format_budget(&Budget::from([(("B".to_string(), "bulb".to_string()), buckets)])));
    let budget = || r.go(|c| run_in(c, &Cli::try_parse_from(["size", "--budget"]).unwrap().a)).0;
    assert_eq!(budget().unwrap_err().to_string(), format!("{}: no list of statics (`cargo xtask build` writes it)", r.t.path("target/tc32/statics.tsv").display()));
    r.t.put("target/tc32/statics.tsv", tsv(&stack_of(17232)));
    budget().unwrap();
    r.t.put("target/tc32/statics.tsv", tsv(&stack_of(17233)));
    assert!(budget().unwrap_err().to_string().starts_with("the image is over its budget. "));
}
