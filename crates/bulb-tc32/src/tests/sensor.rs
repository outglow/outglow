use super::*;
use crate::sim;
use crate::zb::Tc32Hal;
use std::cell::Cell;
use std::rc::Rc;
use zigbee::stack::Stack;

struct StandIn;

impl StandIn {
    const MILLIVOLTS: u16 = 2_800;
}

impl BatteryVoltage for StandIn {
    const PROFILE: BatteryProfile = TWO_AA;

    fn millivolts(&mut self) -> Option<u16> {
        Some(StandIn::MILLIVOLTS)
    }
}

impl Indicator for StandIn {}

struct Probe(Rc<Cell<Option<u16>>>);

impl Indicator for Probe {}

impl BatteryVoltage for Probe {
    const PROFILE: BatteryProfile = BatteryProfile { size: size::OTHER, quantity: 1, rated_100mv: 30, empty_mv: 2_200, full_mv: 3_000 };

    fn millivolts(&mut self) -> Option<u16> {
        self.0.get()
    }
}

fn read<B: BatteryVoltage + Indicator>(stack: &mut Stack<Tc32Hal, Sensor<B>>, cluster: u16, id: u16) -> Vec<u8> {
    stack.with_app(|app, cx| {
        let mut out = Long::new();
        app.read(cx, Attr { ep: EP, cluster, id, mfr: None }, &mut out);
        out.as_slice().to_vec()
    })
}

fn listed<B: BatteryVoltage + Indicator>(s: &Sensor<B>, ep: u8, cluster: u16, mfr: Option<u16>) -> Vec<(u16, u8, bool, bool)> {
    let mut seen = vec![];
    s.attributes(ep, cluster, mfr, &mut |id, info| seen.push((id, info.ty, info.reportable, info.writable)));
    seen
}

fn stand_in() -> Stack<Tc32Hal, Sensor<StandIn>> {
    crate::tests::reset_statics();
    Stack::with(hal(), NODE, |now| Sensor::new(now, StandIn))
}

fn probed(mv: &Rc<Cell<Option<u16>>>) -> Stack<Tc32Hal, Sensor<Probe>> {
    crate::tests::reset_statics();
    let mv = mv.clone();
    Stack::with(hal(), NODE, move |now| Sensor::new(now, Probe(mv)))
}

#[test]
fn the_next_deadline_is_the_sample_or_the_end_of_its_conversion_and_none_off_a_network() {
    let mut s = Sensor::new(1_000, StandIn);
    assert_eq!(s.next_deadline(0, false), None);
    assert_eq!(s.next_deadline(0, true), Some(1_000 + SAMPLE_MS));
    s.ready_at = Some(77);
    assert_eq!(s.next_deadline(0, true), Some(77));
}

#[test]
fn a_press_raises_the_value_a_timer_wake_does_not_and_off_a_network_nothing_is_sampled() {
    let _s = sim::session();
    let mut stack = stand_in();
    stack.with_app(|app, cx| {
        app.woke(cx, Wake::Timer);
        assert_eq!(app.temperature.value(), Some(FIRST));
        app.woke(cx, Wake::Input(1));
        assert_eq!(app.temperature.value(), Some(FIRST + PRESS_STEP));
        let at = app.sample_at;
        app.tick(cx, at);
        assert_eq!((app.temperature.value(), app.ready_at, app.sample_at), (Some(FIRST + PRESS_STEP), None, at), "off a network nothing is sampled");
    });
    assert_eq!(read(&mut stack, TEMPERATURE, MEASURED), (FIRST + PRESS_STEP).to_le_bytes());
}

