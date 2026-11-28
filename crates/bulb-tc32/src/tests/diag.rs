use super::*;
use crate::nv;
use crate::sim;
use crate::zb::Tc32Hal;
use zigbee::hal::NvItem;
use zigbee_light::LightStackExt;

fn stack_in(slot: &mut Option<Bulb>) -> &mut Bulb {
    crate::zb::stack_in(slot, Tc32Hal::new())
}

fn at_ms(stack: &mut Bulb, ms: u32) {
    let now = stack.hal.now_ms();
    sim::with(|c| c.tick = c.tick.wrapping_add(ms.wrapping_sub(now).wrapping_mul(16_000)).wrapping_sub(16));
}

#[test]
fn identify_and_light_commands_from_the_page_are_handed_to_the_bulb() {
    let _s = sim::session();
    let mut slot = None;
    let stack = stack_in(&mut slot);
    let mut g = Glue::new();
    let seq = stack.event_seq();
    assert_eq!(g.execute(DiagCommand::Identify, stack), Some(Command::Identify { times: 3 }));
    assert_eq!(stack.event_seq(), seq.wrapping_add(1));
    assert_eq!(stack.event(0).map(|e| e.kind), Some(zigbee::stack::ev::IDENTIFY));
    assert_eq!(g.execute(DiagCommand::Light(Command::On), stack), Some(Command::On));
    assert_eq!(g.execute(DiagCommand::LevelOptions(0x01), stack), None);
    assert_eq!(stack.light_settings().level_options, 0x01);
    assert_eq!(g.execute(DiagCommand::ColorOptions(0x01), stack), None);
    assert_eq!(g.restart, None);
}

#[test]
fn a_restart_from_the_page_comes_500_ms_later_and_keeps_the_network() {
    let _s = sim::session();
    let mut slot = None;
    let stack = stack_in(&mut slot);
    nv::open().store(NvItem::Network as u8, &[1, 2, 3]);
    let mut g = Glue::new();
    g.restart_due(stack);
    at_ms(stack, 1_000);
    assert_eq!(g.execute(DiagCommand::Restart, stack), None);
    assert_eq!(g.refresh_at, 1_000);
    assert_eq!(g.restart, Some((1_500, false)));
    at_ms(stack, 1_499);
    g.restart_due(stack);
    at_ms(stack, 1_500);
    assert!(sim::reboots(|| g.restart_due(stack)));
    let mut buf = [0u8; 4];
    assert_eq!(nv::open().load(NvItem::Network as u8, &mut buf), Some(3));
}

#[test]
fn a_factory_reset_from_the_page_forgets_the_network_and_the_retained_state() {
    let _s = sim::session();
    let mut slot = None;
    let stack = stack_in(&mut slot);
    nv::open().store(NvItem::Network as u8, &[1, 2, 3]);
    let mut g = Glue::new();
    at_ms(stack, 2_000);
    assert_eq!(g.execute(DiagCommand::FactoryReset, stack), None);
    assert_eq!(g.restart, Some((2_500, true)));
    at_ms(stack, 2_499);
    g.restart_due(stack);
    let mut buf = [0u8; 4];
    assert_eq!(nv::open().load(NvItem::Network as u8, &mut buf), Some(3));
    at_ms(stack, 2_500);
    assert!(sim::reboots(|| g.restart_due(stack)));
    assert_eq!(nv::open().load(NvItem::Network as u8, &mut buf), None);
    let mut hal = Tc32Hal::new();
    assert_eq!(zigbee::hal::Retain::retained(&mut hal, &mut buf), Some(0));
}

#[test]
fn frames_heard_are_logged_with_their_time_and_counted() {
    let _s = sim::session();
    let n = FRAMES_IN.get();
    frame(7, 0x1234, 0x0006, 0x01, 0x11, 200, -40);
    assert_eq!(FRAMES_IN.get(), n.wrapping_add(1));
    let before = FRAMES.get();
    frame(9, 0x4321, 0x0008, 0x04, 0x01, 100, -60);
    let mut expect = before;
    expect.push(9, 0x4321, 0x0008, 0x04, 0x01, 100, -60);
    assert_eq!(FRAMES.get().bytes(), expect.bytes());
    assert_eq!(FRAMES_IN.get(), n.wrapping_add(2));
}

