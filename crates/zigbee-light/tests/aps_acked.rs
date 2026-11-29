use crate::application::Rig;
use crate::client::{end_device, send, Heard, Switch};
#[cfg(feature = "sleepy")]
use crate::client::{polls, sleeper, RATE};
use zigbee::aes::Aes128;
use zigbee::mac;
use zigbee::nwk;
use zigbee::stack::limits::{APS_ACKED, TRANSACTIONS};
use zigbee::stack::{Dest, Outcome, SendError, SendOptions, Status};

const ON_OFF: u16 = 0x0006;
const TOGGLE: u8 = 0x02;
const COORDINATOR: Dest = Dest::Node { short: 0x0000, ep: 1 };
const ACK_WAIT_MS: u32 = 1_600;
const TRIES: usize = 4;
#[cfg(feature = "sleepy")]
const ANSWER_POLL_MS: u32 = 100;

fn acked() -> SendOptions {
    SendOptions { aps_ack: true, disable_default_response: true, ..SendOptions::default() }
}

struct Copy {
    at: u32,
    fc: u32,
    aps: Vec<u8>,
}

fn copies(rig: &Rig<Switch>, since: u32) -> Vec<Copy> {
    let air = rig.net.air.borrow();
    let key = Aes128::new(&rig.net.coord.key);
    let mut out: Vec<Copy> = vec![];
    for (at, _, mpdu) in air.log.iter().filter(|e| e.1 == rig.port && e.0 >= since) {
        let Some((mh, off)) = mac::Header::parse(mpdu).filter(|(mh, _)| mh.frame_type == mac::FRAME_DATA) else {
            continue;
        };
        let _ = mh;
        let p = &mpdu[off..];
        let Some((h, hl)) = nwk::Header::parse(p).filter(|(h, _)| h.security && h.frame_type == nwk::FRAME_DATA) else {
            continue;
        };
        let _ = h;
        let Some(aux) = nwk::parse_aux(p, hl) else {
            continue;
        };
        let mut frame = p.to_vec();
        let Some(len) = nwk::unsecure(&key, &aux, &mut frame, hl) else {
            continue;
        };
        let aps = frame[hl + nwk::AUX_LEN..hl + nwk::AUX_LEN + len].to_vec();
        if aps.first().is_some_and(|fc| fc & 0x43 == 0x40) && out.last().is_none_or(|c| c.fc != aux.counter) {
            out.push(Copy { at: *at, fc: aux.counter, aps });
        }
    }
    out
}

fn ack_of(aps: &[u8]) -> Vec<u8> {
    vec![0x02, aps[6], aps[2], aps[3], aps[4], aps[5], aps[1], aps[7]]
}

fn ack_from(rig: &mut Rig<Switch>, src: u16, ack: &[u8]) {
    let mut h = rig.net.coord.header(nwk::FRAME_DATA, rig.short(), 30);
    h.src = src;
    rig.net.coord.nwk_send(h, ack, None);
}

fn sent_of(rig: &Rig<Switch>) -> Vec<Heard> {
    rig.stack.app().heard.iter().filter(|h| matches!(h, Heard::Sent(..))).cloned().collect()
}

#[test]
fn an_acknowledged_send_asks_for_the_acknowledgement_and_is_told_only_when_it_comes() {
    let mut rig = end_device(false);
    let sent_at = rig.net.now();
    let handle = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], acked()).expect("sent");
    rig.run(20);
    let sent = copies(&rig, sent_at);
    assert_eq!(sent.len(), 1, "one copy so far");
    assert_eq!(sent[0].aps[0], 0x40, "an APS data frame with the acknowledgement request bit (R22 2.2.5.1.1.4)");
    assert_eq!(sent_of(&rig), [], "the acknowledgement of the parent at the MAC tells nothing yet");
    let ack = ack_of(&sent[0].aps);
    ack_from(&mut rig, 0x0000, &ack);
    rig.run(20);
    assert_eq!(sent_of(&rig), [Heard::Sent(handle, Outcome::Delivered)], "the APS acknowledgement of the destination");
    rig.run(4 * ACK_WAIT_MS);
    assert_eq!(copies(&rig, sent_at).len(), 1, "never sent again");
    assert_eq!(sent_of(&rig).len(), 1, "told once");
}

