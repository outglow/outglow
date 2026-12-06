#![cfg(feature = "sleepy")]

use crate::sim::*;
use zigbee::mac::{self, Addr, Role};
use zigbee::nwk;
use zigbee::stack::{CommissioningStatus, EndDeviceTimeout, Holder, PollRate, State};

const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };
const SLOW_MS: u32 = 5_000;
const FAST_MS: u32 = 500;
const RATE: PollRate = PollRate { long_ms: SLOW_MS, short_ms: FAST_MS };
const ON_OFF: u16 = 0x0006;
const ON: u8 = 0x01;
const OFF: u8 = 0x00;
const ANSWER_POLL_MS: u32 = 100;
const WINDOW_MS: u32 = 50;
#[cfg(feature = "fragmentation")]
const PERSISTENCE_MS: u32 = 7_500;
const WINDOW_AFTER_JOINING_MS: u32 = 600_000;

fn ext_of(net: &Net, n: usize) -> u64 {
    net.air.borrow().ports[net.nodes[n].id].ext
}

fn polls(net: &Net, n: usize, since: u32) -> Vec<(u32, Addr)> {
    let air = net.air.borrow();
    let port = net.nodes[n].id;
    let sent = air.log.iter().filter(|e| e.1 == port && e.0 >= since).filter_map(|(at, _, f)| mac::Header::parse(f).map(|(h, off)| (*at, h, f.get(off).copied())));
    sent.filter(|(_, h, cmd)| h.frame_type == mac::FRAME_CMD && *cmd == Some(mac::CMD_DATA_REQ)).map(|(at, h, _)| (at, h.src)).collect()
}

fn gaps(at: &[(u32, Addr)]) -> Vec<u32> {
    at.windows(2).map(|w| w[1].0 - w[0].0).collect()
}

fn sleeper(net: &mut Net, rate: PollRate) -> usize {
    let n = net.add_end_device(SLEEPY);
    net.nodes[n].stack.set_poll(rate);
    n
}

fn rx_on(net: &Net, n: usize) -> bool {
    net.air.borrow().ports[net.nodes[n].id].rx_on
}

fn under_the_simulated_parent(info: Option<u8>, rate: PollRate) -> (Net, usize, usize) {
    let mut net = Net::new();
    let p = net.add_parent(0x0000);
    net.parents[p].parent_info = info;
    let n = sleeper(&mut net, rate);
    let (id, pid) = (net.nodes[n].id, net.parents[p].id);
    net.link(id, pid, 255);
    let ext = ext_of(&net, n);
    net.run_until(30_000, "the sleepy end device joined its parent", |net| {
        net.nodes[n].stack.state() == State::Up
            && net.parents[p].child_by_ext(ext).is_some_and(|c| c.announced)
            && net.nodes[n].stack.commissioning_status() == CommissioningStatus::Success
    });
    out_of_the_window_after_joining(&mut net, n);
    net.run(2 * rate.long_ms);
    (net, p, n)
}

fn out_of_the_window_after_joining(net: &mut Net, n: usize) {
    net.run_until(WINDOW_AFTER_JOINING_MS, "the end of the fast polling after the join", |net| net.nodes[n].stack.fast_poll_until(net.now()).is_none());
}

fn until_the_next_poll(net: &mut Net, n: usize) -> u32 {
    let before = polls(net, n, 0).len();
    net.run_until(SLOW_MS + 1, "a poll", |net| polls(net, n, 0).len() > before);
    polls(net, n, 0)[before].0
}

#[cfg(feature = "parent")]
#[test]
fn a_sleeping_end_device_joins_by_polling() {
    let mut net = Net::new();
    let r = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let n = sleeper(&mut net, RATE);
    let (id, router) = (net.nodes[n].id, net.nodes[r].id);
    net.link(id, router, 255);
    let ext = ext_of(&net, n);
    net.run_until(30_000, "joined through our router and exchanged its link key", |net| {
        net.nodes[n].stack.state() == State::Up
            && net.coord.devices.iter().any(|d| d.ext == ext && d.announced && d.verified)
            && net.nodes[n].stack.commissioning_status() == CommissioningStatus::Success
    });
    let asked = polls(&net, n, 0);
    let se = net.nodes[n].short();
    assert_eq!(asked[0].1, Addr::Ext(ext), "the poll for the Association Response from the extended address: {asked:?}");
    assert!(asked.len() > 1 && asked[1..].iter().all(|p| p.1 == Addr::Short(se)), "then from the short address, for the key and the answers: {asked:?}");
    assert_eq!(net.nodes[r].stack.child_count(), 1, "the router keeps it as its child");
    assert_eq!(net.nodes[n].stack.commissioning_status(), CommissioningStatus::Success);
    assert!(!rx_on(&net, n), "its receiver off between the polls");
}

#[test]
fn the_receiver_is_off_between_polls() {
    let (mut net, _, n) = under_the_simulated_parent(Some(0x01), RATE);
    until_the_next_poll(&mut net, n);
    let (t, heard) = (net.now(), net.listening(n));
    net.run(60_000);
    let polled = polls(&net, n, t + 1);
    assert_eq!(polled.len() as u32, 60_000 / SLOW_MS, "{polled:?}");
    assert!(gaps(&polled).iter().all(|&g| g == SLOW_MS), "one every slow period: {:?}", gaps(&polled));
    let now = net.listening(n);
    assert_eq!((now.ms - heard.ms, now.switched_on - heard.switched_on), (0, polled.len() as u32), "on for each poll only for its acknowledgement, which takes no time here");
    assert_eq!(net.nodes[n].stack.missed_frames(), 0);
}

