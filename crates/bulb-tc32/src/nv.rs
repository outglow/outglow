use bulb_core::nv::NvLog;

use crate::board::BoardFlash;

pub const SECTORS: [usize; 2] = [crate::board::BOARD.flash.store + 0x1000, crate::board::BOARD.flash.store + 0x2000];
const SECTOR_SIZE: usize = 0x1000;

#[cfg(feature = "sensor")]
pub const NV_LAST: u8 = if crate::sensor::POLL_RECORD.get() > zigbee::hal::NvItem::MAX_ID { crate::sensor::POLL_RECORD.get() } else { zigbee::hal::NvItem::MAX_ID };
#[cfg(all(feature = "sense", not(feature = "sensor")))]
pub const NV_LAST: u8 = if zigbee_sense::NV_LAST > zigbee_bulb::NV_LAST { zigbee_sense::NV_LAST } else { zigbee_bulb::NV_LAST };
#[cfg(not(any(feature = "sense", feature = "sensor")))]
pub const NV_LAST: u8 = zigbee_bulb::NV_LAST;

pub type Nv = NvLog<BoardFlash, { NV_LAST as usize + 1 }>;

pub fn open() -> Nv {
    NvLog::new(BoardFlash, SECTORS, SECTOR_SIZE, crate::board::watchdog_feed)
}

#[cfg(test)]
#[path = "tests/nv.rs"]
mod tests;
