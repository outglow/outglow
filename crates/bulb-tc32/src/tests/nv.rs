use super::*;
use crate::sim;

#[cfg(feature = "sensor")]
const RECORDS: [u8; 3] = [crate::sensor::RECORD.get(), crate::sensor::POLL_RECORD.get(), zigbee::hal::NvItem::EndDevice as u8];
#[cfg(all(feature = "sense", not(feature = "sensor")))]
const RECORDS: [u8; 2] = [zigbee_bulb::RECORD.get(), zigbee_sense::RECORD.get()];
#[cfg(not(any(feature = "sense", feature = "sensor")))]
const RECORDS: [u8; 1] = [zigbee_bulb::RECORD.get()];

const STACK: [u8; 2] = [zigbee::hal::NvItem::Reports1 as u8, zigbee::hal::NvItem::Bindings1 as u8];

#[test]
fn the_records_of_the_image_with_the_highest_numbers_outlive_a_compaction() {
    let _s = sim::session();
    let mut nv = open();
    for id in RECORDS.into_iter().chain(STACK) {
        nv.store(id, &[id; 4]);
    }
    nv.compact();
    let nv = open();
    for id in RECORDS.into_iter().chain(STACK) {
        let mut buf = [0u8; 8];
        assert_eq!((nv.load(id, &mut buf), buf), (Some(4), [id, id, id, id, 0, 0, 0, 0]), "record {id}");
    }
    assert_eq!(NV_LAST, RECORDS.into_iter().chain(STACK).max().unwrap());
}