#[test]
fn an_acknowledgement_without_the_pending_bit_closes_the_receiver_at_once() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), RATE);
    let heard = net.listening(n);
    let at = until_the_next_poll(&mut net, n);
    assert_eq!(net.parents[p].held.len(), 0, "nothing waits for it");
    let now = net.listening(n);
    assert_eq!((now.ms - heard.ms, now.switched_on - heard.switched_on), (0, 1));
    assert!(!rx_on(&net, n), "off in the millisecond of the poll, {at}");
    assert_eq!(net.nodes[n].stack.missed_frames(), 0);
}

#[test]
fn a_frame_waiting_at_the_parent_is_fetched_by_the_next_poll() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), RATE);
    let last = until_the_next_poll(&mut net, n);
    net.run(1_000);
    let se = net.nodes[n].short();
    let before = net.nodes[n].commands.len();
    net.parents[p].zcl(se, ON_OFF, 0x01, ON, &[]);
    net.run(SLOW_MS - 1_000 - 1);
    assert_eq!(net.nodes[n].commands.len(), before, "held by the parent until the device asks");
    assert_eq!(net.parents[p].held.len(), 1);
    net.run(2);
    let fetched = polls(&net, n, last + 1);
    assert_eq!(fetched.iter().map(|p| p.0).collect::<Vec<_>>(), [last + SLOW_MS], "by the regular poll, not an earlier one");
    assert_eq!(net.nodes[n].commands[before..], [bulb_core::command::Command::On]);
    assert_eq!(net.parents[p].handed.last().map(|h| (h.0, h.2, h.3.delivered())), Some((last + SLOW_MS + 1, false, true)), "handed in the window after the poll");
    assert!(!rx_on(&net, n), "and the receiver off after the frame, which says nothing more waits");
}

#[test]
fn a_frame_marked_pending_is_followed_by_another_poll() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), RATE);
    let last = until_the_next_poll(&mut net, n);
    net.run(1_000);
    let se = net.nodes[n].short();
    for cmd in [ON, OFF, ON] {
        net.parents[p].zcl(se, ON_OFF, 0x01, cmd, &[]);
    }
    net.run(SLOW_MS - 1_000 + 10);
    let fetched = polls(&net, n, last + 1);
    let at = last + SLOW_MS;
    assert_eq!(fetched.iter().map(|p| p.0).collect::<Vec<_>>(), [at, at + 1, at + 2], "a poll at once after each frame marked pending");
    assert_eq!(net.parents[p].handed.iter().rev().take(3).map(|h| h.2).collect::<Vec<_>>(), [false, true, true], "the last one says nothing more waits");
    net.run(SLOW_MS);
    assert_eq!(polls(&net, n, at + 3).iter().map(|p| p.0).collect::<Vec<_>>(), [at + 2 + SLOW_MS], "then the slow rate again, counted from the last poll");
    assert_eq!(net.nodes[n].stack.missed_frames(), 0);
}

#[test]
fn a_promised_frame_that_never_comes_ends_the_window() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), RATE);
    let last = until_the_next_poll(&mut net, n);
    net.run(1_000);
    net.parents[p].release_delay_ms = 1_000;
    net.parents[p].zcl(net.nodes[n].short(), ON_OFF, 0x01, ON, &[]);
    net.run(SLOW_MS - 1_000);
    let at = last + SLOW_MS;
    let heard = net.listening(n);
    assert!(rx_on(&net, n), "listening in the window");
    net.run(WINDOW_MS - 1);
    assert!(rx_on(&net, n), "for the whole window");
    assert_eq!(net.nodes[n].stack.missed_frames(), 0);
    net.run(1);
    assert!(!rx_on(&net, n), "off when it ends");
    assert_eq!((net.listening(n).ms - heard.ms, net.nodes[n].stack.missed_frames()), (WINDOW_MS, 1), "counted once as a frame promised and not delivered");
    net.run(SLOW_MS);
    assert_eq!(polls(&net, n, at + 1).iter().map(|p| p.0).collect::<Vec<_>>(), [at + SLOW_MS], "no loop of polls: the next one at the slow rate");
    assert!(net.parents[p].handed.last().is_some_and(|h| h.3 == zigbee::hal::TxStatus::NoAck), "the late frame found the receiver off");
}

#[test]
fn no_poll_goes_out_while_the_receive_window_is_open_even_when_the_polls_come_faster() {
    const QUICK_MS: u32 = 10;
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), PollRate { short_ms: QUICK_MS, ..RATE });
    until_the_next_poll(&mut net, n);
    net.run(1_000);
    net.parents[p].release_delay_ms = 1_000;
    net.parents[p].zcl(net.nodes[n].short(), ON_OFF, 0x01, ON, &[]);
    net.nodes[n].stack.stay_awake(Holder::Transaction, 2_000);
    let opened = until_the_next_poll(&mut net, n);
    assert!(rx_on(&net, n), "the frame is promised: the window is open");
    net.run(WINDOW_MS + QUICK_MS);
    let after: Vec<u32> = polls(&net, n, opened + 1).into_iter().map(|p| p.0).collect();
    assert!(!after.is_empty() && after.iter().all(|&at| at >= opened + WINDOW_MS), "the next poll {QUICK_MS} ms apart only once the window of {WINDOW_MS} ms has ended: {after:?} after {opened}");
}