#[test]
fn the_sensor_is_a_sleepy_end_device_with_basic_identify_power_configuration_temperature_and_poll_control_on_one_endpoint() {
    assert_eq!((NODE.role, NODE.mains_powered, NODE.model), (Role::EndDevice { rx_on_when_idle: false }, false, "outglow-sensor"));
    assert_eq!(<Tc32Hal as zigbee::hal::Platform>::ROLE, Some(NODE.role));
    let _s = sim::session();
    assert_eq!(stand_in().role(), NODE.role);
    let s = Sensor::new(0, StandIn);
    let ep = s.endpoint(0).unwrap();
    assert_eq!((ep.id, ep.profile, ep.device_id, ep.in_clusters, ep.out_clusters), (EP, 0x0104, 0x0302, &[0x0000, 0x0003, 0x0001, 0x0402, 0x0020][..], if cfg!(feature = "sensor-ota") { &[0x0019][..] } else { &[][..] }));
    assert!(s.endpoint(1).is_none());
    assert_eq!(listed(&s, EP, TEMPERATURE, None), [(MEASURED, 0x29, true, false), (MIN_MEASURED, 0x29, false, false), (MAX_MEASURED, 0x29, false, false), (0xFFFD, 0x21, false, false)]);
    assert!(listed(&s, EP, TEMPERATURE, Some(0x1141)).is_empty() && listed(&s, 2, TEMPERATURE, None).is_empty() && listed(&s, EP, 0x0006, None).is_empty());
    let power: Vec<u16> = listed(&s, EP, POWER, None).iter().map(|a| a.0).collect();
    assert_eq!(power, pc::ATTRIBUTES.map(|a| a.0));
    let basic: Vec<u16> = listed(&s, EP, BASIC, None).iter().map(|a| a.0).collect();
    assert_eq!(basic, basic::ATTRIBUTES.map(|a| a.0));
    let polling: Vec<u16> = listed(&s, EP, POLL, None).iter().map(|a| a.0).collect();
    assert_eq!(polling, poll::ATTRIBUTES.map(|a| a.0));
}

#[test]
fn poll_control_starts_from_table_3_132_within_the_sensor_limits_and_sets_the_core_s_rate() {
    let _s = sim::session();
    let mut stack = stand_in();
    assert_eq!(stack.app().poll.intervals(), poll::Intervals::DEFAULT);
    assert_eq!(read(&mut stack, POLL, poll::CHECK_IN_INTERVAL), 0x3840u32.to_le_bytes(), "an hour");
    assert_eq!(read(&mut stack, POLL, poll::CHECK_IN_INTERVAL_MIN), 240u32.to_le_bytes(), "a minute at least");
    assert_eq!(read(&mut stack, POLL, poll::LONG_POLL_INTERVAL_MIN), 20u32.to_le_bytes(), "no faster than the 5 s of the default");
    assert_eq!(read(&mut stack, POLL, poll::FAST_POLL_TIMEOUT_MAX), 480u16.to_le_bytes(), "two minutes of fast polling at most");
    assert_eq!(stack.poll_interval(0), Some(5_000));
    let check_in = Attr { ep: EP, cluster: POLL, id: poll::CHECK_IN_INTERVAL, mfr: None };
    assert_eq!(stack.app().check(check_in, &239u32.to_le_bytes()), Status::INVALID_VALUE);
    assert_eq!(stack.app().check(Attr { id: poll::LONG_POLL_INTERVAL, ..check_in }, &20u32.to_le_bytes()), Status::READ_ONLY);
    assert_eq!(stack.app().next_deadline(0, true), Some(stack.app().sample_at), "no binding of Poll Control: only the sample");
}

#[test]
fn a_written_check_in_interval_is_kept_in_nv_and_reset_to_defaults_forgets_it() {
    let _s = sim::session();
    let mut stack = stand_in();
    let check_in = Attr { ep: EP, cluster: POLL, id: poll::CHECK_IN_INTERVAL, mfr: None };
    stack.with_app(|app, cx| app.write(cx, check_in, &240u32.to_le_bytes()));
    let mut stack = stand_in();
    assert_eq!(stack.app().poll.intervals().check_in_qs, 240, "taken back at the start");
    assert_eq!(read(&mut stack, POLL, poll::CHECK_IN_INTERVAL), 240u32.to_le_bytes());
    stack.with_app(|app, cx| app.reset_to_defaults(cx));
    assert_eq!(stack.app().poll.intervals(), poll::Intervals::DEFAULT);
    let stack = stand_in();
    assert_eq!(stack.app().poll.intervals(), poll::Intervals::DEFAULT, "the defaults stored");
}

