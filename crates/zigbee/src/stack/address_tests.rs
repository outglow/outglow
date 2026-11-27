extern crate std;
use std::vec::Vec;

use super::{Identity, Stack};
use crate::hal::{
    BlackBoxStore, Clock, Entropy, ExtraPanRadio, HalCounters, NoiseRadio, Nv, NvId, OtaStorage, ParentRadio, Platform, Radio, ResetCause, Retain, RxMeta, TimedRadio, TxStatus, ZclObserver,
};

pub(crate) struct Scripted {
    pub random: Vec<u32>,
    pub now: u32,
    pub sent: Vec<Vec<u8>>,
    pub deaf: Vec<u16>,
    pub busy: bool,
    pub attempts: u8,
    pub bx: Option<std::boxed::Box<crate::BlackBox>>,
}

impl Clock for Scripted {
    fn now_ms(&mut self) -> u32 {
        self.now
    }
}

impl Entropy for Scripted {
    fn random(&mut self) -> u32 {
        if self.random.is_empty() {
            7
        } else {
            self.random.remove(0)
        }
    }
}

impl Radio for Scripted {
    fn ieee(&mut self) -> u64 {
        0x00124B0000000042
    }
    fn set_channel(&mut self, _channel: u8) {}
    fn set_filter(&mut self, _pan: u16, _short: u16) {}
    fn transmit(&mut self, mpdu: &[u8]) -> TxStatus {
        self.sent.push(mpdu.to_vec());
        match mpdu.get(5..7) {
            _ if self.busy => TxStatus::ChannelBusy,
            Some(&[lo, hi]) if self.deaf.contains(&u16::from_le_bytes([lo, hi])) => TxStatus::NoAck,
            _ if mpdu.first().is_some_and(|fc| fc & 0x20 != 0) => TxStatus::Acked { frame_pending: true },
            _ => TxStatus::Sent,
        }
    }
    fn receive(&mut self, _buf: &mut [u8; 127]) -> Option<RxMeta> {
        None
    }
    fn tx_attempts(&mut self) -> u8 {
        self.attempts
    }
    fn energy_detect(&mut self, _channel: u8) -> u8 {
        0
    }
}

impl ParentRadio for Scripted {
    fn indirect_pending(&mut self, _short: &[u16], _ext: &[u64]) {}
    fn poll_children(&mut self, _short: &[u16]) {}
}

impl TimedRadio for Scripted {
    fn transmit_at(&mut self, _mpdu: &[u8], _at_us: u32) {}
}

impl NoiseRadio for Scripted {
    fn noise_dbm(&mut self) -> Option<i8> {
        None
    }
}

impl ExtraPanRadio for Scripted {
    fn extra_pan(&mut self, _pan: u16) {}
}

impl Nv for Scripted {
    fn nv_load(&mut self, _item: NvId, _buf: &mut [u8]) -> Option<usize> {
        None
    }
    fn nv_store(&mut self, _item: NvId, _data: &[u8]) {}
    fn nv_store_pair(&mut self, _a: NvId, _a_data: &[u8], _b: NvId, _b_data: &[u8]) {}
    fn nv_erase(&mut self) {}
}

impl OtaStorage for Scripted {
    fn ota_begin(&mut self, _size: u32) -> bool {
        false
    }
    fn ota_resume(&mut self, _image_len: u32) -> bool {
        false
    }
    fn ota_write(&mut self, _offset: u32, _data: &[u8]) {}
    fn ota_activate(&mut self) {}
}

impl Platform for Scripted {
    fn reset_cause(&mut self) -> ResetCause {
        ResetCause::PowerOn
    }
    fn counters(&mut self) -> HalCounters {
        HalCounters::default()
    }
}

impl Retain for Scripted {
    fn retain(&mut self, _data: &[u8]) {}
    fn retained(&mut self, _buf: &mut [u8]) -> Option<usize> {
        None
    }
}

impl BlackBoxStore for Scripted {
    fn black_box(&mut self) -> Option<&mut crate::BlackBox> {
        self.bx.as_deref_mut()
    }

    fn black_box_ref(&self) -> Option<&crate::BlackBox> {
        self.bx.as_deref()
    }
}

impl ZclObserver for Scripted {
    fn zcl_received(&mut self, _src: u16, _cluster: u16, _cmd: u8, _frame_control: u8, _lqi: u8, _rssi: i8) {}
}