#[test]
fn waiting_for_an_answer_makes_the_polls_fast() {
    let mut net = Net::new();
    let p = net.add_parent(0x0000);
    net.parents[p].parent_info = Some(0x02);
    let n = sleeper(&mut net, PollRate { long_ms: 60_000, short_ms: FAST_MS });
    net.nodes[n].stack.set_end_device_timeout(EndDeviceTimeout::Seconds10);
    let (id, pid) = (net.nodes[n].id, net.parents[p].id);
    net.link(id, pid, 255);
    net.run_until(30_000, "the timeout agreed", |net| net.nodes[n].stack.end_device_timeout() == Some(EndDeviceTimeout::Seconds10));
    out_of_the_window_after_joining(&mut net, n);
    net.run(10_000);
    let t = net.now();
    net.run(20_000);
    let asked: Vec<u32> = net.timed_nwk_sent_by(id, t).into_iter().filter(|e| e.2.frame_type == nwk::FRAME_CMD && e.3.first() == Some(&nwk::CMD_TIMEOUT_REQUEST)).map(|e| e.0).collect();
    net.run(ANSWER_POLL_MS);
    let polled: Vec<u32> = polls(&net, n, asked[0]).into_iter().map(|p| p.0).filter(|&at| at <= asked[asked.len() - 1] + ANSWER_POLL_MS).collect();
    assert!(asked.len() >= 5, "a keep-alive request every 3.3 s: {asked:?}");
    assert_eq!(polled, asked.iter().map(|a| a + ANSWER_POLL_MS).collect::<Vec<_>>(), "one poll 100 ms after each request, well within the 500 ms of the wait, and none while nothing is awaited");
    assert_eq!(net.nodes[n].stack.parent_link_failures(), 0, "every response fetched");
    assert_eq!(net.parents[p].handed.iter().rev().take(asked.len()).filter(|h| h.3.delivered()).count(), asked.len());
}

#[test]
fn a_holder_makes_the_polls_fast_until_its_time_runs_out() {
    let (mut net, _, n) = under_the_simulated_parent(Some(0x01), RATE);
    let last = until_the_next_poll(&mut net, n);
    net.run(1_000);
    net.nodes[n].stack.stay_awake(Holder::Transaction, 3_000);
    let t = net.now();
    net.run(3_000 + SLOW_MS);
    let polled: Vec<u32> = polls(&net, n, last + 1).into_iter().map(|p| p.0).collect();
    assert_eq!(polled[0], t + 1, "the short interval from the last poll has passed: at once");
    let fast_gaps: Vec<u32> = polled.windows(2).map(|w| w[1] - w[0]).take_while(|&g| g == FAST_MS).collect();
    assert_eq!(fast_gaps.len(), 5, "every 500 ms while the holder holds: {polled:?}");
    let end = polled[fast_gaps.len()];
    assert!(end >= t + 3_000 - FAST_MS && end < t + 3_000, "the last fast poll before the hold ends: {polled:?}");
    assert_eq!(polled[fast_gaps.len() + 1], end + SLOW_MS, "then back to the slow rate: {polled:?}");
}

#[cfg(feature = "fragmentation")]
#[test]
fn fragments_are_polled_for_within_the_persistence_time() {
    let mut net = Net::new();
    net.coord.holds_for_sleepy = true;
    let n = sleeper(&mut net, PollRate { long_ms: 60_000, short_ms: FAST_MS });
    let (id, coord) = (net.nodes[n].id, net.coord.id);
    net.link(id, coord, 255);
    let ext = ext_of(&net, n);
    net.run_until(30_000, "joined the coordinator", |net| net.nodes[n].stack.state() == State::Up && net.coord.devices.iter().any(|d| d.ext == ext && d.announced && d.verified));
    out_of_the_window_after_joining(&mut net, n);
    let before = polls(&net, n, 0).len();
    net.run_until(60_001, "a slow poll", |net| polls(net, n, 0).len() > before);
    let last = net.now();
    net.run(60_000 - 1_000);
    let short = net.nodes[n].short();
    let mut add = vec![0, 0, 1, 0, 0, 100];
    add.extend_from_slice(&[b'n'; 100]);
    add.extend_from_slice(&[0x08, 0x00, 1, 77]);
    let seq = net.coord.zcl_fragmented(short, 0x0005, 0x01, 0x00, &add, 50);
    net.air.borrow_mut().ports[coord].indirect.truncate(1);
    net.run(1_000);
    assert_eq!(polls(&net, n, last + 1)[0].0, last + 60_000, "the first block taken by the slow poll");
    net.run(5_000);
    net.coord.repeat_fragments();
    net.run_until(PERSISTENCE_MS, "the message complete", |net| net.coord.zcl_rx.iter().any(|(s, c, f)| *s == short && *c == 0x0005 && f[1] == seq));
    let during = polls(&net, n, last + 60_000);
    assert!(during.len() > 2 && gaps(&during).iter().all(|&g| g < PERSISTENCE_MS), "polled within the persistence time until the last block: {during:?}");
    assert!(gaps(&during).iter().all(|&g| g <= FAST_MS), "at the fast rate: {:?}", gaps(&during));
}

#[test]
fn a_rejoin_response_is_polled_for() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), RATE);
    until_the_next_poll(&mut net, n);
    net.run(1_000);
    let se = net.nodes[n].short();
    let (rejoins, requests) = (net.parents[p].rejoins.len(), net.parents[p].timeout_requests.len());
    net.parents[p].nwk_command(se, &[nwk::CMD_LEAVE, 0x60]);
    net.run_until(SLOW_MS + 5_000, "rejoined", |net| net.parents[p].timeout_requests.len() > requests);
    assert_eq!(net.parents[p].rejoins.len(), rejoins + 1);
    let id = net.nodes[n].id;
    let asked = net.timed_nwk_sent_by(id, 0).into_iter().filter(|e| e.2.frame_type == nwk::FRAME_CMD && e.3.first() == Some(&nwk::CMD_REJOIN_REQUEST)).map(|e| e.0).next_back().unwrap();
    let after = polls(&net, n, asked);
    assert_eq!(after[0], (asked + ANSWER_POLL_MS, Addr::Short(se)), "a poll from its short address for the Rejoin Response the parent holds");
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    assert_eq!(net.nodes[n].short(), se);
}

