use zigbee::hal::{
    BlackBoxStore, Clock, Entropy, Hal, HalCounters, NoiseRadio, Nv, NvId, NvItem, OtaStorage, ParentRadio, Platform, Radio, ResetCause, Retain, RxMeta, TimedRadio, Trace, TxStatus,
    ZclObserver,
};
#[cfg(feature = "sense")]
use zigbee::hal::SenseRadio;
use zigbee::Stack;

#[derive(Default)]
struct Bare {
    now: u32,
    calls: Vec<&'static str>,
}

impl Clock for Bare {
    fn now_ms(&mut self) -> u32 {
        self.now += 1;
        self.now
    }
}

impl Entropy for Bare {
    fn random(&mut self) -> u32 {
        4
    }
}

impl Radio for Bare {
    fn ieee(&mut self) -> u64 {
        1
    }
    fn set_channel(&mut self, _channel: u8) {
        self.calls.push("set_channel");
    }
    fn set_filter(&mut self, _pan: u16, _short: u16) {
        self.calls.push("set_filter");
    }
    fn transmit(&mut self, _mpdu: &[u8]) -> TxStatus {
        self.calls.push("transmit");
        TxStatus::Sent
    }
    fn receive(&mut self, _buf: &mut [u8; 127]) -> Option<RxMeta> {
        None
    }
    fn tx_attempts(&mut self) -> u8 {
        1
    }
    fn energy_detect(&mut self, _channel: u8) -> u8 {
        0
    }
}

impl ParentRadio for Bare {
    fn indirect_pending(&mut self, _short: &[u16], _ext: &[u64]) {
        self.calls.push("indirect_pending");
    }
    fn poll_children(&mut self, _short: &[u16]) {
        self.calls.push("poll_children");
    }
}

impl TimedRadio for Bare {
    fn transmit_at(&mut self, _mpdu: &[u8], _at_us: u32) {
        self.calls.push("transmit_at");
    }
}

impl NoiseRadio for Bare {
    fn noise_dbm(&mut self) -> Option<i8> {
        None
    }
}

#[cfg(feature = "sense")]
impl SenseRadio for Bare {
    fn sense_listen(&mut self, _pan: u16) {
        self.calls.push("sense_listen");
    }
}

impl Nv for Bare {
    fn nv_load(&mut self, _item: NvId, _buf: &mut [u8]) -> Option<usize> {
        None
    }
    fn nv_store(&mut self, _item: NvId, _data: &[u8]) {
        self.calls.push("nv_store");
    }
    fn nv_store_pair(&mut self, _a: NvId, _a_data: &[u8], _b: NvId, _b_data: &[u8]) {
        self.calls.push("nv_store_pair");
    }
    fn nv_erase(&mut self) {
        self.calls.push("nv_erase");
    }
}

impl OtaStorage for Bare {
    fn ota_begin(&mut self, _size: u32) -> bool {
        false
    }
    fn ota_resume(&mut self, _image_len: u32) -> bool {
        false
    }
    fn ota_write(&mut self, _offset: u32, _data: &[u8]) {
        self.calls.push("ota_write");
    }
    fn ota_activate(&mut self) {
        self.calls.push("ota_activate");
    }
}

impl Platform for Bare {
    fn reset_cause(&mut self) -> ResetCause {
        ResetCause::PowerOn
    }
    fn counters(&mut self) -> HalCounters {
        HalCounters::default()
    }
}

impl Retain for Bare {
    fn retain(&mut self, _data: &[u8]) {
        self.calls.push("retain");
    }
    fn retained(&mut self, _buf: &mut [u8]) -> Option<usize> {
        None
    }
}

impl BlackBoxStore for Bare {
    fn black_box(&mut self) -> Option<&mut zigbee::BlackBox> {
        None
    }

    fn black_box_ref(&self) -> Option<&zigbee::BlackBox> {
        None
    }
}

impl ZclObserver for Bare {
    fn zcl_received(&mut self, _src: u16, _cluster: u16, _cmd: u8, _frame_control: u8, _lqi: u8, _rssi: i8) {
        self.calls.push("zcl_received");
    }
}

fn engine<H: Hal>(_hal: &H) -> Option<zigbee::aes::Engine> {
    H::AES
}

#[test]
fn a_platform_that_names_no_aes_engine_gets_the_one_in_software() {
    assert!(engine(&Bare::default()).is_none());
}

#[test]
fn a_platform_without_a_trace_sink_drops_what_the_stack_traces() {
    let mut h = Bare::default();
    h.trace(Trace::default());
    assert!(h.calls.is_empty());
    assert_eq!(h.now, 0);
}

#[test]
fn a_hal_made_of_every_part_is_one_the_stack_runs_on() {
    let mut stack = Stack::new(Bare::default(), crate::sim::IDENTITY);
    for _ in 0..1000 {
        stack.poll();
    }
    assert!(!stack.is_joined(), "nobody answered");
    assert!(stack.hal.now >= 1000, "the stack read the clock on every turn");
    assert!(stack.hal.calls.contains(&"set_channel"), "{:?}", stack.hal.calls);
    assert!(stack.hal.calls.contains(&"transmit"), "it looked for a network: {:?}", stack.hal.calls);
}

#[test]
fn the_parts_a_bare_hal_lacks_say_so() {
    let mut h = Bare::default();
    assert_eq!(h.noise_dbm(), None);
    assert_eq!(h.energy_detect(15), 0);
    assert!(!h.ota_begin(1000));
    assert!(!h.ota_resume(1000));
    assert!(h.black_box().is_none());
    assert!(h.black_box_ref().is_none());
    assert_eq!(h.retained(&mut [0u8; 8]), None);
    h.indirect_pending(&[1], &[2]);
    h.poll_children(&[1]);
    h.transmit_at(&[1], 10);
    #[cfg(feature = "sense")]
    h.sense_listen(0x5E55);
    h.nv_store(NvItem::Network.into(), &[1]);
    h.nv_store_pair(NvItem::Network.into(), &[1, 2], NvItem::Counters.into(), &[3]);
    h.nv_erase();
    h.ota_write(0, &[1, 2]);
    h.ota_activate();
    h.retain(&[1]);
    h.zcl_received(1, 6, 0, 0x11, 255, -40);
    let mut expected = vec!["indirect_pending", "poll_children", "transmit_at"];
    if cfg!(feature = "sense") {
        expected.push("sense_listen");
    }
    expected.extend(["nv_store", "nv_store_pair", "nv_erase", "ota_write", "ota_activate", "retain", "zcl_received"]);
    assert_eq!(h.calls, expected);
    assert_eq!((h.ieee(), h.random(), h.tx_attempts(), h.reset_cause(), h.counters()), (1, 4, 1, ResetCause::PowerOn, HalCounters::default()));
    h.set_filter(0xFFFF, 0xFFFE);
    assert_eq!(h.calls.last(), Some(&"set_filter"));
}
