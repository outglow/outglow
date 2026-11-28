use bulb_core::command::Command;
use zigbee::hal::Wake;
use zigbee::stack::{Outcome, State, Status, OTA_OUT_CLUSTERS};
use zigbee_examples::switch::{Switch, Told, EP, HOLD, IMAGE_TYPE, LEVEL, MOVE_RATE, ON_OFF, PRESS, RELEASE};
use zigbee_sim::sleep::input;
use zigbee_sim::sleeper::data_request;

use crate::home::*;
use crate::sim::Net;

const EXT: u64 = 0x00124B00_0000_5717;
const BULB_EP: u8 = 1;
const COMMISSIONING_WINDOW_MS: u32 = 180_000;
const GROUP: u16 = 0x4C1D;
const NO_ON_OFF_EP: u8 = 2;
const ANSWER_POLL_MS: u32 = 100;
const KEEPALIVES_PER_TIMEOUT: u32 = 3;
const KEEPALIVE_BY_POLL: u8 = 0x01;
const IDLE_WAKES_A_DAY: usize = 20;

fn commissioned(home: &mut Home<Switch>) {
    let end = home.dev.now() + COMMISSIONING_WINDOW_MS;
    long(|| home.dev.run_to(end));
}

fn switch_under(bulbs: usize, app: Switch) -> Home<Switch> {
    let mut home = Home::joined(bulbs, EXT, node("outglow-switch", IMAGE_TYPE), move |_| app);
    let bulb = home.bulb_ext(0);
    assert_eq!(home.bind(EP, ON_OFF, bulb, BULB_EP), 0);
    assert_eq!(home.bind(EP, LEVEL, bulb, BULB_EP), 0);
    commissioned(&mut home);
    home
}

#[derive(Debug, PartialEq, Eq)]
struct Woken {
    at: u32,
    frames: Vec<(u32, Vec<u8>)>,
    polls: usize,
}

fn press(home: &mut Home<Switch>, button: u8) -> Woken {
    let at = home.dev.now() + 10 * SECOND_MS;
    press_at(home, at, button)
}

fn press_at(home: &mut Home<Switch>, at: u32, button: u8) -> Woken {
    input(home.dev.port, at, Wake::Input(button));
    long(|| {
        home.dev.turn_until(1_000, "woken by the button", |dev| dev.wakes_between(at, at + 1).iter().any(|w| w.1 == Wake::Input(button)));
        home.dev.turn();
    });
    let next = home.dev.wakes_between(at + 1, home.dev.now() + 1)[0].0;
    let sent = home.dev.sent_between(at, next);
    let polls = sent.iter().filter(|(_, m)| data_request(m)).count();
    Woken { at, frames: sent.into_iter().filter(|m| !data_request(&m.1)).collect(), polls }
}

fn add_group(net: &mut Net, n: usize) {
    let short = net.nodes[n].short();
    net.coord.zcl(short, 0x0004, 0x01, 0x00, &[GROUP.to_le_bytes()[0], GROUP.to_le_bytes()[1], 0]);
    net.run(100);
}

fn data_frames(frames: &[(u32, Vec<u8>)]) -> usize {
    frames.len()
}

#[test]
fn a_press_toggles_the_bound_bulb_and_the_switch_sleeps_again() {
    let mut home = switch_under(1, Switch::new());
    for want in [false, true, false] {
        let woken = press(&mut home, PRESS);
        assert_eq!(home.net().nodes[0].on, want, "the lamp toggled");
        assert_eq!(home.net().nodes[0].commands.last(), Some(&if want { Command::On } else { Command::Off }));
        assert_eq!((data_frames(&woken.frames), woken.polls), (1, 0), "from the wake to the sleep one data frame and no MAC Data Request: {woken:?}");
        assert!(woken.frames.iter().all(|(at, _)| *at == woken.at), "sent in the wake of the press");
        assert_eq!(home.dev.stack.app().told, Some(Told::Sent(Outcome::Delivered)));
    }
}

#[test]
fn a_press_with_a_group_binding_toggles_every_bulb_of_the_group() {
    let mut home = Home::joined_after(2, |net| (0..2).for_each(|n| add_group(net, n)), EXT, node("outglow-switch", IMAGE_TYPE), |_| Switch::new());
    assert_eq!(home.bind_group(EP, ON_OFF, GROUP), 0);
    commissioned(&mut home);
    assert!(home.net().nodes.iter().all(|b| b.on));
    let woken = press(&mut home, PRESS);
    assert_eq!((data_frames(&woken.frames), woken.polls), (1, 0), "one group frame, through the parent: {woken:?}");
    assert!(home.net().nodes.iter().all(|b| !b.on && b.commands == [Command::Off]), "every lamp of the group");
    assert_eq!(home.dev.stack.app().told, Some(Told::Sent(Outcome::Delivered)));
}