#[test]
fn basic_says_battery_and_the_temperature_has_no_known_limits() {
    let _s = sim::session();
    let mut stack = stand_in();
    assert_eq!(stack.basic().map(|b| b.power_source_value()), Some(0x03));
    assert_eq!(read(&mut stack, BASIC, 0x0007), [0x03]);
    assert_eq!(read(&mut stack, BASIC, 0x0005), b"\x0eoutglow-sensor");
    assert_eq!(read(&mut stack, TEMPERATURE, MIN_MEASURED), [0x00, 0x80]);
    assert_eq!(read(&mut stack, TEMPERATURE, MAX_MEASURED), [0x00, 0x80]);
    assert_eq!(read(&mut stack, TEMPERATURE, CLUSTER_REVISION), TEMPERATURE_REVISION.to_le_bytes());
    assert_eq!(stack.app().check(Attr { ep: EP, cluster: BASIC, id: 0x0010, mfr: None }, b"\x00"), Status::READ_ONLY);
}

#[test]
fn the_stand_in_battery_is_measured_at_the_start_and_reads_as_two_aa_cells_at_80_percent() {
    let _s = sim::session();
    let mut stack = stand_in();
    assert_eq!(stack.app().battery.millivolts(), Some(StandIn::MILLIVOLTS));
    assert_eq!(read(&mut stack, POWER, pc::BATTERY_VOLTAGE), [28]);
    assert_eq!(read(&mut stack, POWER, pc::BATTERY_PERCENTAGE_REMAINING), [160]);
    assert_eq!(read(&mut stack, POWER, pc::BATTERY_SIZE), [size::AA]);
    assert_eq!(read(&mut stack, POWER, pc::BATTERY_QUANTITY), [2]);
}

fn supply(code: &Rc<Cell<u16>>) {
    let code = code.clone();
    sim::with(|c| {
        c.on(move |c, op| {
            if op == sim::Op::W8(crate::reg::ANA_ADDR, 0xf7) {
                c.set_analog(0xf7, code.get() as u8);
                c.set_analog(0xf8, 0x80 | (code.get() >> 8) as u8);
            }
        })
    });
}

#[test]
fn on_the_t_zigbee_the_battery_is_the_supply_read_from_pb6_one_li_ion_cell_behind_the_3v3_regulator() {
    let _s = sim::session();
    let code = Rc::new(Cell::new(2_876));
    supply(&code);
    crate::tests::reset_statics();
    let mut stack = Stack::with(hal(), NODE, |now| Sensor::new(now, TZigbee));
    assert_eq!(TZigbee::SENSE, Sense { pin: Pin { port: 1, bit: 6 }, input: 7 });
    assert_eq!(stack.app().battery.millivolts(), Some(3_300), "measured at the start");
    assert_eq!(read(&mut stack, POWER, pc::BATTERY_VOLTAGE), [33]);
    assert_eq!(read(&mut stack, POWER, pc::BATTERY_PERCENTAGE_REMAINING), [200], "regulated: as full as the chip can tell");
    assert_eq!(read(&mut stack, POWER, pc::BATTERY_SIZE), [size::OTHER]);
    assert_eq!(read(&mut stack, POWER, pc::BATTERY_QUANTITY), [1]);
    assert_eq!(read(&mut stack, POWER, pc::BATTERY_RATED_VOLTAGE), [37]);
    code.set(2_702);
    stack.with_app(|app, cx| app.restore(cx, false));
    assert_eq!(stack.app().battery.millivolts(), Some(3_100), "the cell below the regulator's dropout");
    assert_eq!(read(&mut stack, POWER, pc::BATTERY_VOLTAGE), [31]);
    assert_eq!(read(&mut stack, POWER, pc::BATTERY_PERCENTAGE_REMAINING), [66]);
    let pb = crate::reg::gpio(1);
    assert_eq!(sim::with(|c| (c.peek8(pb + 2) & 0x40, c.peek8(pb + 3) & 0x40, c.analog(0xfc))), (0x40, 0, 0xe5), "PB6 an input and low again, the ADC off");
}

