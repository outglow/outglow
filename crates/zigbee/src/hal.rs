#[doc = include_str!("../docs/tx-status.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxStatus {
    Sent,
    Acked { frame_pending: bool },
    NoAck,
    ChannelBusy,
}

impl TxStatus {
    pub fn delivered(self) -> bool {
        self.code() == trace::TX_OK
    }

    pub fn code(self) -> u8 {
        match self {
            TxStatus::Sent | TxStatus::Acked { .. } => trace::TX_OK,
            TxStatus::NoAck => trace::TX_NO_ACK,
            TxStatus::ChannelBusy => trace::TX_BUSY,
        }
    }
}

#[doc = include_str!("../docs/rx-meta.md")]
#[derive(Debug, Clone, Copy)]
pub struct RxMeta {
    pub len: usize,
    pub lqi: u8,
    pub rssi: i8,
    pub end_us: u32,
}

#[doc = include_str!("../docs/trace.md")]
pub mod trace {
    pub const RELAY: u8 = 1;
    pub const TX: u8 = 2;
    pub const TX_OK: u8 = 0;
    pub const TX_NO_ACK: u8 = 1;
    pub const TX_BUSY: u8 = 2;
    pub const TX_FOR_CHILD: u8 = 3;
    pub const TX_TOO_LONG: u8 = 4;
    pub const TX_COUNTER_HELD: u8 = 5;
    pub const DROP: u8 = 3;
    pub const DROP_RADIUS: u8 = 1;
    pub const DROP_SOURCE_ROUTE: u8 = 2;
    pub const DROP_ROUTE_REPLY: u8 = 3;
    pub const DROP_UNAUTHENTICATED_CHILD: u8 = 4;
    pub const DROP_TOO_LONG: u8 = 5;
    pub const DROP_NO_OTHER_ROUTER: u8 = 6;
    pub const DROP_NO_ROUTE: u8 = 7;
    pub const DROP_ROUTE_RECORD: u8 = 8;
    pub const DROP_UNREPORTED: u8 = 9;
    pub const DROP_CHANNEL_BUSY: u8 = 10;
    pub const DROP_PARENT_LINK: u8 = 11;
    pub const DROP_PARENT_LAPSED: u8 = 12;
    pub const DROP_NO_PARENT: u8 = 13;
    pub const HOLD: u8 = 4;
    pub const HELD_FAIL: u8 = 5;
    pub const FAIL_EXPIRED: u8 = 1;
    pub const FAIL_EVICTED: u8 = 2;
    pub const FAIL_NO_ROOM: u8 = 3;
    pub const NWK_STATUS: u8 = 6;
    pub const RX_DROP: u8 = 7;
    pub const RX_REPLAY: u8 = 1;
    pub const RX_BAD_MIC: u8 = 2;
    pub const RX_UNKNOWN_KEY: u8 = 3;
    pub const RX_ECHO: u8 = 4;
    pub const RX_OWN_ADDRESS: u8 = 5;
    pub const RX_NOT_SECURED: u8 = 6;
    pub const RX_NOT_UP: u8 = 7;
    pub const RX_NOT_A_CHILD: u8 = 8;
    pub const RX_FOR_ANOTHER: u8 = 9;
    pub const RX_FROM_END_DEVICE: u8 = 10;
    pub const RX_ROUTER_COMMAND: u8 = 11;
    pub const RX_NOT_FROM_PARENT: u8 = 12;
    pub const BROADCAST: u8 = 8;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Trace {
    pub kind: u8,
    pub detail: u8,
    pub seq: u8,
    pub src: u16,
    pub peer: u16,
    pub aux: u32,
}

#[doc = include_str!("../docs/hal-counters.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HalCounters {
    pub cca_busy: u32,
    pub rx_queue_full: u32,
    pub rx_queue_peak: u32,
    pub flash_erases: u32,
    pub flash_stores: u32,
    pub loop_max_us: u32,
    pub flash_busy_max_us: u32,
    pub stack_free: u32,
    pub irq_stack_free: u32,
}

#[doc = include_str!("../docs/reset-cause.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetCause {
    PowerOn = 0,
    Watchdog = 1,
    Software = 2,
    Wake = 3,
}