pub(crate) fn frames_in() -> u32 {
    FRAMES_IN.get()
}

pub(crate) fn last_frame_time() -> u32 {
    let b = FRAMES.get();
    let bytes = b.bytes();
    u32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]])
}

#[test]
fn the_page_data_is_refreshed_once_a_second_and_what_changed_right_away() {
    let _s = sim::session();
    let mut slot = None;
    let stack = stack_in(&mut slot);
    let mut ble = ble::Ble::new(crate::ble::BleHal::new(), IDENTITY);
    let mut g = Glue::new();
    at_ms(stack, 100);
    g.start(&mut ble, stack);
    assert_eq!(g.refresh_at, 1_100);
    assert_eq!(g.frames_seen, FRAMES_IN.get());
    assert_eq!(g.log_seq, Some(stack.event_seq()));
    at_ms(stack, 1_099);
    frame(1, 2, 3, 4, 5, 6, 7);
    g.refresh(&mut ble, stack);
    assert_eq!(g.refresh_at, 1_100);
    assert_eq!(g.frames_seen, FRAMES_IN.get());
    stack.log_identify();
    g.refresh(&mut ble, stack);
    assert_eq!(g.log_seq, Some(stack.event_seq()));
    at_ms(stack, 1_100);
    g.refresh(&mut ble, stack);
    assert_eq!(g.refresh_at, 2_100);
    at_ms(stack, 2_500);
    g.refresh(&mut ble, stack);
    assert_eq!(g.refresh_at, 3_500);
}

#[test]
fn the_stacks_events_take_the_c_firmwares_codes_where_they_mean_the_same() {
    use zigbee::stack::ev;
use zigbee_light::ble_ev;
    assert_eq!(zigbee_event(ev::START, 1, 7, 11), (1, 1), "start, the reset cause");
    assert_eq!(zigbee_event(ev::UP, 0x1234, 0, 15), (5, 15), "joined, the channel");
    assert_eq!(zigbee_event(ev::LEFT, 0, 0, 15), (6, 0));
    assert_eq!(zigbee_event(ble_ev::CONNECT, 3, 0, 15), (8, 0));
    assert_eq!(zigbee_event(ble_ev::DISCONNECT, 3, 0, 15), (9, 0));
    assert_eq!(zigbee_event(ev::IDENTIFY, 0, 0, 15), (10, 0));
    assert_eq!(zigbee_event(ev::NEIGHBOR_ADDED, 0x1234, 180, 15), (37, 180), "the neighbor's link quality");
    assert_eq!(zigbee_event(ev::TX_FAIL, 0x1234, 0xe9, 15), (50, 0xe9), "the MAC status");
    assert_eq!(zigbee_event(ev::STATUS_RX, 0x0b, 0x1234, 15), (41, 0x0b), "the status code");
    assert_eq!(zigbee_event(ble_ev::LOST, 2, 0, 15), (49, 2));
}

#[test]
fn the_device_page_shows_the_lamps_settings_field_by_field() {
    let s = zigbee_light::LightSettings {
        start_up_on_off: 1,
        start_up_level: 2,
        level_options: 3,
        color_options: Some(4),
        start_up_color_temperature: 5,
        ct_min: 6,
        ct_max: 7,
        global_scene_control: true,
        on_time: 8,
        off_wait_time: 9,
        remaining_tenths: 10,
        min_level: 11,
        max_level: 12,
    };
    let c = config(&s);
    assert_eq!(
        (c.start_up_on_off, c.start_up_level, c.level_options, c.color_options, c.start_up_color_temperature, c.ct_min, c.ct_max),
        (1, 2, 3, Some(4), 5, 6, 7)
    );
    assert_eq!((c.global_scene_control, c.on_time, c.off_wait_time, c.remaining_tenths, c.min_level, c.max_level), (true, 8, 9, 10, 11, 12));
}