#[test]
fn the_power_descriptor_is_the_board_s_battery_at_the_level_of_its_last_percentage() {
    let _s = sim::session();
    let code = Rc::new(Cell::new(2_876));
    let mut stack = on_the_board(&code);
    let node = NODE;
    assert_eq!(stack.app().power_descriptor(&node).encode(), 0xC220, "R22 2.3.2.4: synchronized with the receiver, a rechargeable battery the only and current source, full");
    code.set(2_702);
    stack.with_app(|app, cx| app.restore(cx, false));
    assert_eq!(stack.app().power_descriptor(&node).encode(), 0x4220, "33 % of the profile's range is the nearest step to a third, 0b0100");
    let stand_in = Sensor::new(0, StandIn);
    assert_eq!(stand_in.power_descriptor(&node), PowerDescriptor { mode: 0, sources: PowerDescriptor::DISPOSABLE, current: PowerDescriptor::DISPOSABLE, level: PowerDescriptor::FULL }, "nothing measured yet: full");
}

#[test]
fn the_battery_reads_as_unknown_while_the_board_gives_no_reading_and_off_a_network_no_conversion_measures_it() {
    let _s = sim::session();
    let mv = Rc::new(Cell::new(None));
    let mut stack = probed(&mv);
    assert_eq!(read(&mut stack, POWER, pc::BATTERY_PERCENTAGE_REMAINING), [pc::UNKNOWN], "nothing measured yet");
    mv.set(Some(2_600));
    stack.with_app(|app, cx| {
        let at = app.sample_at;
        app.ready_at = Some(at);
        app.tick(cx, at);
    });
    assert_eq!(stack.app().battery.millivolts(), None, "off a network the conversion is not taken");
    assert_eq!(stack.app().temperature.value(), Some(FIRST));
}

#[test]
fn the_reports_by_default_are_the_temperature_on_a_change_of_one_hundredth_the_percentage_and_the_alarm_state_all_announced() {
    let s = Sensor::new(0, StandIn);
    let defaults: Vec<(Attr, u16, u16, u32)> = s.default_reports().iter().map(|d| (d.at, d.min_s, d.max_s, d.change)).collect();
    assert_eq!(defaults, [(MEASURED_AT, 0, 3600, 1), (PERCENTAGE_AT, 3600, 43200, 2), (ALARM_STATE_AT, 0, 0, 0)]);
    for d in s.default_reports() {
        assert!(s.announces(d.at), "{:?}", d.at);
        assert!(listed(&s, d.at.ep, d.at.cluster, None).iter().any(|a| a.0 == d.at.id && a.2), "{:?} is listed reportable", d.at);
    }
    assert!(s.announces(Attr { id: pc::BATTERY_VOLTAGE, ..PERCENTAGE_AT }));
    assert!(!s.announces(Attr { id: MIN_MEASURED, ..MEASURED_AT }) && !s.announces(Attr { ep: 2, ..MEASURED_AT }));
}