#[test]
fn holding_dims_and_releasing_stops() {
    let mut home = switch_under(1, Switch::new());
    let at = home.dev.now() + 10 * SECOND_MS;
    input(home.dev.port, at, Wake::Input(HOLD));
    let released = press_at(&mut home, at + SECOND_MS, RELEASE);
    let held: Vec<_> = home.dev.sent_between(at, at + 1);
    assert_eq!((held.len(), data_frames(&released.frames), released.polls), (1, 1, 0), "a frame for the hold and one for the release");
    let lamp = &home.net().nodes[0];
    let down_ms = 254 * 1_000 / MOVE_RATE as u32;
    assert_eq!(lamp.commands, [Command::MoveToLevel { level: 0, transition_ms: down_ms }, Command::StopTransition], "Move down with On/Off at {MOVE_RATE} a second from 254 (ZCL8 3.10.2.3.2), then Stop");
    assert!(lamp.on, "stopped on the way down, still on");
}

#[test]
fn a_press_while_the_parent_is_gone_is_reported_to_the_application() {
    let mut home = switch_under(1, Switch::new());
    home.net_mut().set_power(0, false);
    let woken = press(&mut home, PRESS);
    assert_eq!(data_frames(&woken.frames), 1);
    assert_eq!(home.dev.stack.app().told, Some(Told::Sent(Outcome::NoAck)), "the stack tells the failure at once and sends nothing later (ZCL-01: no send after the rejoin)");
    let t = home.dev.now();
    long(|| home.dev.run_to(t + HOUR_MS));
    assert_eq!(home.dev.stack.state(), State::Rejoin, "looking for a parent");
    assert!(home.net().nodes[0].commands.is_empty(), "the toggle never reached the lamp");
    let data = home.net().timed_nwk_sent_by(home.dev.port, woken.at + 1).into_iter().filter(|(_, _, h, _)| h.frame_type == zigbee::nwk::FRAME_DATA).count();
    assert_eq!(data, 0, "and is not sent again: only NWK commands of the rejoin since");
}

#[test]
fn an_idle_day_costs_nothing_but_what_the_parent_needs_to_keep_the_child() {
    let mut home = switch_under(1, Switch::new());
    let from = home.dev.now();
    let query = |dev: &Device<Switch>| dev.sent_between(from, dev.now() + 1).into_iter().find(|(_, m)| !data_request(m)).map(|(at, _)| at);
    long(|| home.dev.turn_until(100, "the daily OTA query", |dev| query(dev).is_some() || OTA_OUT_CLUSTERS.is_empty()));
    let start = query(&home.dev).unwrap_or(from);
    let end = start + DAY_MS;
    long(|| home.dev.run_to(end + 1));
    let sent = home.dev.sent_between(start, end);
    let polls = sent.iter().filter(|(_, m)| data_request(m)).count() as u32;
    let timeout = home.dev.stack.end_device_timeout().expect("a timeout agreed with the parent");
    let keepalive = timeout.ms() / KEEPALIVES_PER_TIMEOUT;
    assert_eq!(home.dev.stack.parent_information() & KEEPALIVE_BY_POLL, KEEPALIVE_BY_POLL, "the lamp keeps a child that polls (R22 3.4.11.3.2)");
    let (queries, after_query) = match OTA_OUT_CLUSTERS.is_empty() {
        true => (0, 0),
        false => (1, ANSWER_POLL_MS),
    };
    let keepalives = (DAY_MS - after_query - 1) / keepalive + (queries == 0) as u32;
    assert_eq!(polls, queries + keepalives, "the poll for the answer of the daily OTA query, then a keep-alive every {keepalive} ms, a third of {timeout:?}");
    assert_eq!(sent.len() as u32 - polls, queries, "and the query itself");
    assert_eq!(home.dev.wakes_between(start, end).len(), IDLE_WAKES_A_DAY);
}

#[test]
fn a_bulb_refusing_the_command_is_reported_when_the_application_asked_to_wait() {
    let mut home = Home::joined(1, EXT, node("outglow-switch", IMAGE_TYPE), |_| Switch::waiting(2_000));
    let bulb = home.bulb_ext(0);
    assert_eq!(home.bind(EP, ON_OFF, bulb, NO_ON_OFF_EP), 0);
    commissioned(&mut home);
    let woken = press(&mut home, PRESS);
    assert_eq!(home.dev.stack.app().told, Some(Told::Sent(Outcome::Delivered)), "delivered to the parent, the answer not yet there");
    long(|| home.dev.turn_until(100, "the answer", |dev| !matches!(dev.stack.app().told, None | Some(Told::Sent(_)))));
    assert_eq!(home.dev.stack.app().told, Some(Told::Answered(Status::UNSUPPORTED_CLUSTER)), "the Default Response of the lamp's endpoint without On/Off (ZCL8 2.5.12.3)");
    let sent = home.dev.sent_between(woken.at, woken.at + 2_000);
    let shape: Vec<(u32, bool)> = sent.iter().map(|(at, m)| (at - woken.at, data_request(m))).collect();
    assert_eq!(shape, [(0, false), (ANSWER_POLL_MS, true)], "the command, and a poll {ANSWER_POLL_MS} ms later that brings the answer");
    assert!(home.net().nodes[0].commands.is_empty());
}
