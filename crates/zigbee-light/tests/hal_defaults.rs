use zigbee_light::{LightApp, LightStackExt, NewLightStack};
use static_assertions::{assert_impl_all, assert_not_impl_any};
use zigbee::hal::{
    part, Absent, BlackBoxStore, Clock, Entropy, ExtraPanRadio, Hal, HalCounters, NoiseRadio, Nv, NvId, OtaStorage, ParentRadio, Platform, Present, Radio, ResetCause, Retain, RxMeta,
    SleepyRadio, TimedRadio, TxStatus, ZclObserver,
};
use zigbee::mac::Role;
use zigbee::stack::State;
use zigbee::Stack;

use crate::sim::{Air, Coord, SimHal, IDENTITY};

const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };

struct EndDevice {
    sim: SimHal,
    receiver: Vec<bool>,
}

impl Clock for EndDevice {
    fn now_ms(&mut self) -> u32 {
        self.sim.now_ms()
    }
}

impl Entropy for EndDevice {
    fn random(&mut self) -> u32 {
        self.sim.random()
    }
}

impl Radio for EndDevice {
    fn ieee(&mut self) -> u64 {
        self.sim.ieee()
    }
    fn set_channel(&mut self, channel: u8) {
        self.sim.set_channel(channel)
    }
    fn set_filter(&mut self, pan: u16, short: u16) {
        self.sim.set_filter(pan, short)
    }
    fn transmit(&mut self, mpdu: &[u8]) -> TxStatus {
        self.sim.transmit(mpdu)
    }
    fn receive(&mut self, buf: &mut [u8; 127]) -> Option<RxMeta> {
        self.sim.receive(buf)
    }
    fn tx_attempts(&mut self) -> u8 {
        self.sim.tx_attempts()
    }
    fn energy_detect(&mut self, channel: u8) -> u8 {
        self.sim.energy_detect(channel)
    }
}

impl SleepyRadio for EndDevice {
    fn receiver(&mut self, on: bool) {
        self.receiver.push(on);
        self.sim.receiver(on)
    }
}

impl Nv for EndDevice {
    fn nv_load(&mut self, item: NvId, buf: &mut [u8]) -> Option<usize> {
        self.sim.nv_load(item, buf)
    }
    fn nv_store(&mut self, item: NvId, data: &[u8]) {
        self.sim.nv_store(item, data)
    }
    fn nv_store_pair(&mut self, a: NvId, a_data: &[u8], b: NvId, b_data: &[u8]) {
        self.sim.nv_store_pair(a, a_data, b, b_data)
    }
    fn nv_erase(&mut self) {
        self.sim.nv_erase()
    }
}

impl Platform for EndDevice {
    const ROLE: Option<Role> = Some(SLEEPY);

    fn reset_cause(&mut self) -> ResetCause {
        ResetCause::PowerOn
    }
    fn counters(&mut self) -> HalCounters {
        HalCounters::default()
    }
}

impl Hal for EndDevice {
    type ParentRadio = Absent;
    type TimedRadio = Absent;
    type NoiseRadio = Absent;
    type SleepyRadio = Present;
    type ExtraPanRadio = Absent;
    type OtaStorage = Absent;
    type Retain = Absent;
    type BlackBoxStore = Absent;
    type ZclObserver = Absent;
}

assert_not_impl_any!(EndDevice: ParentRadio, TimedRadio, NoiseRadio, ExtraPanRadio, OtaStorage, Retain, BlackBoxStore, ZclObserver);
assert_not_impl_any!(Present: part::ParentRadio<EndDevice>, part::TimedRadio<EndDevice>, part::NoiseRadio<EndDevice>, part::OtaStorage<EndDevice>);
assert_not_impl_any!(Present: part::ExtraPanRadio<EndDevice>, part::Retain<EndDevice>, part::BlackBoxStore<EndDevice>, part::ZclObserver<EndDevice>);
assert_impl_all!(Present: part::SleepyRadio<EndDevice>, part::ParentRadio<SimHal>, part::TimedRadio<SimHal>, part::OtaStorage<SimHal>, part::NoiseRadio<SimHal>);
assert_impl_all!(Absent: part::ParentRadio<EndDevice>, part::TimedRadio<EndDevice>, part::NoiseRadio<EndDevice>, part::OtaStorage<EndDevice>, part::SleepyRadio<SimHal>);

fn end_device(air: &crate::sim::Shared) -> Stack<EndDevice, LightApp> {
    let id = air.borrow_mut().add_port(0x00124B00_0000_0E01);
    let sim = SimHal { air: air.clone(), id, bx: Box::new(zigbee::BlackBox::EMPTY) };
    Stack::new(EndDevice { sim, receiver: vec![] }, zigbee_light::Identity { role: SLEEPY, mains_powered: false, ..IDENTITY })
}

fn run(air: &crate::sim::Shared, coord: &mut Coord, stack: &mut Stack<EndDevice, LightApp>, ms: u32) {
    for _ in 0..ms {
        air.borrow_mut().now += 1;
        coord.poll();
        stack.poll();
    }
}