#[test]
fn a_written_threshold_is_kept_in_nv_and_comes_back_at_the_next_start_and_reset_to_defaults_forgets_it() {
    let _s = sim::session();
    let mv = Rc::new(Cell::new(Some(2_500)));
    let mut stack = probed(&mv);
    let mask = Attr { id: pc::BATTERY_ALARM_MASK, ..PERCENTAGE_AT };
    let min = Attr { id: pc::BATTERY_VOLTAGE_MIN_THRESHOLD, ..PERCENTAGE_AT };
    assert_eq!(stack.app().check(min, &[0x10]), Status::SUCCESS);
    stack.with_app(|app, cx| {
        app.write(cx, mask, &[0x01]);
        app.write(cx, min, &[26]);
    });
    assert_eq!(stack.app().battery.alarm_state(), 1, "2.5 V is below the 2.6 V threshold");
    drop(stack);
    mv.set(Some(2_700));
    let mut stack = probed(&mv);
    assert_eq!((stack.app().battery.alarm_mask(), stack.app().battery.thresholds().0), (0x01, 26));
    assert_eq!(stack.app().battery.alarm_state(), 0, "measured again at the start, above the threshold");
    assert_eq!(read(&mut stack, POWER, pc::BATTERY_VOLTAGE), [27]);
    stack.with_app(|app, cx| app.reset_to_defaults(cx));
    assert_eq!((stack.app().battery.alarm_mask(), stack.app().battery.thresholds().0, stack.app().battery.millivolts()), (0, 0, Some(2_700)));
    drop(stack);
    let stack = probed(&mv);
    assert_eq!(stack.app().battery.alarm_mask(), 0);
}

const SUPPLY_3V3: u16 = 2_876;
const SUPPLY_2V3: u16 = 2_005;
const SUPPLY_2V1: u16 = 1_830;
const SUPPLY_1V9: u16 = 1_656;

fn on_the_board(code: &Rc<Cell<u16>>) -> Stack<Tc32Hal, Sensor<TZigbee>> {
    supply(code);
    crate::tests::reset_statics();
    Stack::with(hal(), NODE, |now| Sensor::new(now, TZigbee))
}

fn record<B: BatteryVoltage + Indicator>(stack: &mut Stack<Tc32Hal, Sensor<B>>, item: AppItem) -> Option<Vec<u8>> {
    stack.with_app(|_, cx| {
        let mut buf = [0u8; 160];
        cx.nv_load(item, &mut buf).map(|n| buf[..n].to_vec())
    })
}

#[test]
fn the_flash_supply_gate_closes_below_2_0_v_and_opens_again_above_2_2_v() {
    let mut gate = FlashSupply::new();
    assert!(gate.ready(None), "open at the start without a reading");
    assert!(gate.ready(Some(FLASH_STOP_MV)), "2.0 V still writes");
    assert!(!gate.ready(Some(FLASH_STOP_MV - 1)));
    assert!(!gate.ready(None), "no reading: as it was");
    assert!(!gate.ready(Some(FLASH_STOP_MV + 100)), "between the two: still closed");
    assert!(!gate.ready(Some(FLASH_RESUME_MV)));
    assert!(gate.ready(Some(FLASH_RESUME_MV + 1)));
    assert!(gate.ready(Some(FLASH_STOP_MV + 100)), "between the two: still open");
}

#[test]
fn a_setting_written_while_the_supply_is_below_2_v_is_stored_once_it_is_back_above_2_2_v() {
    let _s = sim::session();
    let code = Rc::new(Cell::new(SUPPLY_3V3));
    let mut stack = on_the_board(&code);
    let mask = Attr { id: pc::BATTERY_ALARM_MASK, ..PERCENTAGE_AT };
    code.set(SUPPLY_1V9);
    assert!(!zigbee::hal::Nv::nv_ready(&mut stack.hal), "1.9 V: no flash write");
    stack.with_app(|app, cx| app.write(cx, mask, &[0x01]));
    assert_eq!((stack.app().unsaved, record(&mut stack, RECORD)), (BATTERY_UNSAVED, None), "kept for later, nothing stored");
    code.set(SUPPLY_2V1);
    stack.with_app(|app, cx| app.tick(cx, 1));
    assert_eq!(stack.app().unsaved, BATTERY_UNSAVED, "2.1 V: below the 2.2 V the gate opens at");
    code.set(SUPPLY_2V3);
    stack.with_app(|app, cx| app.tick(cx, 2));
    assert_eq!(stack.app().unsaved, 0);
    assert_eq!(record(&mut stack, RECORD), Some(stack.app().battery.record().to_vec()), "stored at the next tick");
}