impl crate::hal::Hal for Scripted {
    type ParentRadio = crate::hal::Present;
    type TimedRadio = crate::hal::Present;
    type NoiseRadio = crate::hal::Present;
    type SleepyRadio = crate::hal::Absent;
    type ExtraPanRadio = crate::hal::Present;
    type OtaStorage = crate::hal::Present;
    type Retain = crate::hal::Present;
    type BlackBoxStore = crate::hal::Present;
    type ZclObserver = crate::hal::Present;
}

pub(crate) const IDENTITY: Identity = Identity {
    manufacturer: "t",
    model: "t",
    sw_build: "t",
    manufacturer_code: 0x1141,
    app_version: 1,
    hw_version: 1,
    color_temperature: false,
    ct_min: 153,
    ct_max: 454,
    color: false,
    image_type: 0x0390,
    file_version: 1,
    touchlink_master_key: None,
    install_code: None,
    role: match crate::mac::Role::ROUTER {
        Some(router) => router,
        None => crate::mac::Role::EndDevice { rx_on_when_idle: true },
    },
    mains_powered: true,
    ble: false,
};

#[test]
fn the_scripted_hal_has_no_energy_scan_no_timed_transmission_no_image_store_and_no_retained_memory() {
    let mut h = Scripted { random: Vec::new(), now: 0, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None };
    assert_eq!(h.energy_detect(11), 0);
    h.transmit_at(&[1], 10);
    assert!(!h.ota_begin(16));
    assert!(!h.ota_resume(16));
    h.ota_write(0, &[1]);
    h.ota_activate();
    h.retain(&[1]);
    assert_eq!(h.retained(&mut [0; 4]), None);
    assert!(h.sent.is_empty());
}

#[cfg(feature = "parent")]
#[test]
fn a_new_address_is_none_of_those_in_use_and_never_a_reserved_one() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 0, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    s.nib.short = 0x0101;
    s.parent.children[3].used = true;
    s.parent.children[3].short = 0x0202;
    s.parent.children[4].short = 0x0606;
    s.neighbors[2].used = true;
    s.neighbors[2].short = 0x0303;
    s.routing.routes[1].status = super::ROUTE_ACTIVE;
    s.routing.routes[1].dst = 0x0404;
    s.addr_map[0] = (0x00124B0000000099, 0x0505);
    s.addr_map[1] = (0, 0x0707);
    s.hal.random = [0xFFF7, 0x0101, 0x0202, 0x0303, 0x0404, 0x0505, 0xFFF7 + 0x0606].to_vec();
    assert_eq!(s.new_address(), 0x0606, "0, its own, a child's, a neighbour's, a route's and a known address are taken; a free slot's is not");
    s.hal.random = [0x0707].to_vec();
    assert_eq!(s.new_address(), 0x0707, "an address map entry without an extended address holds no address");
    s.hal.random = [0xFFFF + 0xFFF7].to_vec();
    assert!(s.new_address() < 0xFFF7);
}

#[cfg(feature = "parent")]
#[test]
fn after_eight_taken_draws_the_lowest_free_address_is_given() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 0, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    s.nib.short = 0x0001;
    s.parent.children[0].used = true;
    s.parent.children[0].short = 0x0002;
    s.hal.random = [0x0001, 0x0002, 0x0001, 0x0002, 0x0001, 0x0002, 0x0001, 0x0002, 0x0909].to_vec();
    assert_eq!(s.new_address(), 0x0003);
    assert_eq!(s.hal.random, [0x0909].to_vec(), "eight draws and no more");
}

#[test]
fn the_sequence_numbers_start_from_the_bytes_of_one_random_number() {
    let s = Stack::new(Scripted { random: [0x1234_5678].to_vec(), now: 0, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    assert_eq!((s.mac_seq, s.nwk_seq, s.aps_counter, s.zdo_seq), (0x78, 0x56, 0x34, 0x12));
}

#[cfg(feature = "parent")]
#[test]
fn the_network_opens_after_a_join_only_once_the_device_announce_is_out() {
    let mut s = Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY);
    s.state = super::State::Up;
    s.steering = super::join::STEERING_OPEN_DUE;
    s.announce_at = Some(50_000);
    s.core.run_timers(&mut s.app, 1_000);
    assert_eq!((s.steering, s.parent.permit_until), (super::join::STEERING_OPEN_DUE, None));
    s.announce_at = None;
    s.core.run_timers(&mut s.app, 1_000);
    assert_eq!(s.steering, 0);
    assert!(s.parent.permit_until.is_some());
    s.parent.permit_until = None;
    s.core.run_timers(&mut s.app, 1_000);
    assert_eq!(s.parent.permit_until, None, "once");
}