#[test]
fn the_stack_asks_to_be_woken_only_when_something_is_due() {
    let mut net = Net::new();
    let p = net.add_parent(0x0000);
    net.parents[p].parent_info = Some(0x01);
    let n = sleeper(&mut net, RATE);
    net.nodes[n].leaps = true;
    let (id, pid) = (net.nodes[n].id, net.parents[p].id);
    net.link(id, pid, 255);
    let ext = ext_of(&net, n);
    net.run_until(30_000, "joined while woken only for its deadlines", |net| {
        net.nodes[n].stack.state() == State::Up && net.parents[p].child_by_ext(ext).is_some_and(|c| c.announced) && net.nodes[n].stack.commissioning_status() == CommissioningStatus::Success
    });
    out_of_the_window_after_joining(&mut net, n);
    let (t, woken) = (net.now(), net.nodes[n].woken);
    net.run(600_000);
    let polled = polls(&net, n, t).len() as u64;
    let worked = net.nodes[n].woken - woken;
    assert!((119..=121).contains(&polled), "{polled}");
    let lamp_ticks = 600_000 / 1_000;
    assert!(worked <= lamp_ticks + polled + 10, "{worked} steps in ten minutes: the lamp's own tick of a second, one for each of {polled} polls and a few more");
    assert_eq!(net.nodes[n].stack.state(), State::Up);
    assert!(net.parents[p].child(net.nodes[n].short()).is_some());
}



#[test]
fn an_interval_longer_than_the_clock_can_tell_is_the_longest_sleep() {
    let (mut net, _, n) = under_the_simulated_parent(Some(0x00), RATE);
    let last = until_the_next_poll(&mut net, n);
    net.nodes[n].stack.set_poll(PollRate { long_ms: u32::MAX, short_ms: FAST_MS });
    net.run(2 * SLOW_MS);
    assert!(polls(&net, n, last + 1).is_empty(), "the next poll 2^30 ms after the last, not one in every step");
}

fn data_requests(net: &Net, n: usize, since: u32) -> Vec<(u32, Addr, Addr, bool)> {
    let air = net.air.borrow();
    let port = net.nodes[n].id;
    let acked = |i: usize| air.acks.iter().any(|a| a.after == i);
    let sent = air.log.iter().enumerate().filter(|(_, e)| e.1 == port && e.0 >= since).filter_map(|(i, (at, _, f))| mac::Header::parse(f).map(|(h, off)| (i, *at, h, f.get(off).copied())));
    sent.filter(|(_, _, h, cmd)| h.frame_type == mac::FRAME_CMD && *cmd == Some(mac::CMD_DATA_REQ)).map(|(i, at, h, _)| (at, h.src, h.dst, acked(i))).collect()
}

fn beacon_requests(net: &Net, n: usize, since: u32) -> Vec<u32> {
    let air = net.air.borrow();
    let port = net.nodes[n].id;
    let sent = air.log.iter().filter(|e| e.1 == port && e.0 >= since).filter_map(|(at, _, f)| mac::Header::parse(f).map(|(h, off)| (*at, h, f.get(off).copied())));
    sent.filter(|(_, h, cmd)| h.frame_type == mac::FRAME_CMD && *cmd == Some(mac::CMD_BEACON_REQ)).map(|(at, ..)| at).collect()
}

fn power(net: &mut Net, p: usize, on: bool) {
    let id = net.parents[p].id;
    net.air.borrow_mut().ports[id].powered = on;
}

#[test]
fn three_failed_polls_make_a_sleeping_end_device_look_for_a_parent() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x00), RATE);
    let t = until_the_next_poll(&mut net, n);
    power(&mut net, p, false);
    net.run_until(3 * SLOW_MS + 1, "three polls", |net| data_requests(net, n, t + 1).len() == 3);
    let failed = data_requests(&net, n, t + 1);
    assert!(failed.iter().all(|f| !f.3), "none acknowledged: {failed:?}");
    assert!(beacon_requests(&net, n, t).is_empty(), "nothing before the third");
    assert_eq!(net.nodes[n].stack.parent_link_failures(), 3, "the polls of a sleepy end device are counted as its keep-alives would be");
    net.run(1);
    assert_eq!(beacon_requests(&net, n, t), [failed[2].0 + 1]);
    assert!(rx_on(&net, n), "listening through the scan");
}

#[test]
fn a_sleeping_end_device_polls_the_new_parent_for_the_rejoin_response() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), RATE);
    let q = net.add_parent(0x4D2E);
    let (id, qid) = (net.nodes[n].id, net.parents[q].id);
    net.link(id, qid, 200);
    let (se, ext) = (net.nodes[n].short(), ext_of(&net, n));
    let t = until_the_next_poll(&mut net, n);
    power(&mut net, p, false);
    net.run_until(4 * SLOW_MS, "a Rejoin Request to the other parent", |net| net.parents[q].rejoins.len() == 1);
    assert_eq!(net.parents[q].rejoins[0], (se, ext, true));
    let asked: Vec<(u32, Vec<u8>)> = net.timed_nwk_sent_by(id, t).into_iter().filter(|e| e.2.frame_type == nwk::FRAME_CMD && e.3.first() == Some(&nwk::CMD_REJOIN_REQUEST)).map(|e| (e.0, e.3)).collect();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].1, [nwk::CMD_REJOIN_REQUEST, 0x00], "a sleepy end device on a battery, without the allocate address bit");
    assert_eq!(net.parents[q].held_for(Addr::Short(se)), 1, "the new parent holds the Rejoin Response for it");
    net.run_until(1_000, "a parent again", |net| net.nodes[n].stack.state() == State::Up);
    let polls = data_requests(&net, n, asked[0].0);
    assert_eq!(polls[0], (asked[0].0 + ANSWER_POLL_MS, Addr::Short(se), Addr::Short(0x4D2E), true), "the candidate polled from its short address 100 ms after the request: {polls:?}");
    assert_eq!(net.parents[q].handed.iter().filter(|h| h.1 == Addr::Short(se)).count(), 1);
    assert_eq!((net.nodes[n].stack.parent_address(), net.nodes[n].short()), (0x4D2E, se));
    net.run(3_000);
    assert!(net.parents[q].child(se).is_some_and(|c| c.announced), "its Device_annce through the new parent");
    assert_eq!(net.parents[q].timeout_requests.len(), 1, "and its End Device Timeout Request");
    let later = data_requests(&net, n, asked[0].0 + 1_000);
    assert!(!later.is_empty() && later.iter().all(|d| d.2 == Addr::Short(0x4D2E) && d.3), "it polls its new parent from then on: {later:?}");
}