#[test]
fn the_sensor_s_log_is_formatted_at_the_start_and_compacted_only_by_its_housekeeping_with_the_supply_up() {
    use zigbee::hal::Nv as _;
    let _s = sim::session();
    let code = Rc::new(Cell::new(SUPPLY_3V3));
    let mut stack = on_the_board(&code);
    assert!(record(&mut stack, RECORD).is_none() && stack.hal.nv_fits(2, 20), "a blank log formatted before the stack starts: the start's counters fit without an erase");
    let item = RECORD.id();
    let mut n = 0u8;
    while stack.hal.nv_fits(1, 150) {
        stack.hal.nv_store(item, &[n; 150]);
        n = n.wrapping_add(1);
    }
    let erases = crate::flash::ERASES.get();
    code.set(SUPPLY_1V9);
    stack.hal.nv_housekeep();
    assert!(!stack.hal.nv_fits(1, 150) && crate::flash::ERASES.get() == erases, "no compaction below 2 V");
    code.set(SUPPLY_2V3);
    stack.hal.nv_housekeep();
    assert!(stack.hal.nv_fits(1, 150), "room after the compaction");
    assert!(crate::flash::ERASES.get() <= erases + 1, "one sector erased at most");
    assert_eq!(record(&mut stack, RECORD), Some(vec![n.wrapping_sub(1); 150]), "the newest record kept");
    let erases = crate::flash::ERASES.get();
    stack.hal.nv_housekeep();
    assert_eq!(crate::flash::ERASES.get(), erases, "nothing to do the next time");
}

const PA: usize = 0x580;
const GREEN: u8 = 0x01;
const PA0_PULL: u8 = 0x0e;

fn green_led() -> (bool, bool, bool, u8) {
    sim::with(|c| (c.peek8(PA + 6) & GREEN != 0, c.peek8(PA + 2) & GREEN == 0, c.peek8(PA + 3) & GREEN != 0, c.analog(PA0_PULL) & 0b11))
}

#[test]
fn on_the_t_zigbee_identifying_lights_the_green_led_held_through_sleep_by_its_pull_up_and_its_end_puts_it_out() {
    let _s = sim::session();
    let code = Rc::new(Cell::new(SUPPLY_3V3));
    let mut stack = on_the_board(&code);
    sim::with(|c| c.set_analog(PA0_PULL, 0b1000));
    stack.with_app(|app, cx| app.event(cx, Event::Identify { ep: EP, seconds: 5 }));
    assert_eq!(green_led(), (true, true, true, 0b11), "PA0 a GPIO output, high, with the 10 k pull-up that deep retention keeps");
    assert_eq!(sim::with(|c| c.analog(PA0_PULL)) & !0b11, 0b1000, "the pull of PA1, the input beside it, untouched");
    sim::with(|c| c.poke8(PA + 3, 0));
    stack.with_app(|app, cx| {
        cx.identify(EP, 5);
        app.woke(cx, Wake::Timer);
    });
    assert!(green_led().2, "driven again at a wake while identifying");
    stack.with_app(|app, cx| app.event(cx, Event::Identify { ep: EP, seconds: 0 }));
    assert_eq!(green_led(), (true, true, false, 0b00), "off: low, no pull");
    sim::with(|c| c.poke8(PA + 3, GREEN));
    stack.with_app(|app, cx| {
        cx.identify(EP, 0);
        app.woke(cx, Wake::Timer);
    });
    assert!(green_led().2, "not touched at a wake while not identifying");
}

#[test]
fn a_held_output_is_a_gpio_driven_at_its_level_with_the_pull_that_deep_retention_keeps_and_the_pulls_beside_it_untouched() {
    let _s = sim::session();
    let pd7 = Pin { port: 3, bit: 7 };
    let gpio = crate::reg::gpio(pd7.port);
    sim::with(|c| {
        c.poke8(gpio + 1, 0xff);
        c.poke8(gpio + 2, 0xff);
        c.set_analog(0x15, 0x6a);
    });
    let state = || sim::with(|c| [c.peek8(gpio + 6), c.peek8(gpio + 1), c.peek8(gpio + 2), c.peek8(gpio + 3), c.analog(0x15)]);
    crate::sleep::held_output(pd7, true);
    assert_eq!(state(), [0x80, 0x7f, 0x7f, 0x80, 0xea], "PD7 a GPIO, its input off, its output on and high, the 10 k pull-up in the top two bits of 0x15");
    crate::sleep::held_output(pd7, false);
    assert_eq!(state(), [0x80, 0x7f, 0x7f, 0x00, 0x2a], "low, without a pull; the pulls of PD4 to PD6 as they were");
}

