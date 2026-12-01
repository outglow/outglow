use crate::nv_snapshot::{assert_the_same_history_stores, bulbs, read, read_mfr, restored, u16_at, write, write_again, write_mfr, Net, Product, T_U16, T_U8};
use crate::Bulb;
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

const SET_BY_TIMING_AND_RANDOM_NUMBERS_TOO: [NvId; 7] =
    [NvItem::Network.id(), NvItem::Counters.id(), NvItem::Children.id(), NvItem::Children1.id(), NvItem::Children2.id(), NvItem::Diagnostics.id(), SENSE_RECORD_ID];

#[test]
fn the_same_history_gives_the_same_link_key_counters_child_addresses_and_calibration() {
    assert_the_same_history_stores(
        &SET_BY_TIMING_AND_RANDOM_NUMBERS_TOO,
        "the format of this record is proven by the tests that restore it and write it again; a difference here alone means the stack sends at other moments or draws random numbers in another order than e807a0f did",
    );
}