#[test]
fn without_a_parent_a_sleeping_end_device_does_not_poll_until_its_next_session() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), RATE);
    let t = net.now();
    power(&mut net, p, false);
    net.run_until(5 * SLOW_MS, "a session that failed", |net| net.nodes[n].stack.state() == State::Rejoin && beacon_requests(net, n, t).last().is_some_and(|b| net.now() == b + 140));
    let ended = net.now();
    net.run(30_000 - 1);
    assert!(net.sent_by(net.nodes[n].id, ended + 1).is_empty(), "no poll, no keep-alive");
    net.run(1);
    let asked = net.timed_nwk_sent_by(net.nodes[n].id, ended + 1).into_iter().filter(|e| e.3.first() == Some(&nwk::CMD_REJOIN_REQUEST)).map(|e| e.0).collect::<Vec<_>>();
    assert_eq!(asked, [ended + 30_000], "the next session at its time");
    power(&mut net, p, true);
    net.run_until(40_000, "a parent again", |net| net.nodes[n].stack.state() == State::Up);
    assert_eq!(net.nodes[n].stack.parent_address(), 0x0000);
}

#[test]
fn a_sleeping_end_device_told_to_leave_at_its_poll_leaves_at_once() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), RATE);
    let (id, se) = (net.nodes[n].id, net.nodes[n].short());
    until_the_next_poll(&mut net, n);
    net.run(5);
    net.parents[p].children.clear();
    let polled = until_the_next_poll(&mut net, n);
    net.run(5);
    assert_eq!(net.parents[p].leaves.len(), 1, "told to leave and rejoin at that poll");
    let left: Vec<(u32, Addr, Vec<u8>)> = net.timed_nwk_sent_by(id, polled).into_iter().filter(|e| e.2.frame_type == nwk::FRAME_CMD && e.3.first() == Some(&nwk::CMD_LEAVE)).map(|e| (e.0, e.1.dst, e.3)).collect();
    assert_eq!(left, [(polled + 1, Addr::Short(0x0000), vec![nwk::CMD_LEAVE, 0x20])], "its Leave in the next step, not a sleep of 100 ms later");
    assert_eq!(beacon_requests(&net, n, polled), [polled + 1], "and the scan of the rejoin");
    net.run_until(10_000, "back with its parent", |net| net.nodes[n].stack.state() == State::Up && net.parents[p].child(se).is_some());
}

#[cfg(feature = "parent")]
#[test]
fn a_sleeping_end_device_gets_its_new_address_at_the_next_poll() {
    let mut net = Net::new();
    let r = net.join_node();
    net.coord.permit(120);
    net.run(600);
    let n = sleeper(&mut net, RATE);
    let (id, router) = (net.nodes[n].id, net.nodes[r].id);
    net.link(id, router, 255);
    let ext = ext_of(&net, n);
    net.run_until(30_000, "joined through our router", |net| {
        net.nodes[n].stack.state() == State::Up && net.coord.devices.iter().any(|d| d.ext == ext && d.announced && d.verified)
    });
    out_of_the_window_after_joining(&mut net, n);
    let se = net.nodes[n].short();
    until_the_next_poll(&mut net, n);
    let o = se.to_le_bytes();
    net.coord.nwk_command(0xFFFD, 30, &[nwk::CMD_NETWORK_STATUS, 0x0D, o[0], o[1]]);
    net.run(100);
    assert_eq!(net.nodes[n].short(), se, "asleep: its parent holds the news");
    let polled = until_the_next_poll(&mut net, n);
    net.run(500);
    let new = net.nodes[n].short();
    assert!(new != se && new < 0xFFF8, "taken from the Rejoin Response its poll fetched: {new:04X}");
    assert_eq!(polls(&net, n, polled)[0], (polled, Addr::Short(se)), "that poll from the old address");
    let after = until_the_next_poll(&mut net, n);
    assert_eq!(polls(&net, n, after)[0].1, Addr::Short(new), "the next one from the new");
    assert_eq!(net.coord.devices.iter().find(|d| d.ext == ext).map(|d| d.short), Some(new), "its Device_annce through its parent");
    assert_eq!((net.nodes[n].stack.state(), net.nodes[r].stack.child_count()), (State::Up, 1));
}

const DAY_MS: u32 = 24 * 3_600_000;
const KEEPALIVE_TIMEOUT_REQUEST: u8 = 0x02;

fn a_router_beside(net: &mut Net, p: usize, n: usize) -> Zed {
    let (ed, me, pan) = (net.nodes[n].id, net.nodes[n].short(), net.nodes[n].stack.pan_id());
    let mut z = Zed::router(&net.air, 0x2B00, me);
    (z.pan, z.key, z.key_seq) = (pan, Some(net.parents[p].key), net.parents[p].key_seq);
    net.air.borrow_mut().ports[z.id].pan = pan;
    net.link(ed, z.id, 150);
    z
}