#[test]
fn an_acknowledged_send_to_a_broadcast_address_goes_once_without_the_request_and_waits_for_nothing() {
    let mut rig = end_device(false);
    let since = rig.net.now();
    let options = SendOptions { aps_ack: true, ..SendOptions::default() };
    let handle = send(&mut rig, Dest::Node { short: nwk::BROADCAST_RX_ON, ep: 0xFF }, ON_OFF, TOGGLE, &[], options).expect("sent");
    for _ in 0..APS_ACKED {
        assert!(send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], acked()).is_ok(), "the broadcast holds no frame waiting for an acknowledgement");
    }
    rig.run(TRIES as u32 * ACK_WAIT_MS + 20);
    let broadcasts: Vec<Vec<u8>> = rig.net.nwk_sent_by(rig.port, since).into_iter().filter(|(_, h, _)| h.frame_type == nwk::FRAME_DATA && h.dst == nwk::BROADCAST_RX_ON).map(|(_, _, p)| p).collect();
    assert_eq!(broadcasts.len(), 1, "one copy, no retries (R22 2.2.8.4.4 is for unicasts)");
    assert_eq!(broadcasts[0][0] & 0x4C, 0x08, "broadcast delivery, no acknowledgement request (R22 2.2.5.1.1.4)");
    let sent = sent_of(&rig);
    assert_eq!(sent[0], Heard::Sent(handle, Outcome::Delivered), "told as soon as the parent took it, not after apscAckWaitDuration");
    assert_eq!(sent[1..].iter().filter(|h| matches!(h, Heard::Sent(_, Outcome::NoAck))).count(), APS_ACKED, "the unicasts after them waited for their acknowledgements: {sent:?}");
}

#[test]
fn without_an_ack_the_frame_is_sent_four_times_and_fails() {
    let mut rig = end_device(false);
    let sent_at = rig.net.now();
    let handle = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], acked()).expect("sent");
    rig.run(TRIES as u32 * ACK_WAIT_MS - 10);
    assert_eq!(sent_of(&rig), [], "still waiting after the last copy");
    rig.run(20);
    assert_eq!(sent_of(&rig), [Heard::Sent(handle, Outcome::NoAck)], "apscMaxFrameRetries spent (R22 2.2.8.4.4)");
    let sent = copies(&rig, sent_at);
    assert_eq!(sent.len(), TRIES, "the first and apscMaxFrameRetries retries");
    let gaps: Vec<u32> = sent.windows(2).map(|w| w[1].at - w[0].at).collect();
    assert_eq!(gaps, [ACK_WAIT_MS; TRIES - 1], "apscAckWaitDuration apart");
    assert!(sent.iter().all(|c| c.aps[..8] == sent[0].aps[..8] && c.aps[8..] == sent[0].aps[8..]), "the same APS counter and payload each time");
    assert!(sent.windows(2).all(|w| w[1].fc > w[0].fc), "each copy under a greater frame counter: {:?}", sent.iter().map(|c| c.fc).collect::<Vec<_>>());
    rig.run(4 * ACK_WAIT_MS);
    assert_eq!(copies(&rig, sent_at).len(), TRIES, "and never again");
}

#[test]
fn an_ack_for_another_cluster_endpoint_counter_or_node_or_with_a_false_mic_confirms_nothing() {
    let mut rig = end_device(false);
    let sent_at = rig.net.now();
    let handle = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], acked()).expect("sent");
    rig.run(20);
    let ack = ack_of(&copies(&rig, sent_at)[0].aps);
    let mut cluster = ack.clone();
    cluster[2] ^= 1;
    let mut src_ep = ack.clone();
    src_ep[6] ^= 2;
    let mut dst_ep = ack.clone();
    dst_ep[1] ^= 2;
    let mut counter = ack.clone();
    counter[7] = counter[7].wrapping_add(1);
    let mut fragment = ack.clone();
    fragment[0] = 0x82;
    fragment.extend_from_slice(&[0x01, 0x00, 0x01]);
    let mut forged = ack.clone();
    forged[0] = 0x22;
    forged.push(0x25);
    forged.extend_from_slice(&0x0000_1000u32.to_le_bytes());
    forged.extend_from_slice(&crate::sim::COORD_EXT.to_le_bytes());
    forged.extend_from_slice(&[0xA5; 4]);
    for wrong in [&cluster, &src_ep, &dst_ep, &counter, &fragment, &forged] {
        ack_from(&mut rig, 0x0000, wrong);
    }
    ack_from(&mut rig, 0x4444, &ack);
    rig.run(ACK_WAIT_MS);
    assert_eq!(sent_of(&rig), [], "nothing confirmed");
    assert_eq!(copies(&rig, sent_at).len(), 2, "and the frame sent again at its time");
    ack_from(&mut rig, 0x0000, &ack);
    rig.run(20);
    assert_eq!(sent_of(&rig), [Heard::Sent(handle, Outcome::Delivered)], "the right one does");
    rig.run(2 * ACK_WAIT_MS);
    assert_eq!(copies(&rig, sent_at).len(), 2);
}