#[test]
fn a_battery_setting_stores_the_battery_record_alone_and_a_poll_setting_the_poll_record_alone() {
    {
        let _s = sim::session();
        let mut stack = stand_in();
        stack.with_app(|app, cx| app.write(cx, Attr { id: pc::BATTERY_ALARM_MASK, ..PERCENTAGE_AT }, &[0x01]));
        assert_eq!((stack.app().unsaved, record(&mut stack, RECORD), record(&mut stack, POLL_RECORD)), (0, Some(stack.app().battery.record().to_vec()), None));
    }
    let _s = sim::session();
    let mut stack = stand_in();
    stack.with_app(|app, cx| app.write(cx, Attr { ep: EP, cluster: POLL, id: poll::CHECK_IN_INTERVAL, mfr: None }, &240u32.to_le_bytes()));
    assert_eq!((stack.app().unsaved, record(&mut stack, POLL_RECORD), record(&mut stack, RECORD)), (0, Some(stack.app().poll.record().to_vec()), None));
}

#[test]
fn a_poll_control_command_that_changes_the_intervals_stores_them_one_that_does_not_stores_nothing_and_another_cluster_is_unsupported() {
    let _s = sim::session();
    let mut stack = stand_in();
    let refused = stack.with_app(|app, cx| app.on_command(cx, POLL, |_, _| Some(Status::INVALID_VALUE)));
    assert_eq!((refused, stack.app().poll.intervals(), record(&mut stack, POLL_RECORD)), (Some(Status::INVALID_VALUE), poll::Intervals::DEFAULT, None));
    let taken = stack.with_app(|app, cx| {
        app.on_command(cx, POLL, |p, cx| {
            p.write(cx, poll::CHECK_IN_INTERVAL, &240u32.to_le_bytes());
            Some(Status::SUCCESS)
        })
    });
    assert_eq!((taken, stack.app().poll.intervals().check_in_qs), (Some(Status::SUCCESS), 240));
    assert_eq!(record(&mut stack, POLL_RECORD), Some(stack.app().poll.record().to_vec()), "stored at once");
    let mut ran = false;
    let other = stack.with_app(|app, cx| {
        app.on_command(cx, BASIC, |_, _| {
            ran = true;
            None
        })
    });
    assert_eq!((other, ran), (Some(Status::UNSUP_COMMAND), false), "only Poll Control has commands of the sensor's own");
}

#[test]
fn a_factory_reset_measures_a_fresh_battery_and_puts_poll_control_back_to_its_defaults() {
    let _s = sim::session();
    let mv = Rc::new(Cell::new(Some(2_500)));
    let mut stack = probed(&mv);
    stack.with_app(|app, cx| {
        app.write(cx, Attr { id: pc::BATTERY_ALARM_MASK, ..PERCENTAGE_AT }, &[0x01]);
        app.write(cx, Attr { ep: EP, cluster: POLL, id: poll::CHECK_IN_INTERVAL, mfr: None }, &240u32.to_le_bytes());
    });
    assert_eq!((stack.app().battery.alarm_mask(), stack.app().poll.intervals().check_in_qs), (0x01, 240));
    mv.set(Some(2_700));
    stack.with_app(|app, cx| app.factory_reset(cx));
    let app = stack.app();
    assert_eq!((app.battery.alarm_mask(), app.battery.millivolts(), app.poll.intervals()), (0, Some(2_700), poll::Intervals::DEFAULT));
}