fn not_from_the_parent(net: &Net, n: usize) -> usize {
    net.air.borrow().ports[net.nodes[n].id].traces.iter().filter(|t| (t.kind, t.detail) == (zigbee::hal::trace::RX_DROP, zigbee::hal::trace::RX_NOT_FROM_PARENT)).count()
}

#[test]
fn a_secured_frame_from_a_router_that_is_not_the_parent_is_not_taken_by_a_sleeping_end_device() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), RATE);
    let (ed, se) = (net.nodes[n].id, net.nodes[n].short());
    let mut z = a_router_beside(&mut net, p, n);
    let h = z.header(nwk::FRAME_DATA, se);
    z.mac_send(se, h, &[0x00, 0x01, 0x06, 0x00, 0x04, 0x01, 0x01, 0x42, 0x00, 0x42, 0x00, 0x00, 0x00]);
    let frame = net.sent_by(z.id, 0).pop().unwrap();
    let (t, before) = (net.now(), not_from_the_parent(&net, n));
    net.air.borrow_mut().ports[ed].queue.push_back((frame, 200));
    net.run(200);
    assert_eq!(not_from_the_parent(&net, n), before + 1, "dropped and traced");
    assert!(net.nwk_sent_by(ed, t).iter().all(|(_, h, _)| h.frame_type != nwk::FRAME_DATA), "no answer to it");
    let s = &net.nodes[n].stack;
    assert_eq!((s.heard_routers(), s.neighbor_counts().routers, s.stats.replays), (0, 1, 0), "the router is not kept and its frame not counted");
}

#[test]
fn a_sleeping_end_device_keeps_only_its_parent_among_routers_it_hears() {
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), RATE);
    let mut z = a_router_beside(&mut net, p, n);
    leap::under(leap::Polling::Jumping, || {
        for _ in 0..240 {
            z.link_status(&[]);
            net.run(15_000);
        }
    });
    let s = &net.nodes[n].stack;
    assert_eq!((s.state(), s.heard_routers(), s.neighbor_counts().routers), (State::Up, 0, 1));
    assert_eq!(s.parent_ieee(), Some(net.parents[p].ext));
}

#[test]
fn nothing_is_written_while_nothing_changes() {
    let mut net = Net::new();
    let p = net.add_parent(0x0000);
    net.parents[p].parent_info = Some(KEEPALIVE_TIMEOUT_REQUEST);
    let n = sleeper(&mut net, RATE);
    net.nodes[n].stack.set_end_device_timeout(EndDeviceTimeout::Minutes2);
    let (id, pid) = (net.nodes[n].id, net.parents[p].id);
    net.link(id, pid, 255);
    net.run_until(30_000, "joined, the timeout agreed", |net| {
        net.nodes[n].stack.state() == State::Up && net.nodes[n].stack.end_device_timeout() == Some(EndDeviceTimeout::Minutes2) && net.nodes[n].stack.commissioning_status() == CommissioningStatus::Success
    });
    out_of_the_window_after_joining(&mut net, n);
    let counters = zigbee::hal::NvItem::Counters as u8;
    let port = |net: &Net| {
        let air = net.air.borrow();
        let p = &air.ports[id];
        (p.nv_writes, u32::from_le_bytes(p.nv[&counters][..4].try_into().unwrap()), p.nv.get(&(zigbee::hal::NvItem::EndDevice as u8)).cloned())
    };
    let (writes, bound, record) = port(&net);
    assert!(record.is_some(), "the end device's record");
    let asked = net.parents[p].timeout_requests.len();
    leap::under(leap::Polling::Jumping, || net.run(DAY_MS));
    let keepalives = net.parents[p].timeout_requests.len() - asked;
    assert!(keepalives as u32 >= DAY_MS / (EndDeviceTimeout::Minutes2.ms() / 3) - 1, "a Timeout Request every 40 s: {keepalives}");
    let (now_writes, now_bound, now_record) = port(&net);
    let step = zigbee::stack::counter_step(SLEEPY);
    assert_eq!(now_writes - writes, (now_bound - bound) / step, "one write per bound of the frame counters crossed and no other");
    assert_eq!(now_record, record, "the record as it was");
    assert_eq!(net.nodes[n].stack.state(), State::Up);
}

fn acked_on(counter: u8) -> Vec<u8> {
    let mut aps = vec![0x40, 1];
    aps.extend_from_slice(&ON_OFF.to_le_bytes());
    aps.extend_from_slice(&0x0104u16.to_le_bytes());
    aps.extend_from_slice(&[1, counter, 0x11, 0x42, ON]);
    aps
}

fn aps_acks(net: &Net, n: usize, counter: u8) -> usize {
    net.nwk_sent_by(net.nodes[n].id, 0).iter().filter(|(_, h, p)| h.frame_type == nwk::FRAME_DATA && p.first() == Some(&0x02) && p.get(7) == Some(&counter)).count()
}

#[test]
fn a_command_retried_while_the_device_slept_runs_once() {
    const COUNTER: u8 = 0x5C;
    let rate = PollRate { long_ms: 7_000, short_ms: FAST_MS };
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), rate);
    let before = polls(&net, n, 0).len();
    net.run_until(rate.long_ms + 1, "a poll", |net| polls(net, n, 0).len() > before);
    let se = net.nodes[n].short();
    let before = net.nodes[n].commands.len();
    net.run(100);
    for copy in 0..4 {
        net.parents[p].nwk_data(se, &acked_on(COUNTER));
        if copy < 3 {
            net.run(1_600);
        }
    }
    assert_eq!(net.nodes[n].commands.len(), before, "all four copies wait at the parent");
    net.run(7_000);
    assert_eq!(net.nodes[n].commands[before..], [bulb_core::command::Command::On], "carried out once (R22 2.2.8.4.2)");
    assert_eq!(aps_acks(&net, n, COUNTER), 4, "every copy acknowledged (R22 2.2.8.4.3)");
    net.run(7_000);
    assert_eq!(net.nodes[n].commands.len(), before + 1);
}