#[doc = include_str!("../docs/nv.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NvItem {
    Network = 1,
    Counters = 2,
    Tables = 3,
    Children = 4,
    Proxy0 = 6,
    OtaProgress = 7,
    Proxy1 = 8,
    Proxy2 = 9,
    Proxy3 = 10,
    Proxy4 = 11,
    GpKeys = 12,
    Children1 = 13,
    Children2 = 14,
    Diagnostics = 15,
    Boot = 16,
    Reports = 17,
    EndDevice = 22,
    Reports1 = 23,
    Bindings1 = 25,
}

impl NvItem {
    pub const MAX_ID: u8 = NvItem::Bindings1 as u8;

    pub fn proxy(i: usize) -> NvItem {
        [NvItem::Proxy0, NvItem::Proxy1, NvItem::Proxy2, NvItem::Proxy3, NvItem::Proxy4][i % 5]
    }

    pub fn children(k: usize) -> NvItem {
        [NvItem::Children, NvItem::Children1, NvItem::Children2][k % 3]
    }
    #[doc = include_str!("../docs/nv-item-of.md")]
    #[inline(always)]
    pub const fn of(id: u8) -> Option<NvItem> {
        match id {
            1 => Some(NvItem::Network),
            2 => Some(NvItem::Counters),
            3 => Some(NvItem::Tables),
            4 => Some(NvItem::Children),
            6 => Some(NvItem::Proxy0),
            7 => Some(NvItem::OtaProgress),
            8 => Some(NvItem::Proxy1),
            9 => Some(NvItem::Proxy2),
            10 => Some(NvItem::Proxy3),
            11 => Some(NvItem::Proxy4),
            12 => Some(NvItem::GpKeys),
            13 => Some(NvItem::Children1),
            14 => Some(NvItem::Children2),
            15 => Some(NvItem::Diagnostics),
            16 => Some(NvItem::Boot),
            17 => Some(NvItem::Reports),
            22 => Some(NvItem::EndDevice),
            23 => Some(NvItem::Reports1),
            25 => Some(NvItem::Bindings1),
            _ => None,
        }
    }
}
#[doc = include_str!("../docs/nv-id.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NvId(u8);

impl NvId {
    #[inline(always)]
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl NvItem {
    #[inline(always)]
    pub const fn id(self) -> NvId {
        NvId(self as u8)
    }
}

impl From<NvItem> for NvId {
    #[inline(always)]
    fn from(item: NvItem) -> NvId {
        item.id()
    }
}
#[doc = include_str!("../docs/app-item.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppItem(u8);

impl AppItem {
    pub const fn new(id: u8) -> AppItem {
        match (NvItem::of(id), id) {
            (None, 1..=254) => AppItem(id),
            _ => panic!("a number the core uses, or 0 or 255: not a record of the application"),
        }
    }

    #[inline(always)]
    pub const fn get(self) -> u8 {
        self.0
    }

    #[inline(always)]
    pub const fn id(self) -> NvId {
        NvId(self.0)
    }
}

impl From<AppItem> for NvId {
    #[inline(always)]
    fn from(item: AppItem) -> NvId {
        item.id()
    }
}

pub trait Clock {
    fn now_ms(&mut self) -> u32;
}

pub trait Entropy {
    fn random(&mut self) -> u32;
}

pub trait Radio {
    fn ieee(&mut self) -> u64;
    fn set_channel(&mut self, channel: u8);
    fn set_filter(&mut self, pan: u16, short: u16);
    fn transmit(&mut self, mpdu: &[u8]) -> TxStatus;
    fn receive(&mut self, buf: &mut [u8; 127]) -> Option<RxMeta>;
    fn tx_attempts(&mut self) -> u8;
    fn energy_detect(&mut self, channel: u8) -> u8;
}

pub trait ParentRadio: Radio {
    fn indirect_pending(&mut self, short: &[u16], ext: &[u64]);
    fn poll_children(&mut self, short: &[u16]);
}

pub trait TimedRadio: Radio {
    fn transmit_at(&mut self, mpdu: &[u8], at_us: u32);
}

pub trait NoiseRadio: Radio {
    fn noise_dbm(&mut self) -> Option<i8>;
    fn measures_noise(&self) -> bool {
        true
    }
}

pub trait SleepyRadio: Radio {
    fn receiver(&mut self, on: bool);
}

pub trait ExtraPanRadio: Radio {
    fn extra_pan(&mut self, pan: u16);
}

pub trait Nv {
    #[doc = include_str!("../docs/nv-gated.md")]
    const NV_GATED: bool = false;
    fn nv_load(&mut self, item: NvId, buf: &mut [u8]) -> Option<usize>;
    fn nv_store(&mut self, item: NvId, data: &[u8]);
    fn nv_store_pair(&mut self, a: NvId, a_data: &[u8], b: NvId, b_data: &[u8]);
    fn nv_erase(&mut self);
    #[doc = include_str!("../docs/nv-ready.md")]
    fn nv_ready(&mut self) -> bool {
        true
    }
    #[doc = include_str!("../docs/nv-fits.md")]
    fn nv_fits(&mut self, _records: usize, _octets: usize) -> bool {
        true
    }
    #[doc = include_str!("../docs/nv-housekeep.md")]
    fn nv_housekeep(&mut self) {}
}

pub trait OtaStorage {
    fn ota_begin(&mut self, size: u32) -> bool;
    fn ota_busy(&self) -> bool {
        false
    }
    fn ota_resume(&mut self, image_len: u32) -> bool;
    fn ota_write(&mut self, offset: u32, data: &[u8]);
    fn ota_activate(&mut self);
}

pub trait Platform {
    const AES: Option<crate::aes::Engine> = None;
    #[doc = include_str!("../docs/platform-role.md")]
    const ROLE: Option<crate::mac::Role> = None;

