use crate::nv_snapshot::{
    assert_the_same_history_stores, bulbs, hex, name_of, parse, populate, read, read_mfr, restored, snapshot, stored, u16_at, write, write_again, write_mfr, Net, Product, Records, T_U16, T_U8,
};
use crate::Bulb;
use std::path::{Path, PathBuf};
use zigbee::hal::{NvId, NvItem};
use zigbee_sense::{OCCUPANCY, ON_RATE, RECORD, SENSE};

const SENSE_RECORD_ID: NvId = RECORD.id();
const OCCUPIED_TO_UNOCCUPIED_S: u16 = 7;
const CALIBRATION_S: u8 = 30;
const SENSE_HEAD: usize = 7;
const SENSE_LINE: usize = 6;
const NO_LINE: u16 = 0xFFFF;

impl Product for Bulb {
    const RECORDS: &'static [(NvId, &'static str)] = &[(SENSE_RECORD_ID, "Sense")];
    const NV_LAST: u8 = if zigbee_sense::NV_LAST > zigbee_bulb::NV_LAST { zigbee_sense::NV_LAST } else { zigbee_bulb::NV_LAST };

    fn populate(net: &mut Net, short: u16, other: u16) {
        jitter(net);
        for bulb in [short, other] {
            write_mfr(net, bulb, SENSE, 0x0001, T_U8, &[ON_RATE]);
        }
        write(net, short, OCCUPANCY, 0x0010, T_U16, &OCCUPIED_TO_UNOCCUPIED_S.to_le_bytes());
        write_mfr(net, short, SENSE, 0x0004, T_U8, &[1]);
        let t = net.now();
        net.run(70_000u32.saturating_sub(t));
        write_mfr(net, short, SENSE, 0x0003, T_U8, &[CALIBRATION_S]);
        net.run(CALIBRATION_S as u32 * 1000 + 5_000);
        assert_eq!(read_mfr(net, short, SENSE, 0x0003), vec![T_U8, 0], "the calibration over");
        net.air.borrow_mut().rssi_model = None;
    }
}

fn jitter(net: &mut Net) {
    let mut x = 0x2545_F491u32;
    net.air.borrow_mut().rssi_model = Some(Box::new(move |_, _, _| {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        Some(-52 + ((x >> 24) % 5) as i8)
    }));
}

#[test]
fn the_motion_sensing_comes_back_with_its_line() {
    for (bulb, identity) in bulbs() {
        let mut r = restored(bulb, identity);
        let snapshot = r.snapshot(SENSE_RECORD_ID);
        let lines: Vec<&[u8; SENSE_LINE]> = snapshot[SENSE_HEAD..].as_chunks::<SENSE_LINE>().0.iter().filter(|l| u16_at(&l[..], 0) != NO_LINE).collect();
        assert_eq!(lines.len(), 1, "{bulb}: the line to the other bulb");
        assert!(r.net.nodes[r.n].stack.app().app().on(), "{bulb}");
        assert_eq!(read_mfr(&mut r.net, r.short, SENSE, 0x0000), vec![T_U8, snapshot[1]], "{bulb}");
        assert_eq!(read_mfr(&mut r.net, r.short, SENSE, 0x0001), vec![T_U8, ON_RATE], "{bulb}");
        assert_eq!(read(&mut r.net, r.short, 1, OCCUPANCY, 0x0010), [vec![T_U16], OCCUPIED_TO_UNOCCUPIED_S.to_le_bytes().to_vec()].concat(), "{bulb}");
        assert_eq!(read_mfr(&mut r.net, r.short, SENSE, 0x0004)[1..], [1], "{bulb}: self-tuning");
        assert_eq!(read_mfr(&mut r.net, r.short, SENSE, 0x0006)[1..], [1], "{bulb}: automatic calibration");
        let line = lines[0];
        assert_eq!(read_mfr(&mut r.net, r.short, SENSE, 0x0005), vec![0x41, 4, line[0], line[1], line[2], line[3]], "{bulb}: the calibrated sensitivity and its anchor");
        assert_ne!(line[2], snapshot[1], "{bulb}: a calibration set the line apart from the default");
    }
}

#[test]
fn the_motion_sensing_record_is_written_again_byte_for_byte() {
    write_again(|r, _| write_mfr(&mut r.net, r.short, SENSE, 0x0004, T_U8, &[1]), &[SENSE_RECORD_ID]);
}

const SET_BY_TIMING_TOO: [NvId; 3] = [NvItem::Network.id(), NvItem::Counters.id(), NvItem::Diagnostics.id()];
const SET_BY_EVERY_RANDOM_NUMBER_BEFORE: [NvId; 4] = [NvItem::Children.id(), NvItem::Children1.id(), NvItem::Children2.id(), SENSE_RECORD_ID];

#[test]
fn the_same_history_gives_the_same_link_key_and_counters() {
    assert_the_same_history_stores(
        &SET_BY_TIMING_TOO,
        snapshot,
        "the format of this record is proven by the tests that restore it and write it again; a difference here alone means the stack sends at other moments than e807a0f did",
    );
}

#[test]
fn the_same_history_gives_the_same_child_addresses_and_calibration() {
    assert_the_same_history_stores(
        &SET_BY_EVERY_RANDOM_NUMBER_BEFORE,
        drawn,
        "the format of this record is proven by the tests that restore it and write it again; a difference here alone means the nodes send at other moments or draw random numbers in another order than when tests/nv_drawn was written",
    );
}

fn drawn_path(bulb: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/nv_drawn").join(format!("{bulb}.txt"))
}

fn drawn(bulb: &str) -> Records {
    parse(&std::fs::read_to_string(drawn_path(bulb)).expect("the committed records"))
}

#[test]
#[ignore = "writes tests/nv_drawn/*.txt: only for a change that is meant to alter what the nodes send or the random numbers they draw"]
fn write_the_child_addresses_and_calibration_again() {
    for (bulb, identity) in bulbs() {
        let (net, n) = populate(identity);
        let records = stored(&net, n);
        let mut text = format!("# NV items of the {bulb} bulb that depend on every random number drawn before them: item number, name, bytes.\n");
        text.push_str("# Written by the ignored test nv_sense::write_the_child_addresses_and_calibration_again; never edit by hand.\n");
        for item in SET_BY_EVERY_RANDOM_NUMBER_BEFORE.map(|item| item.get()) {
            text.push_str(&format!("{item:02} {:<11} {}\n", name_of(item), hex(&records[&item])));
        }
        std::fs::create_dir_all(drawn_path(bulb).parent().unwrap()).unwrap();
        std::fs::write(drawn_path(bulb), text).unwrap();
    }
}