#[test]
fn a_duplicate_renews_the_window() {
    const COUNTER: u8 = 0x5D;
    let (mut net, p, n) = under_the_simulated_parent(Some(0x01), RATE);
    let se = net.nodes[n].short();
    let before = net.nodes[n].commands.len();
    let mut fetched = vec![];
    for wait in [1, 1, 1, 2] {
        for _ in 0..wait {
            until_the_next_poll(&mut net, n);
        }
        net.run(100);
        net.parents[p].nwk_data(se, &acked_on(COUNTER));
        fetched.push(until_the_next_poll(&mut net, n));
    }
    let gaps: Vec<u32> = fetched.windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!(gaps, [2 * SLOW_MS, 2 * SLOW_MS, 3 * SLOW_MS]);
    net.run(10);
    let ons = net.nodes[n].commands[before..].iter().filter(|c| **c == bulb_core::command::Command::On).count();
    assert_eq!(ons, 2, "the third copy, 20 s after the first but 10 s after the second, is a duplicate; the fourth, 15 s after the third, is new");
    assert_eq!(aps_acks(&net, n, COUNTER), 4);
}

#[cfg(feature = "fragmentation")]
mod fragments {
    use super::*;

    const SCENES: u16 = 0x0005;
    const ACK_WAIT_MS: u32 = 1_600;
    const REASSEMBLY_MS: u32 = 6_400;
    const COUNTER: u8 = 0x71;
    const SEQ: u8 = 0x33;

    fn under_the_coordinator() -> (Net, usize) {
        let mut net = Net::new();
        net.coord.holds_for_sleepy = true;
        let n = sleeper(&mut net, RATE);
        let (id, coord) = (net.nodes[n].id, net.coord.id);
        net.link(id, coord, 255);
        let ext = ext_of(&net, n);
        net.run_until(30_000, "joined the coordinator", |net| net.nodes[n].stack.state() == State::Up && net.coord.devices.iter().any(|d| d.ext == ext && d.announced && d.verified));
        out_of_the_window_after_joining(&mut net, n);
        net.run(2 * SLOW_MS);
        until_the_next_poll(&mut net, n);
        net.run(100);
        (net, n)
    }

    fn add_scene() -> Vec<u8> {
        let mut zcl = vec![0x01, SEQ, 0x00, 0, 0, 1, 0, 0, 100];
        zcl.extend_from_slice(&[b'n'; 100]);
        zcl.extend_from_slice(&[0x08, 0x00, 1, 77]);
        zcl
    }

    fn block(net: &mut Net, short: u16, zcl: &[u8], i: usize) {
        let chunks: Vec<&[u8]> = zcl.chunks(50).collect();
        let mut aps = vec![0xC0, 1];
        aps.extend_from_slice(&SCENES.to_le_bytes());
        aps.extend_from_slice(&0x0104u16.to_le_bytes());
        aps.extend_from_slice(&[1, COUNTER]);
        aps.extend_from_slice(&if i == 0 { [1, chunks.len() as u8] } else { [2, i as u8] });
        aps.extend_from_slice(chunks[i]);
        net.coord.nwk_data(short, &aps);
    }

    fn answered(net: &Net, short: u16) -> usize {
        net.coord.zcl_rx.iter().filter(|(s, c, f)| *s == short && *c == SCENES && f.get(1) == Some(&SEQ)).count()
    }

    fn sent_blocks(net: &Net, n: usize, since: u32) -> Vec<(u32, u8, u8)> {
        let mut out: Vec<(u32, u8, u8)> = vec![];
        let mut seen = vec![];
        for (at, _, h, p) in net.timed_nwk_sent_by(net.nodes[n].id, since) {
            if h.frame_type == nwk::FRAME_DATA && p.first().is_some_and(|fc| fc & 0x83 == 0x80) && !seen.contains(&h.seq) {
                seen.push(h.seq);
                out.push((at, p[8], p[9]));
            }
        }
        out
    }

    #[test]
    fn a_fragmented_request_reaches_a_sleepy_device_without_a_single_block_retry() {
        let (mut net, n) = under_the_coordinator();
        let short = net.nodes[n].short();
        let zcl = add_scene();
        let acks = net.coord.fragment_acks;
        let mut waited = vec![];
        for i in 0..3 {
            let sent = net.now();
            block(&mut net, short, &zcl, i);
            net.run_until(SLOW_MS + 1, "the acknowledgement of the block", |net| net.coord.fragment_acks > acks + i as u32);
            waited.push(net.now() - sent);
        }
        assert!(waited[1..].iter().all(|&w| w < ACK_WAIT_MS), "after the first block each is fetched before its sender would send it again: {waited:?}");
        net.run(500);
        assert_eq!(net.coord.fragment_acks, acks + 3, "each block acknowledged once");
        assert_eq!(answered(&net, short), 1, "the request carried out once");
    }