    fn reset_cause(&mut self) -> ResetCause;
    fn counters(&mut self) -> HalCounters;
    fn trace(&mut self, _ev: Trace) {}
}

#[doc = include_str!("../docs/retain.md")]
pub trait Retain {
    fn retain(&mut self, data: &[u8]);
    fn retained(&mut self, buf: &mut [u8]) -> Option<usize>;
    fn retain_every_ms(&self) -> Option<u32> {
        None
    }
    fn hibernate(&mut self, _data: &[u8]) {}
    fn hibernated(&mut self, _buf: &mut [u8]) -> Option<usize> {
        None
    }
}

pub trait BlackBoxStore {
    fn black_box(&mut self) -> Option<&mut crate::BlackBox>;
    fn black_box_ref(&self) -> Option<&crate::BlackBox>;
}

pub trait ZclObserver {
    fn zcl_received(&mut self, src: u16, cluster: u16, cmd: u8, frame_control: u8, lqi: u8, rssi: i8);
}

#[doc = include_str!("../docs/hal-sum.md")]
pub trait Hal: Clock + Entropy + Radio + Nv + Platform + parts::Parts {
    type ParentRadio: part::ParentRadio<Self>;
    type TimedRadio: part::TimedRadio<Self>;
    type NoiseRadio: part::NoiseRadio<Self>;
    type SleepyRadio: part::SleepyRadio<Self>;
    type ExtraPanRadio: part::ExtraPanRadio<Self>;
    type OtaStorage: part::OtaStorage<Self>;
    type Retain: part::Retain<Self>;
    type BlackBoxStore: part::BlackBoxStore<Self>;
    type ZclObserver: part::ZclObserver<Self>;
}
#[doc = include_str!("../docs/hal-present.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Present;
#[doc = include_str!("../docs/hal-absent.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Absent;

#[doc = include_str!("../docs/hal-part.md")]
pub mod part {
    use super::{Absent, Present};

    mod sealed {
        pub trait Sealed {}
        impl Sealed for super::Present {}
        impl Sealed for super::Absent {}
    }

    pub trait ParentRadio<H: ?Sized>: sealed::Sealed {
        fn indirect_pending(hal: &mut H, short: &[u16], ext: &[u64]);
        fn poll_children(hal: &mut H, short: &[u16]);
    }

    impl<H: super::ParentRadio + ?Sized> ParentRadio<H> for Present {
        #[inline(always)]
        fn indirect_pending(hal: &mut H, short: &[u16], ext: &[u64]) {
            hal.indirect_pending(short, ext)
        }
        #[inline(always)]
        fn poll_children(hal: &mut H, short: &[u16]) {
            hal.poll_children(short)
        }
    }

    impl<H: ?Sized> ParentRadio<H> for Absent {
        #[inline(always)]
        fn indirect_pending(_: &mut H, _: &[u16], _: &[u64]) {}
        #[inline(always)]
        fn poll_children(_: &mut H, _: &[u16]) {}
    }

    pub trait TimedRadio<H: ?Sized>: sealed::Sealed {
        fn transmit_at(hal: &mut H, mpdu: &[u8], at_us: u32);
    }

