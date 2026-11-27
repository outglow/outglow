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
    pub ble_lends: u32,
    pub ble_ms: u32,
    pub flash_erases: u32,
    pub flash_stores: u32,
    pub loop_max_us: u32,
    pub ble_lend_max_us: u32,
    pub flash_busy_max_us: u32,
    pub ble_connections: u32,
    pub ble_disconnects: u32,
    pub ble_links_lost: u32,
    pub ble_events: u32,
    pub ble_events_skipped: u32,
    pub stack_free: u32,
    pub irq_stack_free: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetCause {
    PowerOn = 0,
    Watchdog = 1,
    Software = 2,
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
}

impl NvItem {
    pub const MAX_ID: u8 = NvItem::Reports as u8;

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
}

pub trait SleepyRadio: Radio {
    fn receiver(&mut self, on: bool);
}

#[cfg(feature = "sense")]
pub trait SenseRadio: Radio {
    fn sense_listen(&mut self, pan: u16);
}

pub trait Nv {
    fn nv_load(&mut self, item: NvId, buf: &mut [u8]) -> Option<usize>;
    fn nv_store(&mut self, item: NvId, data: &[u8]);
    fn nv_store_pair(&mut self, a: NvId, a_data: &[u8], b: NvId, b_data: &[u8]);
    fn nv_erase(&mut self);
}

pub trait OtaStorage {
    fn ota_begin(&mut self, size: u32) -> bool;
    fn ota_resume(&mut self, image_len: u32) -> bool;
    fn ota_write(&mut self, offset: u32, data: &[u8]);
    fn ota_activate(&mut self);
}

pub trait Platform {
    const AES: Option<crate::aes::Engine> = None;

    fn reset_cause(&mut self) -> ResetCause;
    fn counters(&mut self) -> HalCounters;
    fn trace(&mut self, _ev: Trace) {}
}

pub trait Retain {
    fn retain(&mut self, data: &[u8]);
    fn retained(&mut self, buf: &mut [u8]) -> Option<usize>;
}

pub trait BlackBoxStore {
    fn black_box(&mut self) -> Option<&mut crate::BlackBox>;
    fn black_box_ref(&self) -> Option<&crate::BlackBox>;
}

pub trait ZclObserver {
    fn zcl_received(&mut self, src: u16, cluster: u16, cmd: u8, frame_control: u8, lqi: u8, rssi: i8);
}

#[cfg(not(feature = "sense"))]
#[doc = include_str!("../docs/hal-sum.md")]
pub trait Hal: Clock + Entropy + ParentRadio + TimedRadio + NoiseRadio + Nv + OtaStorage + Platform + Retain + BlackBoxStore + ZclObserver {}

#[cfg(not(feature = "sense"))]
impl<T: Clock + Entropy + ParentRadio + TimedRadio + NoiseRadio + Nv + OtaStorage + Platform + Retain + BlackBoxStore + ZclObserver> Hal for T {}

#[cfg(feature = "sense")]
#[doc = include_str!("../docs/hal-sum.md")]
pub trait Hal: Clock + Entropy + ParentRadio + TimedRadio + NoiseRadio + SenseRadio + Nv + OtaStorage + Platform + Retain + BlackBoxStore + ZclObserver {}

#[cfg(feature = "sense")]
impl<T: Clock + Entropy + ParentRadio + TimedRadio + NoiseRadio + SenseRadio + Nv + OtaStorage + Platform + Retain + BlackBoxStore + ZclObserver> Hal for T {}
