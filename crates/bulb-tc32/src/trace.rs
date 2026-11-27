#![cfg_attr(not(feature = "trace"), allow(dead_code))]

#[cfg(feature = "trace")]
pub const FLASH: u8 = zigbee::fwlog::id::FLASH;
#[cfg(feature = "trace")]
pub const BLE: u8 = zigbee::fwlog::id::BLE;
#[cfg(feature = "trace")]
pub const MAC: u8 = zigbee::fwlog::id::MAC;

#[cfg(feature = "trace")]
mod ring {
    use zigbee::fwlog::ring::{at, encode, HEAD, LEN, MAGIC};
    use zigbee::hal::Trace;

    use crate::cell::SharedBuf;
    use crate::reg;

    const fn ring() -> [u8; LEN] {
        let mut r = [0; LEN];
        let m = MAGIC.to_le_bytes();
        r[0] = m[0];
        r[1] = m[1];
        r[2] = m[2];
        r[3] = m[3];
        r
    }

    #[allow(unsafe_code)]

    #[no_mangle]
    pub static ZB_TRACE: SharedBuf<LEN> = SharedBuf::new(ring());

    pub fn record(ev: Trace) {
        let s = reg::irq_disable();
        let head = ZB_TRACE.read32(HEAD);
        let first = at(head);
        for (i, w) in encode(reg::tick(), &ev).into_iter().enumerate() {
            ZB_TRACE.write32(first + 4 * i, w);
        }
        ZB_TRACE.write32(HEAD, head.wrapping_add(1));
        reg::irq_restore(s);
    }
}

#[cfg(feature = "trace")]
pub fn tx_aux([attempts, busy, t0]: [u32; 3]) -> u32 {
    let [u0, u1, ..] = (crate::reg::tick().wrapping_sub(t0) / crate::reg::TICKS_PER_US).min(0xffff).to_le_bytes();
    u32::from_le_bytes([attempts.min(255) as u8, busy.min(255) as u8, u0, u1])
}

#[cfg(feature = "trace")]
pub use ring::record;

#[cfg(feature = "trace")]
pub fn span(kind: u8, detail: u8, peer: u16, t0: u32) {
    record(zigbee::hal::Trace { kind, detail, seq: 0, src: 0, peer, aux: crate::reg::tick().wrapping_sub(t0) });
}

#[cfg(feature = "trace")]
pub fn light(s: &bulb_core::command::StateReport) {
    let ev = zigbee::fwlog::ev::light(s.on, s.level, s.color_temp, s.color_mode as u8);
    let w = zigbee::fwlog::ring::encode(0, &ev);
    let key = (w[1], w[2]);
    if LIGHT_SEEN.get() != Some(key) {
        LIGHT_SEEN.set(Some(key));
        record(ev);
    }
}

#[cfg(feature = "trace")]
static LIGHT_SEEN: crate::cell::Shared<Option<(u32, u32)>> = crate::cell::Shared::new(None);

#[cfg(feature = "trace")]
pub fn loop_time(ticks: u32, watchdog_ms: u32) {
    let ms = ticks / (crate::reg::TICKS_PER_US * 1000);
    if ms >= watchdog_ms / 20 {
        record(zigbee::fwlog::ev::loop_slow(ms >= watchdog_ms / 2, ms.min(0xffff) as u16, watchdog_ms as u16));
    }
}

#[cfg(all(test, feature = "trace"))]
#[path = "tests/trace.rs"]
pub(crate) mod tests;