    impl<H: super::TimedRadio + ?Sized> TimedRadio<H> for Present {
        #[inline(always)]
        fn transmit_at(hal: &mut H, mpdu: &[u8], at_us: u32) {
            hal.transmit_at(mpdu, at_us)
        }
    }

    impl<H: ?Sized> TimedRadio<H> for Absent {
        #[inline(always)]
        fn transmit_at(_: &mut H, _: &[u8], _: u32) {}
    }

    pub trait NoiseRadio<H: ?Sized>: sealed::Sealed {
        fn noise_dbm(hal: &mut H) -> Option<i8>;
        fn measures_noise(hal: &H) -> bool;
    }

    impl<H: super::NoiseRadio + ?Sized> NoiseRadio<H> for Present {
        #[inline(always)]
        fn noise_dbm(hal: &mut H) -> Option<i8> {
            hal.noise_dbm()
        }
        #[inline(always)]
        fn measures_noise(hal: &H) -> bool {
            hal.measures_noise()
        }
    }

    impl<H: ?Sized> NoiseRadio<H> for Absent {
        #[inline(always)]
        fn noise_dbm(_: &mut H) -> Option<i8> {
            None
        }
        #[inline(always)]
        fn measures_noise(_: &H) -> bool {
            false
        }
    }

    pub trait SleepyRadio<H: ?Sized>: sealed::Sealed {
        fn receiver(hal: &mut H, on: bool);
    }

    impl<H: super::SleepyRadio + ?Sized> SleepyRadio<H> for Present {
        #[inline(always)]
        fn receiver(hal: &mut H, on: bool) {
            hal.receiver(on)
        }
    }

    impl<H: ?Sized> SleepyRadio<H> for Absent {
        #[inline(always)]
        fn receiver(_: &mut H, _: bool) {}
    }

    pub trait ExtraPanRadio<H: ?Sized>: sealed::Sealed {
        fn extra_pan(hal: &mut H, pan: u16);
    }

    impl<H: super::ExtraPanRadio + ?Sized> ExtraPanRadio<H> for Present {
        #[inline(always)]
        fn extra_pan(hal: &mut H, pan: u16) {
            hal.extra_pan(pan)
        }
    }

    impl<H: ?Sized> ExtraPanRadio<H> for Absent {
        #[inline(always)]
        fn extra_pan(_: &mut H, _: u16) {}
    }

    pub trait OtaStorage<H: ?Sized>: sealed::Sealed {
        fn ota_begin(hal: &mut H, size: u32) -> bool;
        fn ota_busy(hal: &H) -> bool;
        fn ota_resume(hal: &mut H, image_len: u32) -> bool;
        fn ota_write(hal: &mut H, offset: u32, data: &[u8]);
        fn ota_activate(hal: &mut H);
    }

    impl<H: super::OtaStorage + ?Sized> OtaStorage<H> for Present {
        #[inline(always)]
        fn ota_begin(hal: &mut H, size: u32) -> bool {
            hal.ota_begin(size)
        }
        #[inline(always)]
        fn ota_busy(hal: &H) -> bool {
            hal.ota_busy()
        }
        #[inline(always)]
        fn ota_resume(hal: &mut H, image_len: u32) -> bool {
            hal.ota_resume(image_len)
        }
        #[inline(always)]
        fn ota_write(hal: &mut H, offset: u32, data: &[u8]) {
            hal.ota_write(offset, data)
        }
        #[inline(always)]
        fn ota_activate(hal: &mut H) {
            hal.ota_activate()
        }
    }

    impl<H: ?Sized> OtaStorage<H> for Absent {
        #[inline(always)]
        fn ota_begin(_: &mut H, _: u32) -> bool {
            false
        }
        #[inline(always)]
        fn ota_busy(_: &H) -> bool {
            false
        }
        #[inline(always)]
        fn ota_resume(_: &mut H, _: u32) -> bool {
            false
        }
        #[inline(always)]
        fn ota_write(_: &mut H, _: u32, _: &[u8]) {}
        #[inline(always)]
        fn ota_activate(_: &mut H) {}
    }

    pub trait Retain<H: ?Sized>: sealed::Sealed {
        fn retain(hal: &mut H, data: &[u8]);
        fn retained(hal: &mut H, buf: &mut [u8]) -> Option<usize>;
        fn retain_every_ms(hal: &H) -> Option<u32>;
        fn hibernate(hal: &mut H, data: &[u8]);
        fn hibernated(hal: &mut H, buf: &mut [u8]) -> Option<usize>;
    }