    #[test]
    fn fast_polling_stops_when_the_transfer_completes_or_expires() {
        let (mut net, n) = under_the_coordinator();
        let short = net.nodes[n].short();
        let zcl = add_scene();
        for i in 0..3 {
            let acks = net.coord.fragment_acks;
            block(&mut net, short, &zcl, i);
            net.run_until(SLOW_MS + 1, "the acknowledgement of the block", |net| net.coord.fragment_acks > acks);
        }
        let done = net.now();
        net.run(2 * SLOW_MS);
        let after = polls(&net, n, done);
        assert!(gaps(&after).iter().all(|&g| g == SLOW_MS), "slow once the transfer is complete: {after:?}");

        until_the_next_poll(&mut net, n);
        net.run(100);
        let acks = net.coord.fragment_acks;
        let before = answered(&net, short);
        block(&mut net, short, &zcl, 0);
        let fetched = until_the_next_poll(&mut net, n);
        net.run_until(100, "the first block acknowledged", |net| net.coord.fragment_acks > acks);
        net.run(REASSEMBLY_MS + 2 * SLOW_MS);
        let during: Vec<(u32, Addr)> = polls(&net, n, fetched).into_iter().filter(|p| p.0 <= fetched + REASSEMBLY_MS).collect();
        assert!(gaps(&during).iter().all(|&g| g <= FAST_MS) && during.len() > 10, "fast while the rest is awaited: {during:?}");
        let last = during.last().unwrap().0;
        let later = polls(&net, n, last + 1);
        assert_eq!(later[0].0, last + SLOW_MS, "slow from the end of the reassembly time (R22 2.2.8.4.5): {later:?}");
        assert_eq!(answered(&net, short), before, "a transfer whose sender gave up delivers nothing");
    }

    #[test]
    fn a_device_that_slept_through_the_senders_retries_delivers_nothing() {
        let (mut net, n) = under_the_coordinator();
        let short = net.nodes[n].short();
        let zcl = add_scene();
        let acks = net.coord.fragment_acks;
        block(&mut net, short, &zcl, 0);
        net.run_until(SLOW_MS + 1, "the first block acknowledged", |net| net.coord.fragment_acks > acks);
        net.run(REASSEMBLY_MS + 10);
        block(&mut net, short, &zcl, 1);
        block(&mut net, short, &zcl, 2);
        net.run(2 * SLOW_MS);
        assert_eq!(net.coord.fragment_acks, acks + 1, "the late blocks belong to no transfer and are not acknowledged");
        assert_eq!(answered(&net, short), 0);
    }

    #[test]
    fn the_last_ack_is_repeated_for_a_block_resent_within_the_persistence_time() {
        let (mut net, n) = under_the_coordinator();
        let short = net.nodes[n].short();
        let zcl = add_scene();
        for i in 0..3 {
            let acks = net.coord.fragment_acks;
            block(&mut net, short, &zcl, i);
            net.run_until(SLOW_MS + 1, "the acknowledgement of the block", |net| net.coord.fragment_acks > acks);
        }
        net.run(1_000);
        let acks = net.coord.fragment_acks;
        block(&mut net, short, &zcl, 2);
        net.run(SLOW_MS);
        assert_eq!(net.coord.fragment_acks, acks + 1, "the last block sent again is acknowledged again");
        assert_eq!(answered(&net, short), 1, "and not carried out twice");
    }

    #[test]
    fn a_fragmented_answer_leaves_a_sleepy_device_block_by_block() {
        let (mut net, n) = under_the_coordinator();
        let short = net.nodes[n].short();
        let request: Vec<u8> = (0..38u16).flat_map(|i| (0x1000 + i).to_le_bytes()).collect();
        let t = net.now();
        let seq = net.coord.zcl(short, 0x0000, 0x00, 0x00, &request);
        net.run(3 * SLOW_MS);
        let rsp = net.coord.last_zcl(short, 0x0000, 0x01).expect("the whole response");
        assert_eq!((rsp[1], rsp.len()), (seq, 3 + 3 * 38));
        let blocks = sent_blocks(&net, n, t);
        assert_eq!(blocks.iter().map(|b| (b.1, b.2)).collect::<Vec<_>>(), [(1, 2), (2, 1)], "each block once, no retry");
        let acked = polls(&net, n, blocks[0].0 + 1)[0].0;
        assert_eq!(acked - blocks[0].0, ANSWER_POLL_MS, "the acknowledgement of the first block fetched by a poll 100 ms after it, long before the block would be sent again");
        let ended = blocks[1].0;
        net.run(2 * SLOW_MS);
        let later = polls(&net, n, ended + FAST_MS + 1);
        assert!(gaps(&later).iter().all(|&g| g == SLOW_MS), "slow after the last acknowledgement: {later:?}");
    }

    #[test]
    fn a_sleepy_device_polls_fast_while_a_block_it_sent_waits_for_its_acknowledgement() {
        let (mut net, n) = under_the_coordinator();
        let short = net.nodes[n].short();
        let request: Vec<u8> = (0..38u16).flat_map(|i| (0x1000 + i).to_le_bytes()).collect();
        net.coord.drop_fragments = 1;
        let t = net.now();
        net.coord.zcl(short, 0x0000, 0x00, 0x00, &request);
        net.run(3 * SLOW_MS);
        assert!(net.coord.last_zcl(short, 0x0000, 0x01).is_some(), "the whole response after the retry");
        let blocks = sent_blocks(&net, n, t);
        assert_eq!(blocks.iter().map(|b| (b.1, b.2)).collect::<Vec<_>>(), [(1, 2), (1, 2), (2, 1)], "the first block sent again once");
        assert_eq!(blocks[1].0 - blocks[0].0, ACK_WAIT_MS);
        let waiting: Vec<(u32, Addr)> = polls(&net, n, blocks[0].0).into_iter().filter(|p| p.0 <= blocks[1].0).collect();
        assert!(waiting.len() >= 3 && gaps(&waiting).iter().all(|&g| g <= FAST_MS), "fast while the block waits (R22 2.5.4.5.5, BDB 3.0.1 6.8): {waiting:?}");
    }
}