#[test]
fn an_answer_before_the_ack_ends_the_retries_and_tells_the_send_delivered_first() {
    let mut rig = end_device(false);
    let sent_at = rig.net.now();
    let options = SendOptions { await_ms: 3_000, disable_default_response: false, ..acked() };
    let handle = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], options).expect("sent");
    rig.run(20);
    let aps = rig.net.coord.aps_frame(0x00, 1, ON_OFF, 0x0104, 1, &[0x18, handle.seq(), 0x0B, TOGGLE, 0x00]);
    rig.net.coord.nwk_data(rig.short(), &aps);
    rig.run(20);
    assert_eq!(rig.stack.app().heard, [Heard::Sent(handle, Outcome::Delivered), Heard::DefaultResponse(handle, TOGGLE, Status::SUCCESS)], "the answer proves the delivery");
    rig.run(4 * ACK_WAIT_MS);
    assert_eq!(copies(&rig, sent_at).len(), 1, "no retry after the answer");
    assert_eq!(rig.stack.app().heard.len(), 2);
}

#[test]
fn a_wait_shorter_than_the_acknowledgement_is_told_unanswered_after_the_sent() {
    let mut rig = end_device(false);
    let options = SendOptions { await_ms: 100, ..acked() };
    let handle = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], options).expect("sent");
    rig.run(TRIES as u32 * ACK_WAIT_MS + 20);
    assert_eq!(rig.stack.app().heard, [Heard::Sent(handle, Outcome::NoAck), Heard::Unanswered(handle)]);
}

#[test]
fn the_frames_waiting_for_an_ack_are_counted_and_one_more_is_busy() {
    let mut rig = end_device(false);
    const { assert!(APS_ACKED < TRANSACTIONS, "the frames waiting for an acknowledgement, not the transactions, run out first") };
    let handles: Vec<_> = (0..APS_ACKED).map(|_| send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], acked()).expect("room")).collect();
    assert_eq!(send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], acked()), Err(SendError::Busy));
    assert!(send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], SendOptions::default()).is_ok(), "one without the acknowledgement still goes");
    assert!(send(&mut rig, Dest::Group(0x1234), ON_OFF, TOGGLE, &[], acked()).is_ok(), "and one to a group, which is never acknowledged (R22 2.2.8.4.3)");
    rig.run(TRIES as u32 * ACK_WAIT_MS + 20);
    for h in handles {
        assert!(rig.stack.app().heard.contains(&Heard::Sent(h, Outcome::NoAck)));
    }
    assert!(send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], acked()).is_ok(), "room again after the failures");
}

#[test]
fn an_acknowledged_send_to_bindings_needs_room_for_each_node_and_is_told_after_the_last_ack() {
    let mut rig = Rig::joined(Switch::default());
    for ext in [crate::sim::COORD_EXT, 0x00124B00_0000_0B0B, 0x00124B00_0000_0C0C].iter().take(APS_ACKED + 1) {
        assert_eq!(crate::client::bind_node(&mut rig, ON_OFF, *ext), 0x00);
    }
    assert_eq!(send(&mut rig, Dest::Bindings, ON_OFF, TOGGLE, &[], acked()), Err(SendError::Busy), "three bound nodes, room for two");
    let mut rig = Rig::joined(Switch::default());
    assert_eq!(crate::client::bind_node(&mut rig, ON_OFF, crate::sim::COORD_EXT), 0x00);
    rig.stack.app_mut().heard.clear();
    let sent_at = rig.net.now();
    let handle = send(&mut rig, Dest::Bindings, ON_OFF, TOGGLE, &[], acked()).expect("sent");
    rig.run(20);
    assert_eq!(sent_of(&rig), []);
    let ack = ack_of(&copies(&rig, sent_at)[0].aps);
    ack_from(&mut rig, 0x0000, &ack);
    rig.run(20);
    assert_eq!(sent_of(&rig), [Heard::Sent(handle, Outcome::Delivered)]);
}