    impl<H: super::Retain + ?Sized> Retain<H> for Present {
        #[inline(always)]
        fn retain(hal: &mut H, data: &[u8]) {
            hal.retain(data)
        }
        #[inline(always)]
        fn retained(hal: &mut H, buf: &mut [u8]) -> Option<usize> {
            hal.retained(buf)
        }
        #[inline(always)]
        fn retain_every_ms(hal: &H) -> Option<u32> {
            hal.retain_every_ms()
        }
        #[inline(always)]
        fn hibernate(hal: &mut H, data: &[u8]) {
            hal.hibernate(data)
        }
        #[inline(always)]
        fn hibernated(hal: &mut H, buf: &mut [u8]) -> Option<usize> {
            hal.hibernated(buf)
        }
    }

    impl<H: ?Sized> Retain<H> for Absent {
        #[inline(always)]
        fn retain(_: &mut H, _: &[u8]) {}
        #[inline(always)]
        fn retained(_: &mut H, _: &mut [u8]) -> Option<usize> {
            None
        }
        #[inline(always)]
        fn retain_every_ms(_: &H) -> Option<u32> {
            None
        }
        #[inline(always)]
        fn hibernate(_: &mut H, _: &[u8]) {}
        #[inline(always)]
        fn hibernated(_: &mut H, _: &mut [u8]) -> Option<usize> {
            None
        }
    }

    pub trait BlackBoxStore<H: ?Sized>: sealed::Sealed {
        fn black_box(hal: &mut H) -> Option<&mut crate::BlackBox>;
        fn black_box_ref(hal: &H) -> Option<&crate::BlackBox>;
    }

    impl<H: super::BlackBoxStore + ?Sized> BlackBoxStore<H> for Present {
        #[inline(always)]
        fn black_box(hal: &mut H) -> Option<&mut crate::BlackBox> {
            hal.black_box()
        }
        #[inline(always)]
        fn black_box_ref(hal: &H) -> Option<&crate::BlackBox> {
            hal.black_box_ref()
        }
    }

    impl<H: ?Sized> BlackBoxStore<H> for Absent {
        #[inline(always)]
        fn black_box(_: &mut H) -> Option<&mut crate::BlackBox> {
            None
        }
        #[inline(always)]
        fn black_box_ref(_: &H) -> Option<&crate::BlackBox> {
            None
        }
    }

    pub trait ZclObserver<H: ?Sized>: sealed::Sealed {
        fn zcl_received(hal: &mut H, src: u16, cluster: u16, cmd: u8, frame_control: u8, lqi: u8, rssi: i8);
    }

    impl<H: super::ZclObserver + ?Sized> ZclObserver<H> for Present {
        #[inline(always)]
        fn zcl_received(hal: &mut H, src: u16, cluster: u16, cmd: u8, frame_control: u8, lqi: u8, rssi: i8) {
            hal.zcl_received(src, cluster, cmd, frame_control, lqi, rssi)
        }
    }

    impl<H: ?Sized> ZclObserver<H> for Absent {
        #[inline(always)]
        fn zcl_received(_: &mut H, _: u16, _: u16, _: u8, _: u8, _: u8, _: i8) {}
    }
}

mod parts {
    use super::part;
    use super::Hal;

    pub trait Parts {
        fn indirect_pending(&mut self, short: &[u16], ext: &[u64]);
        fn poll_children(&mut self, short: &[u16]);
        fn transmit_at(&mut self, mpdu: &[u8], at_us: u32);
        fn noise_dbm(&mut self) -> Option<i8>;
        fn measures_noise(&self) -> bool;
        fn receiver(&mut self, on: bool);
        fn extra_pan(&mut self, pan: u16);
        fn ota_begin(&mut self, size: u32) -> bool;
        fn ota_busy(&self) -> bool;
        fn ota_resume(&mut self, image_len: u32) -> bool;
        fn ota_write(&mut self, offset: u32, data: &[u8]);
        fn ota_activate(&mut self);
        fn retain(&mut self, data: &[u8]);
        fn retained(&mut self, buf: &mut [u8]) -> Option<usize>;
        fn retain_every_ms(&self) -> Option<u32>;
        fn hibernate(&mut self, data: &[u8]);
        fn hibernated(&mut self, buf: &mut [u8]) -> Option<usize>;
        fn black_box(&mut self) -> Option<&mut crate::BlackBox>;
        fn black_box_ref(&self) -> Option<&crate::BlackBox>;
        fn zcl_received(&mut self, src: u16, cluster: u16, cmd: u8, frame_control: u8, lqi: u8, rssi: i8);
    }