#[test]
fn an_end_device_joins_on_a_hal_without_the_parts_of_a_router() {
    let air = Air::new();
    air.borrow_mut().now = 1_000;
    let mut coord = Coord::new(&air);
    let mut stack = end_device(&air);
    air.borrow_mut().link(stack.hal.sim.id, coord.id, 255);
    let ext = stack.hal.sim.ieee();
    for _ in 0..20 {
        run(&air, &mut coord, &mut stack, 1_000);
        if stack.state() == State::Up && coord.devices.iter().any(|d| d.ext == ext && d.announced) {
            break;
        }
    }
    assert_eq!(stack.state(), State::Up);
    let d = coord.devices.iter().find(|d| d.ext == ext).unwrap();
    assert_eq!((d.short, d.announced), (stack.short_address(), true));
    let switched = &stack.hal.receiver;
    match cfg!(feature = "sleepy") {
        false => assert!(switched.is_empty(), "the stack does not switch the receiver: {switched:?}"),
        true => assert_eq!(switched.last(), Some(&false), "on for each poll of the parent and off after it, off at last: {switched:?}"),
    }
}

#[test]
fn a_hal_that_fixes_the_role_is_the_role_the_stack_plays_whatever_its_node_says() {
    assert_eq!((<SimHal as Platform>::ROLE, <EndDevice as Platform>::ROLE), (None, Some(SLEEPY)));
    let air = Air::new();
    let id = air.borrow_mut().add_port(0x00124B00_0000_0E02);
    let sim = SimHal { air: air.clone(), id, bx: Box::new(zigbee::BlackBox::EMPTY) };
    let listening = Role::EndDevice { rx_on_when_idle: true };
    let stack = Stack::new(EndDevice { sim, receiver: vec![] }, zigbee_light::Identity { role: listening, mains_powered: false, ..IDENTITY });
    assert_eq!(stack.role(), SLEEPY);
    let id = air.borrow_mut().add_port(0x00124B00_0000_0E03);
    let free = Stack::new(SimHal { air: air.clone(), id, bx: Box::new(zigbee::BlackBox::EMPTY) }, zigbee_light::Identity { role: listening, ..IDENTITY });
    assert_eq!(free.role(), listening);
}

fn parts<H: Hal>(h: &mut H) -> (bool, bool, Option<i8>, bool, Option<usize>, Option<u32>, bool, bool, Option<usize>) {
    assert!(!h.ota_busy(), "no transfer of another kind holds the storage");
    let (begun, resumed) = (h.ota_begin(1000), h.ota_resume(1000));
    h.indirect_pending(&[1], &[2]);
    h.poll_children(&[1]);
    h.transmit_at(&[1], 10);
    h.extra_pan(0x5E55);
    h.ota_write(0, &[1, 2]);
    h.ota_activate();
    h.retain(&[1]);
    h.hibernate(&[7, 7]);
    h.zcl_received(1, 6, 0, 0x11, 255, -40);
    let mut buf = [0u8; 8];
    (begun, resumed, h.noise_dbm(), h.measures_noise(), h.retained(&mut buf), h.retain_every_ms(), h.black_box().is_none(), h.black_box_ref().is_none(), h.hibernated(&mut buf))
}

#[test]
fn what_the_stack_gets_from_a_part_that_is_absent() {
    let air = Air::new();
    let mut stack = end_device(&air);
    let sent = air.borrow().log.len();
    assert_eq!(parts(&mut stack.hal), (false, false, None, false, None, None, true, true, None), "nothing retained, nothing hibernated: nothing is kept and nothing comes back (docs/retain.md)");
    let air = air.borrow();
    let port = &air.ports[stack.hal.sim.id];
    assert_eq!((air.log.len(), &port.pending, &port.poll_children, port.probe_pan), (sent, &(vec![], vec![]), &None, 0xFFFF));
    assert_eq!((port.staging.len(), port.activated, port.retained.as_ref(), port.zcl_received.len()), (0, false, None, 0));
    assert_eq!((port.hibernated.as_ref(), port.hibernates), (None, 0));
}

#[test]
fn a_part_that_is_present_is_called() {
    let air = Air::new();
    let mut stack = end_device(&air);
    stack.hal.receiver(false);
    assert!(!air.borrow().ports[stack.hal.sim.id].rx_on);
    let mut sim = SimHal { air: air.clone(), id: stack.hal.sim.id, bx: Box::new(zigbee::BlackBox::EMPTY) };
    air.borrow_mut().ports[sim.id].noise = Some(-90);
    assert_eq!(parts(&mut sim), (true, true, Some(-90), true, Some(1), Some(1_000), false, false, Some(2)));
    let air = air.borrow();
    let port = &air.ports[sim.id];
    assert_eq!((&port.pending, &port.poll_children, port.probe_pan, port.activated), (&(vec![1], vec![2]), &Some(vec![1]), 0x5E55, true));
    assert_eq!(port.zcl_received, [(1, 6, 0, 0x11, 255, -40)]);
}
