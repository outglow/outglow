use zigbee::hal::Hal;
use zigbee::stack::{Cx, NvBlob as Blob};
use zigbee::util::Reader;

use super::{BleMode, ProductApp, BLE_WINDOW_MAX_MIN, RECORD};

const SETTINGS_VERSION: u8 = 1;

impl<A> ProductApp<A> {
    pub(crate) fn store_settings<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let mut b = Blob::new();
        b.u8(SETTINGS_VERSION);
        b.u8(self.ble_mode.to_u8());
        b.u16(self.ble_window);
        cx.nv_store_uncounted(RECORD, b.slice());
    }

    pub(crate) fn load_settings<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let mut raw = [0u8; 4];
        if let Some(4) = cx.nv_load(RECORD, &mut raw) {
            let mut r = Reader::new(&raw);
            let (Some(SETTINGS_VERSION), Some(mode), Some(window)) = (r.u8(), r.u8(), r.u16()) else {
                return;
            };
            if let (Some(mode), true) = (BleMode::from_u8(mode), (1..=BLE_WINDOW_MAX_MIN).contains(&window)) {
                self.ble_mode = mode;
                self.ble_window = window;
            }
        }
    }
}