    impl<H: Hal + ?Sized> Parts for H {
        #[inline(always)]
        fn indirect_pending(&mut self, short: &[u16], ext: &[u64]) {
            <H::ParentRadio as part::ParentRadio<H>>::indirect_pending(self, short, ext)
        }
        #[inline(always)]
        fn poll_children(&mut self, short: &[u16]) {
            <H::ParentRadio as part::ParentRadio<H>>::poll_children(self, short)
        }
        #[inline(always)]
        fn transmit_at(&mut self, mpdu: &[u8], at_us: u32) {
            <H::TimedRadio as part::TimedRadio<H>>::transmit_at(self, mpdu, at_us)
        }
        #[inline(always)]
        fn noise_dbm(&mut self) -> Option<i8> {
            <H::NoiseRadio as part::NoiseRadio<H>>::noise_dbm(self)
        }
        #[inline(always)]
        fn measures_noise(&self) -> bool {
            <H::NoiseRadio as part::NoiseRadio<H>>::measures_noise(self)
        }
        #[inline(always)]
        fn receiver(&mut self, on: bool) {
            <H::SleepyRadio as part::SleepyRadio<H>>::receiver(self, on)
        }
        #[inline(always)]
        fn extra_pan(&mut self, pan: u16) {
            <H::ExtraPanRadio as part::ExtraPanRadio<H>>::extra_pan(self, pan)
        }
        #[inline(always)]
        fn ota_begin(&mut self, size: u32) -> bool {
            <H::OtaStorage as part::OtaStorage<H>>::ota_begin(self, size)
        }
        #[inline(always)]
        fn ota_busy(&self) -> bool {
            <H::OtaStorage as part::OtaStorage<H>>::ota_busy(self)
        }
        #[inline(always)]
        fn ota_resume(&mut self, image_len: u32) -> bool {
            <H::OtaStorage as part::OtaStorage<H>>::ota_resume(self, image_len)
        }
        #[inline(always)]
        fn ota_write(&mut self, offset: u32, data: &[u8]) {
            <H::OtaStorage as part::OtaStorage<H>>::ota_write(self, offset, data)
        }
        #[inline(always)]
        fn ota_activate(&mut self) {
            <H::OtaStorage as part::OtaStorage<H>>::ota_activate(self)
        }
        #[inline(always)]
        fn retain(&mut self, data: &[u8]) {
            <H::Retain as part::Retain<H>>::retain(self, data)
        }
        #[inline(always)]
        fn retained(&mut self, buf: &mut [u8]) -> Option<usize> {
            <H::Retain as part::Retain<H>>::retained(self, buf)
        }
        #[inline(always)]
        fn retain_every_ms(&self) -> Option<u32> {
            <H::Retain as part::Retain<H>>::retain_every_ms(self)
        }
        #[inline(always)]
        fn hibernate(&mut self, data: &[u8]) {
            <H::Retain as part::Retain<H>>::hibernate(self, data)
        }
        #[inline(always)]
        fn hibernated(&mut self, buf: &mut [u8]) -> Option<usize> {
            <H::Retain as part::Retain<H>>::hibernated(self, buf)
        }
        #[inline(always)]
        fn black_box(&mut self) -> Option<&mut crate::BlackBox> {
            <H::BlackBoxStore as part::BlackBoxStore<H>>::black_box(self)
        }
        #[inline(always)]
        fn black_box_ref(&self) -> Option<&crate::BlackBox> {
            <H::BlackBoxStore as part::BlackBoxStore<H>>::black_box_ref(self)
        }
        #[inline(always)]
        fn zcl_received(&mut self, src: u16, cluster: u16, cmd: u8, frame_control: u8, lqi: u8, rssi: i8) {
            <H::ZclObserver as part::ZclObserver<H>>::zcl_received(self, src, cluster, cmd, frame_control, lqi, rssi)
        }
    }
}
#[doc = include_str!("../docs/wake.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    Timer,
    Input(u8),
    Radio,
    Other,
}
#[doc = include_str!("../docs/depth.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Light,
    Deep,
}
#[doc = include_str!("../docs/sleep.md")]
pub trait Sleep {
    fn sleep(&mut self, until: Option<u32>, depth: Depth) -> Wake;
}