#[test]
fn a_frame_waiting_for_its_ack_is_a_deadline_of_the_stack() {
    let mut rig = end_device(false);
    rig.run(1_000);
    let sent_at = rig.net.now();
    send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], acked()).expect("sent");
    let at = rig.stack.next_deadline(sent_at);
    assert!(at.is_some_and(|at| at.wrapping_sub(sent_at) <= ACK_WAIT_MS), "the retry is a deadline: {at:?} from {sent_at}");
    rig.net.run(ACK_WAIT_MS);
    rig.stack.step();
    assert_eq!(copies(&rig, sent_at).len(), 2, "sent again in the step of its deadline");
}

#[cfg(feature = "sleepy")]
#[test]
fn an_acknowledged_send_is_confirmed_when_the_ack_comes_at_the_next_poll() {
    let mut rig = sleeper();
    let sent_at = rig.net.now();
    let handle = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], acked()).expect("sent");
    rig.run(5);
    let ack = ack_of(&copies(&rig, sent_at)[0].aps);
    rig.net.coord.nwk_data(rig.short(), &ack);
    rig.run(100 - 5 - 1);
    assert_eq!(sent_of(&rig), [], "the acknowledgement waits at the parent");
    rig.run(10);
    assert_eq!(sent_of(&rig), [Heard::Sent(handle, Outcome::Delivered)], "fetched by the poll 100 ms after the send");
    assert_eq!(polls(&rig, sent_at), [sent_at + 100]);
    rig.run(RATE.long_ms);
    assert_eq!(copies(&rig, sent_at).len(), 1, "no retry");
}

#[cfg(feature = "sleepy")]
#[test]
fn fast_polling_ends_with_the_confirmation_or_the_failure() {
    let mut rig = sleeper();
    let sent_at = rig.net.now();
    send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], acked()).expect("sent");
    rig.run(2 * ACK_WAIT_MS + 50);
    let fast = polls(&rig, sent_at);
    assert!(fast.windows(2).all(|w| w[1] - w[0] <= RATE.short_ms + ANSWER_POLL_MS) && fast.len() > 10, "fast while it waits, and 100 ms after each copy: {fast:?}");
    let ack = ack_of(&copies(&rig, sent_at)[0].aps);
    rig.net.coord.nwk_data(rig.short(), &ack);
    rig.run(RATE.short_ms + 10);
    let fetched = *polls(&rig, sent_at).last().unwrap();
    rig.run(fetched + RATE.long_ms + 10 - rig.net.now());
    assert_eq!(polls(&rig, fetched + 1), [fetched + RATE.long_ms], "slow from the confirmation on");

    let sent_at = rig.net.now();
    let handle = send(&mut rig, COORDINATOR, ON_OFF, TOGGLE, &[], acked()).expect("sent");
    let failed_at = sent_at + TRIES as u32 * ACK_WAIT_MS;
    while !rig.stack.app().heard.contains(&Heard::Sent(handle, Outcome::NoAck)) {
        rig.run(1);
    }
    assert!((failed_at..=failed_at + 1).contains(&rig.net.now()), "told at the end of the last wait: {} for {failed_at}", rig.net.now());
    let during = polls(&rig, sent_at);
    assert!(during.windows(2).all(|w| w[1] - w[0] <= RATE.short_ms + ANSWER_POLL_MS), "fast to the end: {during:?}");
    let last = *during.last().unwrap();
    rig.run(last + RATE.long_ms + 10 - rig.net.now());
    assert_eq!(polls(&rig, last + 1), [last + RATE.long_ms], "slow after the failure");
}
