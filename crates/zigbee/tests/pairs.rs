use bulb_core::command::Command;
use crate::sim::*;
use crate::sim::leap;
use zigbee::mac::{self, Addr, Role};
use zigbee::nwk;
use zigbee::stack::{CommissioningStatus, EndDeviceTimeout, PollRate, State};

const AWAKE: Role = Role::EndDevice { rx_on_when_idle: true };
const SLEEPY: Role = Role::EndDevice { rx_on_when_idle: false };
const POLL_MS: u32 = 5_000;
const RATE: PollRate = PollRate { long_ms: POLL_MS, short_ms: 500 };
const ON_OFF: u16 = 0x0006;
const TOGGLE: u8 = 0x02;
const NO_DEFAULT_RESPONSE: u8 = 0x11;
const ZDO_MGMT_LQI: u16 = 0x0031;
const ZDO_MGMT_LEAVE: u16 = 0x0034;
const ZDO_NWK_ADDR: u16 = 0x0000;
const ZDO_IEEE_ADDR: u16 = 0x0001;
const ZDO_PARENT_ANNCE: u16 = 0x001F;
const DEVICE_LEFT: u8 = 0x02;
const SECURED_REJOIN: u8 = 0x00;
const LEAVE_REJOIN: u8 = 0x60;
const LEAVE_REMOVE: u8 = 0x40;
const OUR_PARENT_INFORMATION: u8 = 0x01;
const PERSISTENCE_MS: u32 = 7_680;
const SLOW_MS: u32 = 20_000;
const WINDOW_AFTER_JOINING_MS: u32 = 600_000;
const RX_PER_POLL_MS: u64 = 60;

const SCENARIOS: &str = include_str!("parent.rs");
const MIRRORS: &str = include_str!("pairs.rs");

const MIRRORED: &[&str] = &[
    "nobody_joins_through_the_bulb_while_the_network_is_closed",
    "a_sleepy_end_device_joins_and_is_reported_to_the_trust_center",
    "frames_for_a_sleeping_child_wait_for_its_poll",
    "a_childs_frames_are_routed_and_route_requests_for_it_are_answered",
    "broadcasts_to_all_devices_are_kept_for_sleeping_children",
    "a_broadcast_for_sleeping_children_is_held_once_and_reaches_each_of_them_once",
    "a_broadcast_waits_for_a_sleeping_child_only_for_the_persistence_time",
    "the_child_table_shows_in_the_neighbor_list_and_survives_a_power_cycle",
    "a_child_that_stops_polling_is_forgotten_and_told_to_rejoin_when_it_polls_again",
    "a_child_that_leaves_is_reported_only_if_it_does_not_mean_to_come_back",
    "a_device_with_the_key_rejoins_without_permit_joining",
    "a_child_that_listens_when_idle_gets_its_frames_at_once",
    "a_secured_rejoin_of_a_child_is_reported_to_the_trust_center",
    "a_child_whose_address_another_device_claims_is_given_a_new_one",
    "after_a_restart_children_that_moved_are_given_up",
    "after_a_power_cut_for_everyone_no_router_gives_up_a_child_it_has_not_heard_yet",
    "a_child_that_announces_itself_through_another_router_is_given_up",
    "address_requests_are_answered_for_end_device_children",
    "a_childs_frames_to_a_concentrator_are_preceded_by_a_route_record",
    "a_child_the_trust_center_removes_is_told_to_leave",
    "mgmt_leave_req_about_a_child_sends_the_child_a_leave",
    "of_two_frames_waiting_for_a_child_the_first_goes_with_frame_pending_and_the_second_without",
];

const BREAKS_THE_PROTOCOL: &str = "the scripted child breaks the protocol on purpose, which our end device never does";
const TABLE_LIMITS: &str = "fills the parent's tables or pool to their limits with frames held for children that do not poll, which needs a child that polls only when told";
const HAND_MADE: &str = "the child's frame is made by hand to stage a case our end device cannot be brought into";

const ROUTER_ALONE: &str = "times the router's own frames and radio after its restart, a child silent all the while";

const LEFT_TO_THE_ZED: &[(&str, &str)] = &[
    ("after_a_restart_link_status_goes_within_three_to_four_seconds_and_the_parent_annce_within_ten_to_twenty", ROUTER_ALONE),
    ("the_radio_is_told_the_children_restored_at_a_start_before_any_frame_is_heard", ROUTER_ALONE),
    ("one_child_holds_at_most_its_allowance_and_keeps_its_newest_frames", TABLE_LIMITS),
    ("a_full_pool_takes_room_from_the_child_that_holds_most", TABLE_LIMITS),
    ("a_full_pool_gives_up_first_the_frames_of_children_not_expected_in_time", TABLE_LIMITS),
    ("a_frame_its_child_would_not_be_there_for_does_not_take_the_place_of_one_it_would", TABLE_LIMITS),
    ("a_leave_for_an_unknown_end_device_waits_for_a_poll_that_takes_it", "polls under an address the parent does not acknowledge (the port's filter set by hand) and as strangers that never joined"),
    ("a_leave_for_a_stranger_never_takes_the_place_of_a_childs_frame", TABLE_LIMITS),
    ("a_device_that_rejoins_is_not_handed_the_leave_that_waited_for_it", "a Rejoin Request while a Leave waits for a poll the child made from an address the parent does not acknowledge"),
    ("an_end_device_the_bulb_does_not_know_is_not_served_and_told_to_rejoin", "frames with and without the end device initiator bit from a child the parent forgot, at the test's choosing"),
    ("a_child_that_lost_the_network_key_gets_it_back_through_its_parent", "a rejoin in the clear without the network key: our end device keeps its key in NV (a Trust Center rejoin is SEC's)"),
    ("an_orphaned_child_is_told_where_its_network_is", "an orphan scan: our end device finds its parent again by a NWK Rejoin Request (R22 3.6.1.4.2), never by an orphan scan (3.6.1.4.3)"),
    ("more_children_claimed_than_fit_in_one_parent_annce_rsp_are_claimed_in_several", "ten children only listed by IEEE address in a Parent_annce made up by the coordinator"),
    ("after_a_restart_more_children_than_fit_are_announced_in_several_parent_annces", "twelve children that keep still while three Parent_annce rounds are counted"),
    ("a_child_whose_frames_come_through_another_router_is_given_up", "frames through a new parent without a Device_annce: our end device announces itself after every rejoin (R22 3.6.1.4.2.2)"),
    ("the_echo_of_a_childs_broadcast_does_not_make_it_a_stranger", "a Device_annce sent again while nothing changed, to see the second router's echo"),
    ("a_child_announced_under_another_address_is_given_up", "a Device_annce of the child's IEEE address under an address it does not have"),
    ("a_childs_counter_starts_anew_under_a_key_whose_number_was_used_before", "a key sequence number used again with counters set by hand"),
    ("a_child_not_heard_since_a_power_cycle_is_still_read_under_the_previous_key", "frames under a previous key timed against a key switch"),
    ("update_device_goes_out_in_both_forms_while_the_link_key_is_the_global_one", "a child that never exchanges its link key"),
    ("a_child_that_is_not_authenticated_yet_is_removed_without_a_leave", "a child stopped between its association and its key, which ours goes through at once"),
    ("a_bad_timeout_request_is_answered_with_incorrect_value", BREAKS_THE_PROTOCOL),
    ("a_rejoin_request_in_the_clear_changes_nothing_that_is_known_of_a_device", BREAKS_THE_PROTOCOL),
    ("a_rejoin_request_in_the_clear_does_not_make_the_bulb_forget_a_router", BREAKS_THE_PROTOCOL),
    ("a_rejoin_is_refused_when_there_is_no_room_for_another_child", TABLE_LIMITS),
    ("nobody_gets_the_network_key_by_a_rejoin_in_the_clear_where_there_is_no_trust_center", BREAKS_THE_PROTOCOL),
    ("a_network_without_a_trust_center_has_no_key_commands", "a distributed network, which our end device does not join"),
    ("a_device_that_associates_again_keeps_its_address_if_it_is_the_same_kind_of_device", "an association of the same IEEE address as a router and as an end device in turn"),
    ("a_broadcast_held_for_many_sleeping_children_lists_each_of_them_as_waiting", TABLE_LIMITS),
    ("a_parent_annce_cut_short_claims_nothing_even_when_it_names_many_children", HAND_MADE),
    ("a_rejoin_request_without_the_extended_source_or_capability_is_not_answered", BREAKS_THE_PROTOCOL),
    ("a_child_removed_while_a_broadcast_waits_for_it_leaves_the_broadcast_to_the_others", "a removal timed between a broadcast held and the poll that takes it"),
    ("a_timeout_request_cut_short_is_not_answered", BREAKS_THE_PROTOCOL),
    ("mgmt_lqi_lists_the_router_neighbours_and_then_the_end_device_children", "children counted past one Mgmt_Lqi_rsp, which the table of the scripted children fills"),
    ("mgmt_leave_for_a_child_passes_rejoin_and_remove_children_on_in_the_leave", "the options of a Leave read off the frame the parent holds, before any child takes it"),
    ("a_failed_parent_annce_rsp_takes_no_child_away", HAND_MADE),
    ("a_child_that_was_sent_away_is_no_longer_listed_as_associated", "a removal of a child that never polls again"),
    ("a_full_child_table_takes_the_capacity_out_of_the_beacon", TABLE_LIMITS),
    ("a_rejoining_child_keeps_its_address_unless_it_is_taken_or_reserved", "Rejoin Requests from addresses chosen to be taken or reserved"),
    ("with_end_devices_not_allowed_a_new_one_cannot_rejoin_but_a_known_one_can", "a stranger's Rejoin Request into a parent that allows no end devices"),
    ("a_child_given_up_takes_its_waiting_frames_with_it", "frames held for a child that stops polling while they wait"),
    ("a_child_timeout_of_fourteen_is_taken_and_fifteen_refused", BREAKS_THE_PROTOCOL),
    ("a_childs_own_broadcast_is_not_held_for_it", "a broadcast to every device (0xFFFF) of the child's own, which our end device does not send"),
    ("a_refused_rejoin_reaches_a_device_that_listens_at_once", "a Rejoin Request from a stranger into a full table"),
    ("an_unknown_device_rejoining_without_a_key_is_admitted_and_a_timeout_request_out_of_range_is_refused", BREAKS_THE_PROTOCOL),
    ("a_refusal_waiting_for_a_device_that_is_no_child_does_not_count_against_a_childs_frames", TABLE_LIMITS),
    ("a_child_asking_to_associate_again_gets_the_answer_when_it_polls_under_its_short_address", "an Association Request of a joined child, which ours makes only off a network"),
    ("a_poll_without_a_source_address_takes_no_frame", BREAKS_THE_PROTOCOL),
    ("the_devices_with_frames_waiting_are_published_once_each_and_an_unknown_one_by_its_extended_address", TABLE_LIMITS),
    ("a_child_with_a_timeout_of_ten_seconds_is_gone_the_millisecond_after_ten_seconds_of_silence_however_the_stack_is_polled", "silence timed to the millisecond against the parent's ageing"),
];

fn functions(source: &str) -> Vec<(String, bool, &str)> {
    let mut out = vec![];
    let mut rest = source;
    while let Some(at) = rest.find("\nfn ") {
        let test = rest[..at].ends_with("#[test]");
        let from = &rest[at + 4..];
        let name = &from[..from.find(['(', '<']).unwrap()];
        let end = from.find("\n}\n").map_or(from.len(), |e| e + 3);
        out.push((name.to_string(), test, &from[..end]));
        rest = &from[end..];
    }
    out
}

fn names(body: &str, name: &str) -> bool {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    body.match_indices(name).any(|(at, _)| !body[..at].ends_with(ident) && !body[at + name.len()..].starts_with(ident))
}

fn scenarios_with_an_end_device_child() -> Vec<String> {
    let all = functions(SCENARIOS);
    let mut makers: Vec<String> = vec![];
    loop {
        let calls = |body: &str| body.contains("Zed::new(") || makers.iter().any(|m| names(body, m));
        let more: Vec<String> = all.iter().filter(|(name, test, body)| !test && !makers.contains(name) && calls(body)).map(|f| f.0.clone()).collect();
        if more.is_empty() {
            break;
        }
        makers.extend(more);
    }
    let calls = |body: &str| body.contains("Zed::new(") || makers.iter().any(|m| names(body, m));
    all.iter().filter(|(_, test, body)| *test && calls(body)).map(|f| f.0.clone()).collect()
}

#[test]
fn every_scenario_of_the_parent_with_an_end_device_child_is_mirrored_or_left_to_the_zed_for_a_reason() {
    let scenarios = scenarios_with_an_end_device_child();
    let mirrors: Vec<String> = functions(MIRRORS).into_iter().filter(|f| f.1).map(|f| f.0).collect();
    for name in MIRRORED {
        assert!(scenarios.iter().any(|s| s == name), "{name} is no scenario of parent.rs with an end device child");
        assert!(mirrors.iter().any(|m| m == name), "{name} has no mirror in pairs.rs");
        assert!(!LEFT_TO_THE_ZED.iter().any(|(e, _)| e == name), "{name} both mirrored and left to the Zed");
    }
    let strays: Vec<&str> = LEFT_TO_THE_ZED.iter().map(|e| e.0).filter(|name| !scenarios.iter().any(|s| s == name)).collect();
    assert!(strays.is_empty(), "left to the Zed but no scenario of parent.rs with an end device child: {strays:?}");
    assert!(LEFT_TO_THE_ZED.iter().all(|e| !e.1.is_empty()));
    let unsorted: Vec<&String> = scenarios.iter().filter(|s| !MIRRORED.contains(&s.as_str()) && !LEFT_TO_THE_ZED.iter().any(|(e, _)| e == s)).collect();
    assert!(unsorted.is_empty(), "scenarios of parent.rs with an end device child, neither mirrored nor left to the Zed: {unsorted:?}");
    assert_eq!(MIRRORED.len(), scenarios.len() - LEFT_TO_THE_ZED.len(), "the mirrors are the scenarios with an end device child but the exceptions");
}

fn ext_of(net: &Net, n: usize) -> u64 {
    net.air.borrow().ports[net.nodes[n].id].ext
}

fn open_network() -> (Net, usize) {
    let mut net = Net::new();
    let a = net.join_node();
    net.coord.permit(240);
    net.run(600);
    (net, a)
}

fn child_of(net: &mut Net, routers: &[usize], role: Role, rate: PollRate) -> usize {
    let n = net.add_end_device(role);
    net.nodes[n].stack.set_poll(rate);
    let id = net.nodes[n].id;
    for (k, r) in routers.iter().enumerate() {
        let r = net.nodes[*r].id;
        net.link(id, r, 255 - 50 * k as u8);
    }
    let (ext, sa) = (ext_of(net, n), net.nodes[routers[0]].short());
    net.run_until(60_000, "our end device joined our router and exchanged its link key", |net| {
        let s = &net.nodes[n].stack;
        s.state() == State::Up
            && s.parent_address() == sa
            && s.commissioning_status() == CommissioningStatus::Success
            && s.end_device_timeout().is_some()
            && net.coord.devices.iter().any(|d| d.ext == ext && d.announced && d.verified)
    });
    if role == SLEEPY {
        net.run_until(WINDOW_AFTER_JOINING_MS, "the fast polls after the join are over", |net| net.nodes[n].stack.fast_poll_until(net.now()).is_none());
    }
    for k in routers.iter().copied().chain([n]) {
        net.nodes[k].commands.clear();
        net.nodes[k].command_frames.clear();
    }
    n
}

fn our_child(role: Role) -> (Net, usize, usize) {
    let (mut net, a) = open_network();
    let n = child_of(&mut net, &[a], role, RATE);
    (net, a, n)
}

fn second_router(net: &mut Net) -> usize {
    net.coord.permit(240);
    let b = net.join_node();
    net.run(1_000);
    b
}

fn lqi_entries(net: &mut Net, a: usize) -> Vec<Vec<u8>> {
    let sa = net.nodes[a].short();
    let mut entries = vec![];
    loop {
        let seq = net.coord.zdo(sa, ZDO_MGMT_LQI, &[entries.len() as u8]);
        net.run(300);
        let rsp = net.coord.last_zdo(sa, 0x8031).expect("Mgmt_Lqi_rsp");
        assert_eq!(&rsp[..2], &[seq, 0x00]);
        let (total, count) = (rsp[2] as usize, rsp[4] as usize);
        entries.extend(rsp[5..].chunks(22).take(count).map(<[u8]>::to_vec));
        if count == 0 || entries.len() >= total {
            return entries;
        }
    }
}

fn children_listed(net: &mut Net, a: usize) -> Vec<(u64, u16, u8)> {
    let entries = lqi_entries(net, a);
    let children = entries.iter().filter(|e| e[18] >> 4 & 0x07 == 0x01);
    children.map(|e| (u64::from_le_bytes(e[8..16].try_into().unwrap()), u16::from_le_bytes([e[16], e[17]]), e[18])).collect()
}

fn both_ends_agree(net: &mut Net, a: usize, n: usize) {
    let (sa, ea, se, ext) = (net.nodes[a].short(), ext_of(net, a), net.nodes[n].short(), ext_of(net, n));
    let s = &net.nodes[n].stack;
    assert_eq!((s.state(), s.parent_address(), s.parent_ieee()), (State::Up, sa, Some(ea)), "the child: up, under the router");
    assert_eq!(s.parent_information(), OUR_PARENT_INFORMATION, "the child knows its parent keeps it alive by its polls");
    let listed = children_listed(net, a);
    let mine: Vec<&(u64, u16, u8)> = listed.iter().filter(|c| c.0 == ext).collect();
    assert_eq!(mine.len(), 1, "the router lists the child once: {listed:x?}");
    assert_eq!(mine[0].1, se, "under the address the child has");
    let rx_on = net.nodes[n].stack.role() == AWAKE;
    assert_eq!(mine[0].2 & 0x03, 0x02, "as an end device");
    assert_eq!(mine[0].2 >> 2 & 0x03, rx_on as u8, "listening when idle as the child does");
    let polled = net.air.borrow().ports[net.nodes[a].id].poll_children.clone().unwrap_or_default();
    assert!(polled.contains(&se), "the router's radio takes the child's polls for a child's: {polled:x?}");
}

fn toggles(net: &Net, n: usize) -> usize {
    net.nodes[n].commands.iter().filter(|c| matches!(c, Command::Toggle | Command::On | Command::Off)).count()
}

fn toggle(net: &mut Net, dst: u16) {
    net.coord.zcl(dst, ON_OFF, NO_DEFAULT_RESPONSE, TOGGLE, &[]);
}

fn polls_by(net: &Net, n: usize, since: u32) -> Vec<(usize, u32)> {
    let air = net.air.borrow();
    let port = net.nodes[n].id;
    let polls = air.log.iter().enumerate().filter(|(_, e)| e.1 == port && e.0 >= since);
    polls
        .filter(|(_, (_, _, f))| mac::Header::parse(f).is_some_and(|(h, off)| h.frame_type == mac::FRAME_CMD && f.get(off) == Some(&mac::CMD_DATA_REQ)))
        .map(|(i, e)| (i, e.0))
        .collect()
}

fn data_to(net: &Net, from: usize, short: u16, since: u32) -> Vec<(usize, u32, bool)> {
    let air = net.air.borrow();
    let port = net.nodes[from].id;
    let aes = zigbee::aes::Aes128::new(&net.coord.key);
    let on_off = |mpdu: &[u8], off: usize| {
        let p = &mpdu[off..];
        let Some((h, hl)) = nwk::Header::parse(p).filter(|(h, _)| h.frame_type == nwk::FRAME_DATA && h.security) else { return false };
        let Some(aux) = nwk::parse_aux(p, hl) else { return false };
        let mut frame = p.to_vec();
        let at = hl + nwk::AUX_LEN;
        (h.dst == short || nwk::is_broadcast(h.dst)) && nwk::unsecure(&aes, &aux, &mut frame, hl).is_some_and(|len| len >= 4 && frame[at] & 0x03 == 0x00 && frame[at + 2..at + 4] == ON_OFF.to_le_bytes())
    };
    let frames = air.log.iter().enumerate().filter(|(_, e)| e.1 == port && e.0 >= since);
    frames
        .filter_map(|(i, (at, _, f))| mac::Header::parse(f).filter(|(h, off)| h.frame_type == mac::FRAME_DATA && h.dst == Addr::Short(short) && on_off(f, *off)).map(|(h, _)| (i, *at, h.pending)))
        .collect()
}

fn pending_acked(net: &Net, poll: usize) -> Option<bool> {
    net.air.borrow().acks.iter().find(|a| a.after == poll).map(|a| a.frame_pending)
}

fn leaves_to(net: &Net, a: usize, short: u16, since: u32) -> Vec<(Option<u64>, u8)> {
    let sent = net.nwk_sent_by(net.nodes[a].id, since);
    sent.into_iter().filter(|(_, h, p)| h.dst == short && h.frame_type == nwk::FRAME_CMD && p.first() == Some(&nwk::CMD_LEAVE)).map(|(_, h, p)| (h.dst_ext, p[1])).collect()
}

fn nwk_commands_by(net: &Net, n: usize, since: u32, cmd: u8) -> Vec<(u32, mac::Header, nwk::Header, Vec<u8>)> {
    let sent = net.timed_nwk_sent_by(net.nodes[n].id, since);
    sent.into_iter().filter(|e| e.2.frame_type == nwk::FRAME_CMD && e.3.first() == Some(&cmd)).collect()
}

fn left_reports(net: &Net) -> Vec<(u16, u64, u8)> {
    net.coord.updates.iter().filter(|u| u.2 == DEVICE_LEFT).cloned().collect()
}

fn reads_on_off(net: &mut Net, n: usize, within: u32) -> bool {
    let se = net.nodes[n].short();
    net.coord.zcl_rx.clear();
    net.coord.zcl(se, ON_OFF, 0x00, 0x00, &[0x00, 0x00]);
    for _ in 0..within / 10 {
        net.run(10);
        if net.coord.last_zcl(se, ON_OFF, 0x01).is_some() {
            return true;
        }
    }
    false
}

fn listened_ms(net: &Net, n: usize) -> u64 {
    net.listening(n).ms as u64
}

#[cfg(feature = "sleepy")]
#[test]
fn a_sleepy_end_device_joins_and_is_reported_to_the_trust_center() {
    let (mut net, a, n) = our_child(SLEEPY);
    let (sa, se, ext) = (net.nodes[a].short(), net.nodes[n].short(), ext_of(&net, n));
    let d = net.coord.devices.iter().find(|d| d.ext == ext).expect("Update-Device reached the Trust Center");
    assert_eq!((d.short, d.parent, d.announced, d.verified), (se, Some(sa), true, true));
    assert_eq!(net.nodes[a].stack.child_count(), 1);
    assert_eq!(net.nodes[n].stack.end_device_timeout(), Some(EndDeviceTimeout::DEFAULT), "the router took the timeout it asked for");
    both_ends_agree(&mut net, a, n);
    let (t, heard) = (net.now(), listened_ms(&net, n));
    net.run(60_000);
    let polls = polls_by(&net, n, t).len() as u64;
    assert!((11..=13).contains(&polls), "a poll every 5 s: {polls}");
    assert!(listened_ms(&net, n) - heard <= polls * RX_PER_POLL_MS, "the receiver on only around its polls: {} ms for {polls} polls", listened_ms(&net, n) - heard);
}

#[cfg(feature = "sleepy")]
#[test]
fn frames_for_a_sleeping_child_wait_for_its_poll() {
    let (mut net, a, n) = our_child(SLEEPY);
    let se = net.nodes[n].short();
    let t = net.now();
    toggle(&mut net, se);
    net.run_until(POLL_MS + 100, "the toggle reached the child", |net| toggles(net, n) == 1);
    let sent = data_to(&net, a, se, t);
    assert_eq!(sent.len(), 1, "one frame to the child: {sent:?}");
    let (frame, at, more) = sent[0];
    let polls = polls_by(&net, n, t);
    let (poll, polled) = *polls.last().expect("the child polled");
    assert!(poll < frame && at - polled <= 1, "the router sent it right after the child's poll at {polled}, not before: {at}");
    assert!(polls[..polls.len() - 1].iter().all(|p| pending_acked(&net, p.0) == Some(false)), "no poll before it was told of a frame");
    assert_eq!((pending_acked(&net, poll), more), (Some(true), false), "the poll that took it was acknowledged with the frame pending bit, the frame without it");
    let t = net.now() + 1;
    net.run(POLL_MS + 100);
    assert_eq!((data_to(&net, a, se, t), toggles(&net, n)), (vec![], 1), "nothing more");
    let polls = polls_by(&net, n, t);
    assert!(polls.iter().all(|p| pending_acked(&net, p.0) == Some(false)), "{:?}", polls.iter().map(|p| pending_acked(&net, p.0)).collect::<Vec<_>>());
}

#[cfg(feature = "sleepy")]
#[test]
fn a_childs_frames_are_routed_and_route_requests_for_it_are_answered() {
    let (mut net, a, n) = our_child(SLEEPY);
    let (sa, se) = (net.nodes[a].short(), net.nodes[n].short());
    assert!(reads_on_off(&mut net, n, POLL_MS + 500), "the child's answer reached the coordinator through its parent");
    let z = se.to_le_bytes();
    net.coord.nwk_command(0xFFFC, 30, &[nwk::CMD_ROUTE_REQUEST, 0x00, 0x77, z[0], z[1], 0]);
    net.run(200);
    let replies: Vec<u16> = net.coord.nwk_cmd_rx.iter().filter(|(_, c)| c[0] == nwk::CMD_ROUTE_REPLY && c[2] == 0x77).map(|(s, c)| { assert_eq!(&c[5..7], &z); *s }).collect();
    assert_eq!(replies, [sa], "the parent answers in the child's name");
    assert!(nwk_commands_by(&net, n, 0, nwk::CMD_ROUTE_REPLY).is_empty() && nwk_commands_by(&net, n, 0, nwk::CMD_ROUTE_REQUEST).is_empty(), "the child neither asks nor answers");
}

#[cfg(feature = "sleepy")]
#[test]
fn broadcasts_to_all_devices_are_kept_for_sleeping_children() {
    let (mut net, a, n) = our_child(SLEEPY);
    toggle(&mut net, 0xFFFF);
    net.run(POLL_MS + 300);
    assert_eq!(toggles(&net, n), 1, "a broadcast to every device, held for the sleeping child (R22 3.6.5)");
    toggle(&mut net, 0xFFFD);
    net.run(POLL_MS + 300);
    assert_eq!(toggles(&net, n), 1, "one to the devices that listen when idle is not for it");
    assert_eq!(toggles(&net, a), 2, "the router took both");
}

#[cfg(feature = "sleepy")]
#[test]
fn a_broadcast_for_sleeping_children_is_held_once_and_reaches_each_of_them_once() {
    let (mut net, a) = open_network();
    let kids: Vec<usize> = (0..4).map(|_| child_of(&mut net, &[a], SLEEPY, RATE)).collect();
    let t = net.now();
    toggle(&mut net, 0xFFFF);
    net.run(2 * POLL_MS + 300);
    for &k in &kids {
        assert_eq!(toggles(&net, k), 1, "{:#06x}: once", net.nodes[k].short());
        assert_eq!(data_to(&net, a, net.nodes[k].short(), t).len(), 1, "one copy for it");
    }
    assert!(net.air.borrow().ports[net.nodes[a].id].pending.0.is_empty(), "nothing waits any more");
}

#[cfg(feature = "sleepy")]
#[test]
fn a_broadcast_waits_for_a_sleeping_child_only_for_the_persistence_time() {
    let (mut net, a) = open_network();
    let quick = child_of(&mut net, &[a], SLEEPY, RATE);
    let slow = child_of(&mut net, &[a], SLEEPY, PollRate { long_ms: SLOW_MS, short_ms: 500 });
    let before = polls_by(&net, slow, 0).len();
    net.run_until(SLOW_MS + 1, "the slow child polled", |net| polls_by(net, slow, 0).len() > before);
    net.run(1);
    toggle(&mut net, 0xFFFF);
    net.run(SLOW_MS);
    assert_eq!(toggles(&net, quick), 1);
    assert_eq!(toggles(&net, slow), 0, "its next poll came {SLOW_MS} ms later, past the persistence time {PERSISTENCE_MS} ms");
    assert!(net.air.borrow().ports[net.nodes[a].id].pending.0.is_empty());
    both_ends_agree(&mut net, a, slow);
}

#[cfg(feature = "sleepy")]
#[test]
fn the_child_table_shows_in_the_neighbor_list_and_survives_a_power_cycle() {
    let (mut net, a, n) = our_child(SLEEPY);
    let se = net.nodes[n].short();
    net.power_cycle(a);
    assert_eq!(net.nodes[a].stack.child_count(), 1);
    net.run(2_000);
    toggle(&mut net, se);
    net.run(POLL_MS + 300);
    assert_eq!(toggles(&net, n), 1, "reached through the restarted parent");
    assert!(reads_on_off(&mut net, n, POLL_MS + 500));
    both_ends_agree(&mut net, a, n);
}

#[cfg(feature = "sleepy")]
#[test]
fn a_child_that_stops_polling_is_forgotten_and_told_to_rejoin_when_it_polls_again() {
    let (mut net, a) = open_network();
    let n = net.add_end_device(SLEEPY);
    net.nodes[n].stack.set_poll(RATE);
    net.nodes[n].stack.set_end_device_timeout(EndDeviceTimeout::Seconds10);
    let (id, ida) = (net.nodes[n].id, net.nodes[a].id);
    net.link(id, ida, 255);
    net.run_until(60_000, "joined with a timeout of 10 s", |net| {
        net.nodes[n].stack.state() == State::Up && net.nodes[n].stack.end_device_timeout() == Some(EndDeviceTimeout::Seconds10) && net.nodes[n].stack.commissioning_status() == CommissioningStatus::Success
    });
    let (sa, se, ext) = (net.nodes[a].short(), net.nodes[n].short(), ext_of(&net, n));
    net.run(30_000);
    assert_eq!(net.nodes[a].stack.child_count(), 1, "kept alive by its polls");
    net.set_power(n, false);
    net.run(12_000);
    assert_eq!(net.nodes[a].stack.child_count(), 0, "forgotten after 10 s of silence");
    let t = net.now();
    net.set_power(n, true);
    net.run_until(10_000, "the child back in the table", |net| net.nodes[a].stack.child_count() == 1 && net.nodes[n].stack.state() == State::Up);
    assert_eq!(leaves_to(&net, a, se, t), [(None, LEAVE_REJOIN)], "a Leave with rejoin at its poll (R22 3.6.10.4)");
    let rejoins = nwk_commands_by(&net, n, t, nwk::CMD_REJOIN_REQUEST);
    assert_eq!(rejoins.len(), 1, "then a Rejoin Request");
    assert!(rejoins[0].2.security && rejoins[0].1.dst == Addr::Short(sa), "secured, to the same router");
    assert_eq!(net.nodes[n].short(), se, "its address kept");
    assert!(left_reports(&net).is_empty() && !net.coord.devices.iter().any(|d| d.ext == ext && d.left), "nobody told the Trust Center it left");
    net.run(2_000);
    both_ends_agree(&mut net, a, n);
}

#[test]
fn a_child_that_leaves_is_reported_only_if_it_does_not_mean_to_come_back() {
    let (mut net, a, n) = our_child(AWAKE);
    let (sa, se, ext) = (net.nodes[a].short(), net.nodes[n].short(), ext_of(&net, n));
    let mut p = ext.to_le_bytes().to_vec();
    p.push(0x80);
    let t = net.now();
    net.coord.zdo(se, ZDO_MGMT_LEAVE, &p);
    net.run_until(30_000, "left and rejoined", |net| !nwk_commands_by(net, n, t, nwk::CMD_REJOIN_REQUEST).is_empty() && net.nodes[n].stack.state() == State::Up);
    let left = nwk_commands_by(&net, n, t, nwk::CMD_LEAVE);
    assert_eq!(left.iter().map(|e| (e.1.dst, e.3.clone())).collect::<Vec<_>>(), [(Addr::Short(sa), vec![nwk::CMD_LEAVE, 0x20])], "a Leave with rejoin through its parent");
    assert!(left_reports(&net).is_empty(), "it means to come back");
    net.run(2_000);
    both_ends_agree(&mut net, a, n);
    net.coord.permit(0);
    net.run(500);
    net.nodes[n].stack.leave();
    net.run(1_000);
    assert_eq!(net.nodes[a].stack.child_count(), 0);
    assert_eq!(left_reports(&net), [(sa, ext, DEVICE_LEFT)], "the router reports a leave for good");
    net.run(30_000);
    assert_ne!(net.nodes[n].stack.state(), State::Up, "without a parent, the network closed");
    assert_eq!(net.nodes[a].stack.child_count(), 0);
}

fn parent_lost_and_back(net: &mut Net, a: usize, n: usize) -> u32 {
    let (id, ida) = (net.nodes[n].id, net.nodes[a].id);
    net.link(id, ida, 0);
    net.run_until(120_000, "the router forgot its child and the child its parent", |net| net.nodes[a].stack.child_count() == 0 && net.nodes[n].stack.state() != State::Up);
    let t = net.now();
    net.link(id, ida, 255);
    net.run_until(300_000, "a parent again", |net| net.nodes[n].stack.state() == State::Up && net.nodes[a].stack.child_count() == 1);
    t
}

fn with_a_short_timeout(role: Role) -> (Net, usize, usize) {
    let (mut net, a) = open_network();
    let n = net.add_end_device(role);
    net.nodes[n].stack.set_poll(RATE);
    net.nodes[n].stack.set_end_device_timeout(EndDeviceTimeout::Seconds10);
    let (id, ida) = (net.nodes[n].id, net.nodes[a].id);
    net.link(id, ida, 255);
    let ext = ext_of(&net, n);
    net.run_until(60_000, "joined with a timeout of 10 s", |net| {
        net.nodes[n].stack.state() == State::Up
            && net.nodes[n].stack.end_device_timeout() == Some(EndDeviceTimeout::Seconds10)
            && net.coord.devices.iter().any(|d| d.ext == ext && d.announced && d.verified)
    });
    (net, a, n)
}

#[test]
fn a_device_with_the_key_rejoins_without_permit_joining() {
    let (mut net, a, n) = with_a_short_timeout(AWAKE);
    let (sa, se) = (net.nodes[a].short(), net.nodes[n].short());
    net.coord.permit(0);
    net.run(1_000);
    let t = parent_lost_and_back(&mut net, a, n);
    let rejoins = nwk_commands_by(&net, n, t, nwk::CMD_REJOIN_REQUEST);
    assert!(!rejoins.is_empty() && rejoins.iter().all(|e| e.2.security), "secured Rejoin Requests: {rejoins:?}");
    let answers = nwk_commands_by(&net, a, t, nwk::CMD_REJOIN_RESPONSE);
    let z = se.to_le_bytes();
    assert_eq!(answers.iter().map(|e| e.3.clone()).collect::<Vec<_>>(), [vec![nwk::CMD_REJOIN_RESPONSE, z[0], z[1], 0x00]], "admitted, the network closed, its address kept");
    assert_eq!((net.nodes[n].short(), net.nodes[n].stack.parent_address()), (se, sa));
    net.run(2_000);
    both_ends_agree(&mut net, a, n);
}

#[test]
fn a_secured_rejoin_of_a_child_is_reported_to_the_trust_center() {
    let (mut net, a, n) = with_a_short_timeout(AWAKE);
    let (sa, ext) = (net.nodes[a].short(), ext_of(&net, n));
    net.coord.updates.clear();
    parent_lost_and_back(&mut net, a, n);
    net.run(500);
    assert_eq!(net.coord.updates, [(sa, ext, SECURED_REJOIN)], "Update-Device, secured rejoin");
}

#[test]
fn a_child_that_listens_when_idle_gets_its_frames_at_once() {
    let (mut net, a, n) = our_child(AWAKE);
    let se = net.nodes[n].short();
    let t = net.now();
    toggle(&mut net, se);
    net.run(100);
    assert_eq!(toggles(&net, n), 1, "no poll needed");
    let sent = data_to(&net, a, se, t);
    assert_eq!(sent.len(), 1);
    assert!(polls_by(&net, n, t).iter().all(|p| p.1 > sent[0].1), "sent before any poll");
    assert!(net.air.borrow().ports[net.nodes[n].id].rx_on, "the receiver stays on");
    both_ends_agree(&mut net, a, n);
}

#[cfg(feature = "sleepy")]
#[test]
fn a_child_whose_address_another_device_claims_is_given_a_new_one() {
    let (mut net, a, n) = our_child(SLEEPY);
    let (sa, old, ext) = (net.nodes[a].short(), net.nodes[n].short(), ext_of(&net, n));
    let o = old.to_le_bytes();
    net.coord.nwk_command(0xFFFD, 30, &[nwk::CMD_NETWORK_STATUS, 0x0D, o[0], o[1]]);
    net.run_until(POLL_MS + 2_000, "the child took a new address", |net| net.nodes[n].short() != old);
    let new = net.nodes[n].short();
    assert!(new != 0 && new < 0xFFF8 && new != sa);
    net.coord.via.insert(new, sa);
    let given = nwk_commands_by(&net, a, 0, nwk::CMD_REJOIN_RESPONSE);
    let given = given.last().expect("an unsolicited Rejoin Response (R22 3.6.1.9.3)");
    assert_eq!((given.2.dst, given.2.dst_ext, given.3[1..4].to_vec()), (old, Some(ext), [&new.to_le_bytes()[..], &[0x00]].concat()));
    net.run(2_000);
    let annced = net.coord.zdo_rx.iter().any(|(s, c, p)| *s == new && *c == 0x0013 && p[1..3] == new.to_le_bytes());
    assert!(annced, "the child announced its new address");
    assert_eq!(net.coord.devices.iter().find(|d| d.ext == ext).map(|d| d.short), Some(new));
    toggle(&mut net, new);
    net.run(POLL_MS + 300);
    assert_eq!(toggles(&net, n), 1);
    both_ends_agree(&mut net, a, n);
}

#[cfg(feature = "sleepy")]
#[test]
fn after_a_restart_children_that_moved_are_given_up() {
    let (mut net, a, n) = our_child(SLEEPY);
    let b = second_router(&mut net);
    let (id, idb) = (net.nodes[n].id, net.nodes[b].id);
    net.link(id, idb, 200);
    net.set_power(a, false);
    net.run_until(60_000, "moved to the second router", |net| net.nodes[n].stack.state() == State::Up && net.nodes[n].stack.parent_address() == net.nodes[b].short());
    net.run(2_000);
    let ida = net.nodes[a].id;
    net.link(id, ida, 0);
    net.power_cycle(a);
    net.set_power(a, true);
    assert_eq!(net.nodes[a].stack.child_count(), 1, "the first router kept the child in NV");
    let t = net.now();
    net.run(25_000);
    let sa = net.nodes[a].short();
    assert!(net.coord.zdo_rx.iter().any(|(s, c, _)| *s == sa && *c == ZDO_PARENT_ANNCE), "the first router announced its children (R22 3.6.1.12)");
    assert_eq!((net.nodes[a].stack.child_count(), net.nodes[b].stack.child_count()), (0, 1), "and gave up the one the second claims");
    assert!(left_reports(&net).is_empty());
    assert!(net.sent_by(net.nodes[a].id, t).iter().all(|f| mac::Header::parse(f).is_none_or(|(h, _)| h.dst != Addr::Short(net.nodes[n].short()))), "nothing for it from the old parent");
    both_ends_agree(&mut net, b, n);
}

#[cfg(feature = "sleepy")]
#[test]
fn after_a_power_cut_for_everyone_no_router_gives_up_a_child_it_has_not_heard_yet() {
    let (mut net, a, n) = our_child(SLEEPY);
    let identity = zigbee::stack::Identity { role: SLEEPY, mains_powered: false, ..net.identity };
    let se = net.nodes[n].short();
    net.power_cycle(a);
    net.power_cycle_as(n, identity);
    net.nodes[n].stack.set_poll(RATE);
    net.run(30_000);
    assert_eq!(net.nodes[a].stack.child_count(), 1);
    assert_eq!((net.nodes[n].stack.state(), net.nodes[n].short()), (State::Up, se), "the child came back from NV under the same parent");
    toggle(&mut net, se);
    net.run(POLL_MS + 300);
    assert_eq!(toggles(&net, n), 1);
    both_ends_agree(&mut net, a, n);
}

#[test]
fn a_child_that_announces_itself_through_another_router_is_given_up() {
    let (mut net, a, n) = with_a_short_timeout(AWAKE);
    let b = second_router(&mut net);
    let (id, idb) = (net.nodes[n].id, net.nodes[b].id);
    net.link(id, idb, 200);
    net.set_power(a, false);
    net.run_until(60_000, "moved to the second router", |net| net.nodes[b].stack.child_count() == 1 && net.nodes[n].stack.state() == State::Up);
    net.set_power(a, true);
    assert_eq!(net.nodes[a].stack.child_count(), 1, "the old parent heard nothing of it");
    net.run(3_000);
    assert_eq!((net.nodes[a].stack.child_count(), net.nodes[b].stack.child_count()), (0, 1));
    assert!(left_reports(&net).is_empty(), "and that is no leaving");
    let z = net.nodes[n].short().to_le_bytes();
    net.coord.nwk_command(0xFFFC, 30, &[nwk::CMD_ROUTE_REQUEST, 0x00, 0x55, z[0], z[1], 0]);
    net.run(500);
    let replies: Vec<u16> = net.coord.nwk_cmd_rx.iter().filter(|(_, c)| c[0] == nwk::CMD_ROUTE_REPLY && c[2] == 0x55).map(|(s, _)| *s).collect();
    assert_eq!(replies, [net.nodes[b].short()]);
    both_ends_agree(&mut net, b, n);
}

#[cfg(feature = "sleepy")]
#[test]
fn address_requests_are_answered_for_end_device_children() {
    let (mut net, a, n) = our_child(SLEEPY);
    let (sa, se, ext) = (net.nodes[a].short(), net.nodes[n].short(), ext_of(&net, n));
    let pair = [&ext.to_le_bytes()[..], &se.to_le_bytes()[..]].concat();
    let seq = net.coord.zdo(0xFFFD, ZDO_NWK_ADDR, &[&ext.to_le_bytes()[..], &[0, 0]].concat());
    net.run(300);
    assert_eq!(net.coord.last_zdo(sa, 0x8000).unwrap(), [&[seq, 0x00][..], &pair].concat(), "the parent answers for its sleeping child");
    let seq = net.coord.zdo(sa, ZDO_IEEE_ADDR, &[&se.to_le_bytes()[..], &[0, 0]].concat());
    net.run(300);
    assert_eq!(net.coord.last_zdo(sa, 0x8001).unwrap(), [&[seq, 0x00][..], &pair].concat());
    net.run(POLL_MS + 300);
    assert!(!net.coord.zdo_rx.iter().any(|(s, c, _)| *s == se && (*c == 0x8000 || *c == 0x8001)), "and the child, which the broadcast to listeners does not reach, does not");
}

#[cfg(feature = "sleepy")]
#[test]
fn a_childs_frames_to_a_concentrator_are_preceded_by_a_route_record() {
    let (mut net, a, n) = our_child(SLEEPY);
    let (sa, se) = (net.nodes[a].short(), net.nodes[n].short());
    net.coord.many_to_one_route_request(false);
    net.run(2_000);
    net.coord.route_records.clear();
    let t = net.now();
    assert!(reads_on_off(&mut net, n, POLL_MS + 500));
    let relayed = net.nwk_sent_by(net.nodes[a].id, t).into_iter().filter(|(_, h, _)| h.src == se && h.dst == 0x0000 && h.frame_type == nwk::FRAME_DATA).count();
    assert!(relayed >= 1);
    assert_eq!(net.coord.route_records, vec![(se, vec![sa]); relayed], "each frame of the child (its APS ack and its answer) in the child's name, the parent as first relay");
    assert!(nwk_commands_by(&net, n, 0, nwk::CMD_ROUTE_RECORD).is_empty(), "the child sends none itself");
}

#[test]
fn a_child_the_trust_center_removes_is_told_to_leave() {
    let (mut net, a, n) = our_child(AWAKE);
    let (sa, se, ext) = (net.nodes[a].short(), net.nodes[n].short(), ext_of(&net, n));
    net.coord.permit(0);
    net.run(500);
    let t = net.now();
    net.coord.remove_device(sa, ext);
    net.run(1_000);
    assert_eq!(leaves_to(&net, a, se, t), [(Some(ext), LEAVE_REMOVE)], "a Leave without rejoin");
    assert_eq!(net.nodes[a].stack.child_count(), 0);
    net.run(60_000);
    assert_ne!(net.nodes[n].stack.state(), State::Up, "the child left for good");
    assert!(nwk_commands_by(&net, n, t, nwk::CMD_REJOIN_REQUEST).is_empty(), "and does not rejoin");
}

#[cfg(feature = "sleepy")]
#[test]
fn mgmt_leave_req_about_a_child_sends_the_child_a_leave() {
    let (mut net, a, n) = our_child(SLEEPY);
    let (sa, se, ext) = (net.nodes[a].short(), net.nodes[n].short(), ext_of(&net, n));
    let mut p = ext.to_le_bytes().to_vec();
    p.push(0x80);
    let t = net.now();
    let seq = net.coord.zdo(sa, ZDO_MGMT_LEAVE, &p);
    net.run(300);
    assert_eq!(net.coord.last_zdo(sa, 0x8034).unwrap(), vec![seq, 0x00]);
    net.run_until(60_000, "the child left and rejoined", |net| !nwk_commands_by(net, n, t, nwk::CMD_REJOIN_REQUEST).is_empty() && net.nodes[n].stack.state() == State::Up && net.nodes[a].stack.child_count() == 1);
    assert_eq!(leaves_to(&net, a, se, t), [(Some(ext), LEAVE_REJOIN)], "held for the child's poll");
    assert_eq!(net.nodes[n].short(), se);
    net.run(2_000);
    both_ends_agree(&mut net, a, n);
}

#[cfg(feature = "sleepy")]
#[test]
fn of_two_frames_waiting_for_a_child_the_first_goes_with_frame_pending_and_the_second_without() {
    let (mut net, a, n) = our_child(SLEEPY);
    let se = net.nodes[n].short();
    let last = polls_by(&net, n, 0).len();
    net.run_until(POLL_MS + 1, "a poll", |net| polls_by(net, n, 0).len() > last);
    net.run(10);
    let t = net.now();
    toggle(&mut net, se);
    net.run(100);
    toggle(&mut net, se);
    net.run_until(POLL_MS + 200, "both toggles", |net| toggles(net, n) == 2);
    let sent = data_to(&net, a, se, t);
    assert_eq!(sent.iter().map(|s| s.2).collect::<Vec<_>>(), [true, false], "frame pending on the first only");
    let polls: Vec<(usize, u32)> = polls_by(&net, n, t).into_iter().filter(|p| p.0 < sent[1].0).collect();
    let after_first = polls.iter().filter(|p| p.0 > sent[0].0).count();
    assert_eq!(after_first, 1, "the child polls again at once for the second (IEEE 802.15.4 7.5.6.3)");
    assert!(sent[1].1 - sent[0].1 <= 100, "within the receive window's time: {} ms", sent[1].1 - sent[0].1);
}

#[test]
fn nobody_joins_through_the_bulb_while_the_network_is_closed() {
    let mut net = Net::new();
    let a = net.join_node();
    net.run(181_000);
    let n = net.add_end_device(AWAKE);
    let (id, ida) = (net.nodes[n].id, net.nodes[a].id);
    net.link(id, ida, 255);
    let t = net.now();
    net.run(30_000);
    assert_ne!(net.nodes[n].stack.state(), State::Up);
    assert_eq!(net.nodes[a].stack.child_count(), 0);
    let asked = net.sent_by(id, t).iter().filter(|f| mac::Header::parse(f).is_some_and(|(h, off)| h.frame_type == mac::FRAME_CMD && f.get(off) == Some(&mac::CMD_ASSOC_REQ))).count();
    assert_eq!(asked, 0, "the beacons say the network is closed, so it does not ask (IEEE 802.15.4 7.5.3.1, R22 3.6.1.4.1.1)");
    net.coord.permit(240);
    net.run_until(240_000, "joined once the network is open", |net| net.nodes[n].stack.state() == State::Up && net.nodes[n].stack.commissioning_status() == CommissioningStatus::Success);
    net.run(2_000);
    both_ends_agree(&mut net, a, n);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum End {
    Up,
    NoParent,
    Searching,
    ForgottenWhileListening,
}

#[derive(Clone, Copy)]
struct ParentCase {
    name: &'static str,
    info: Option<u8>,
    leave: LeaveForm,
    forgets: bool,
    refuses_association: bool,
    refuses_rejoin: bool,
    ignores_rejoin: bool,
    release_delay_ms: u32,
    end: End,
    delivered: bool,
    delivered_asleep: bool,
    answered_asleep: bool,
}

const PLAIN: ParentCase = ParentCase {
    name: "",
    info: Some(0x03),
    leave: LeaveForm::Nwk,
    forgets: false,
    refuses_association: false,
    refuses_rejoin: false,
    ignores_rejoin: false,
    release_delay_ms: 0,
    end: End::Up,
    delivered: true,
    delivered_asleep: true,
    answered_asleep: true,
};

const PARENTS: &[ParentCase] = &[
    ParentCase { name: "Parent Information 0x00 (no keepalive named) and the child aged all the same: the parent's fault", info: Some(0x00), end: End::ForgottenWhileListening, ..PLAIN },
    ParentCase { name: "Parent Information 0x01 (MAC Data Poll keepalive)", info: Some(0x01), ..PLAIN },
    ParentCase { name: "Parent Information 0x02 (Timeout Request keepalive)", info: Some(0x02), ..PLAIN },
    ParentCase { name: "Parent Information 0x03 (both)", info: Some(0x03), ..PLAIN },
    ParentCase { name: "silent: no End Device Timeout Response, no ageing (R21 parent)", info: None, ..PLAIN },
    ParentCase { name: "forgets the child, Leave as a NWK command", forgets: true, ..PLAIN },
    ParentCase { name: "forgets the child, Leave as Mgmt_Leave_req", leave: LeaveForm::Mgmt, forgets: true, ..PLAIN },
    ParentCase { name: "refuses the association (PAN at capacity)", refuses_association: true, end: End::NoParent, delivered: false, delivered_asleep: false, ..PLAIN },
    ParentCase { name: "forgets the child and refuses its rejoin: the network kept, searching", forgets: true, refuses_rejoin: true, end: End::Searching, ..PLAIN },
    ParentCase { name: "forgets the child and ignores its rejoin: the network kept, searching", forgets: true, ignores_rejoin: true, end: End::Searching, ..PLAIN },
    ParentCase { name: "hands a held frame over 20 ms after the poll", release_delay_ms: 20, ..PLAIN },
    ParentCase { name: "hands a held frame over 200 ms after the poll, past the sleepy child's window of 50 ms: the Timeout Response missed too", release_delay_ms: 200, delivered_asleep: false, answered_asleep: false, ..PLAIN },
];

const PARENT_TIMEOUT: EndDeviceTimeout = EndDeviceTimeout::Minutes2;
const CELL_RUN_MS: u32 = 600_000;

fn under_a_parent(case: &ParentCase, role: Role) -> Result<(), String> {
    let mut net = Net::new();
    let p = net.add_parent(0x0000);
    let pp = &mut net.parents[p];
    (pp.parent_info, pp.leave, pp.refuse_rejoin, pp.ignore_rejoin, pp.release_delay_ms) = (case.info, case.leave, case.refuses_rejoin, case.ignores_rejoin, case.release_delay_ms);
    if case.refuses_association {
        pp.association_status = 0x01;
    }
    let (pext, pid) = (pp.ext, pp.id);
    let n = net.add_end_device(role);
    net.nodes[n].stack.set_poll(RATE);
    net.nodes[n].stack.set_end_device_timeout(PARENT_TIMEOUT);
    let (id, ext) = (net.nodes[n].id, ext_of(&net, n));
    net.link(id, pid, 255);
    let up = |net: &Net| net.nodes[n].stack.state() == State::Up && net.parents[p].child_by_ext(ext).is_some_and(|c| c.announced);
    for _ in 0..60_000 {
        if up(&net) {
            break;
        }
        net.run(1);
    }
    if case.end == End::NoParent {
        net.run(CELL_RUN_MS);
        let s = &net.nodes[n].stack;
        return match (s.state(), net.parents[p].child_by_ext(ext)) {
            (State::Up, _) | (_, Some(_)) => Err(format!("a parent after all: {:?}, child of the parent {}", s.state(), net.parents[p].child_by_ext(ext).is_some())),
            _ => Ok(()),
        };
    }
    if !up(&net) {
        return Err(format!("not joined: {:?}", net.nodes[n].stack.state()));
    }
    if role == SLEEPY {
        net.run(WINDOW_AFTER_JOINING_MS);
    }
    let se_before = net.nodes[n].short();
    if case.forgets {
        net.parents[p].child_timeout_ms = Some(0);
        net.run(1);
        net.parents[p].child_timeout_ms = None;
        if net.parents[p].child_by_ext(ext).is_some() {
            return Err("the parent did not forget".into());
        }
        if case.end == End::Searching {
            net.run(CELL_RUN_MS);
            let s = &net.nodes[n].stack;
            let asked = net.parents[p].rejoins.len();
            return match (s.state(), s.short_address() == se_before, net.parents[p].child_by_ext(ext)) {
                (State::Up, ..) | (_, _, Some(_)) => Err(format!("a parent after all: {:?}", s.state())),
                (_, false, _) => Err(format!("the network forgotten: {:#06x} no longer {se_before:#06x}", s.short_address())),
                _ if asked < 2 => Err(format!("{asked} Rejoin Requests in ten minutes")),
                _ => Ok(()),
            };
        }
        let back = (0..120_000).any(|_| {
            net.run(1);
            up(&net)
        });
        if !back {
            return Err(format!("not back under the parent after it forgot the child: {:?}, Leaves {:?}, rejoins {:?}", net.nodes[n].stack.state(), net.parents[p].leaves, net.parents[p].rejoins));
        }
    }
    let (before, polled) = (toggles(&net, n), polls_by(&net, n, 0).len());
    let se = net.nodes[n].short();
    net.parents[p].zcl(se, ON_OFF, NO_DEFAULT_RESPONSE, TOGGLE, &[]);
    net.run(CELL_RUN_MS);
    let s = &net.nodes[n].stack;
    let got = toggles(&net, n) - before;
    let child = net.parents[p].child_by_ext(ext).map(|c| c.short);
    if case.end == End::ForgottenWhileListening && role == AWAKE {
        return match (s.state(), child, net.parents[p].forgotten.iter().any(|c| c.ext == ext), polls_by(&net, n, 0).len() - polled) {
            (State::Up, None, true, 0) => Ok(()),
            other => Err(format!("not the child up, forgotten and never polling: {other:x?}")),
        };
    }
    let state = (s.state(), s.parent_address(), s.parent_ieee(), child);
    if state != (State::Up, 0x0000, Some(pext), Some(s.short_address())) {
        return Err(format!("after ten minutes: {state:x?}, forgotten {}", net.parents[p].forgotten.len()));
    }
    let delivered = if role == SLEEPY { case.delivered_asleep } else { case.delivered };
    if (got == 1) != delivered || got > 1 {
        return Err(format!("the toggle reached the child {got} times"));
    }
    let wanted = match case.info {
        _ if role == SLEEPY && !case.answered_asleep => 0,
        Some(0x00) | None => 0,
        Some(i) => i,
    };
    if s.parent_information() != wanted {
        return Err(format!("parent information {:#04x}, not {wanted:#04x}", s.parent_information()));
    }
    Ok(())
}

#[test]
fn our_end_device_under_every_kind_of_parent_the_scripted_one_can_be() {
    let roles = [(AWAKE, "listening"), (SLEEPY, "sleepy")];
    let mut failed = vec![];
    for case in PARENTS {
        for (role, kind) in roles {
            if role == SLEEPY && !cfg!(feature = "sleepy") {
                continue;
            }
            let wall = std::time::Instant::now();
            let outcome = leap::under(leap::Polling::Leaping, || under_a_parent(case, role)).0;
            eprintln!("{} x {kind}: {outcome:?} in {:?}", case.name, wall.elapsed());
            if let Err(e) = outcome {
                failed.push(format!("{} x {kind}: {e}", case.name));
            }
        }
    }
    assert!(failed.is_empty(), "cells that failed:\n{}", failed.join("\n"));
}

const ROUTERS: usize = 3;
const END_DEVICES: usize = 6;
const LOSS_PERCENT: u8 = 10;
const HOUR_MS: u32 = 3_600_000;
const LONG_RUN_HOURS: u32 = 24;
const OUTAGE_MS: u32 = 30 * 60_000;
const SETTLE_MS: u32 = 2 * HOUR_MS;
const LONG_RUN_TIMEOUT: EndDeviceTimeout = EndDeviceTimeout::Minutes16;
const LONG_RUN_POLL: PollRate = PollRate { long_ms: 7_500, short_ms: 500 };
const RX_ON_BUDGET_PER_POLL_MS: u64 = 60;
const RX_ON_BUDGET_PER_REJOIN_MS: u64 = 2_000;

struct Mesh {
    net: Net,
    routers: Vec<usize>,
    end_devices: Vec<usize>,
}

fn a_mesh() -> Mesh {
    let mut net = Net::new();
    let mut routers = vec![net.join_node()];
    net.coord.permit(240);
    for _ in 1..ROUTERS {
        routers.push(net.join_node());
    }
    net.coord.permit(240);
    net.run(1_000);
    let mut end_devices = vec![];
    for k in 0..END_DEVICES {
        let role = if k % 2 == 0 { SLEEPY } else { AWAKE };
        let first = routers[k % ROUTERS];
        let order: Vec<usize> = routers.iter().copied().cycle().skip(k % ROUTERS).take(ROUTERS).collect();
        let n = net.add_end_device(role);
        net.nodes[n].stack.set_poll(LONG_RUN_POLL);
        net.nodes[n].stack.set_end_device_timeout(LONG_RUN_TIMEOUT);
        let id = net.nodes[n].id;
        for (rank, r) in order.iter().enumerate() {
            let rid = net.nodes[*r].id;
            net.link(id, rid, 250 - 60 * rank as u8);
        }
        let ext = ext_of(&net, n);
        let sf = net.nodes[first].short();
        net.run_until(120_000, "an end device joined the mesh", |net| net.nodes[n].stack.state() == State::Up && net.nodes[n].stack.parent_address() == sf && net.coord.devices.iter().any(|d| d.ext == ext && d.verified));
        end_devices.push(n);
    }
    let ports: Vec<usize> = std::iter::once(net.coord.id).chain(routers.iter().chain(&end_devices).map(|&k| net.nodes[k].id)).collect();
    for &a in &ports {
        for &b in &ports {
            if a < b {
                net.lossy(a, b, LOSS_PERCENT);
            }
        }
    }
    Mesh { net, routers, end_devices }
}

fn mesh_invariants(m: &mut Mesh, budgets: &[(u64, u64, u64)]) -> Vec<String> {
    let mut broken = vec![];
    let shorts: Vec<(usize, u16)> = m.routers.iter().map(|&r| (r, m.net.nodes[r].short())).collect();
    for &n in &m.end_devices {
        let (state, under) = (m.net.nodes[n].stack.state(), m.net.nodes[n].stack.parent_address());
        let ext = ext_of(&m.net, n);
        let routers = m.routers.clone();
        let parents: Vec<usize> = routers.into_iter().filter(|&r| children_listed(&mut m.net, r).iter().any(|c| c.0 == ext)).collect();
        let parent = shorts.iter().find(|(_, short)| *short == under).map(|(r, _)| *r);
        if state != State::Up || parent.is_none() {
            broken.push(format!("end device {n}: {state:?} under {under:#06x}"));
        } else if parents != [parent.unwrap()] {
            broken.push(format!("end device {n}: its parent {under:#06x}, kept as a child by {parents:?}"));
        }
    }
    for (&n, &(polls, rejoins, heard)) in m.end_devices.iter().zip(budgets) {
        let budget = polls * RX_ON_BUDGET_PER_POLL_MS + rejoins * RX_ON_BUDGET_PER_REJOIN_MS;
        if m.net.nodes[n].stack.role() == SLEEPY && heard > budget {
            broken.push(format!("sleepy end device {n}: receiver on {heard} ms, over its budget {budget} ms for {polls} polls and {rejoins} rejoins"));
        }
    }
    broken
}

fn only_to_its_parent(m: &Mesh, since: usize, parents: &[Vec<(u32, u16)>]) -> Vec<String> {
    let air = m.net.air.borrow();
    let mut broken = vec![];
    for (k, &n) in m.end_devices.iter().enumerate() {
        let port = m.net.nodes[n].id;
        for (at, _, f) in air.log[since..].iter().filter(|e| e.1 == port) {
            let Some((h, off)) = mac::Header::parse(f) else { continue };
            let cmd = (h.frame_type == mac::FRAME_CMD).then(|| f.get(off).copied()).flatten();
            let parent_then = parents[k].iter().rev().find(|(t, _)| t <= at).map(|p| p.1);
            let parent_next = parents[k].iter().find(|(t, _)| t > at).map(|p| p.1);
            let ok = match (h.dst, cmd) {
                (Addr::Short(0xFFFF), Some(mac::CMD_BEACON_REQ)) => true,
                (_, Some(mac::CMD_ASSOC_REQ)) => true,
                (Addr::Short(d), _) => Some(d) == parent_then || Some(d) == parent_next,
                _ => false,
            };
            if !ok {
                broken.push(format!("end device {n} at {at}: a frame to {:?}, its parent {parent_then:x?} then {parent_next:x?}", h.dst));
            }
        }
    }
    broken.truncate(20);
    broken
}

fn a_day_of_a_mesh(hours: u32) {
    let mut m = a_mesh();
    let since = m.net.air.borrow().log.len();
    let mut parents: Vec<Vec<(u32, u16)>> = m.end_devices.iter().map(|&n| vec![(m.net.now(), m.net.nodes[n].stack.parent_address())]).collect();
    let rx_before: Vec<u64> = m.end_devices.iter().map(|&n| m.net.listening(n).ms as u64).collect();
    let polls_before: Vec<usize> = m.end_devices.iter().map(|&n| polls_by(&m.net, n, 0).len()).collect();
    let outage_at: Vec<u32> = (0..ROUTERS as u32).map(|k| (hours * HOUR_MS - SETTLE_MS) * (k + 1) / (ROUTERS as u32 + 1)).collect();
    let start = m.net.now();
    leap::under(leap::Polling::Jumping, || {
        for minute in 0..hours * 60 {
            let t = minute * 60_000;
            for (k, &at) in outage_at.iter().enumerate() {
                if t == at {
                    m.net.set_power(m.routers[k], false);
                }
                if t == at + OUTAGE_MS {
                    m.net.set_power(m.routers[k], true);
                }
            }
            for second in 0..60 {
                m.net.run(1_000);
                let _ = second;
                for (k, &n) in m.end_devices.iter().enumerate() {
                    let now = (m.net.now(), m.net.nodes[n].stack.parent_address());
                    if parents[k].last().unwrap().1 != now.1 {
                        parents[k].push(now);
                    }
                }
            }
        }
    });
    assert_eq!(m.net.now().wrapping_sub(start), hours * HOUR_MS);
    let ports: Vec<usize> = (0..m.net.air.borrow().ports.len()).collect();
    for &a in &ports {
        for &b in &ports {
            m.net.lossy(a, b, 0);
        }
    }
    let budgets: Vec<(u64, u64, u64)> = m
        .end_devices
        .iter()
        .enumerate()
        .map(|(k, &n)| {
            let polls = (polls_by(&m.net, n, 0).len() - polls_before[k]) as u64;
            let rejoins = nwk_commands_by(&m.net, n, start, nwk::CMD_REJOIN_REQUEST).len() as u64 + parents[k].len() as u64;
            (polls, rejoins, m.net.listening(n).ms as u64 - rx_before[k])
        })
        .collect();
    let mut broken = mesh_invariants(&mut m, &budgets);
    broken.extend(only_to_its_parent(&m, since, &parents));
    let moves: Vec<usize> = parents.iter().map(|p| p.len() - 1).collect();
    eprintln!("{hours} h of a mesh of {ROUTERS} routers and {END_DEVICES} end devices: changes of parent {moves:?}, receivers on {:?} ms", m.end_devices.iter().map(|&n| m.net.listening(n).ms).collect::<Vec<_>>());
    assert!(broken.is_empty(), "{}", broken.join("\n"));
    assert!(moves.iter().all(|m| *m >= 1), "every end device found another parent while its own was off: {moves:?}");
}

#[cfg(feature = "sleepy")]
#[test]
fn a_day_of_a_mesh_with_lossy_links_and_each_router_off_once_leaves_every_end_device_with_one_parent() {
    a_day_of_a_mesh(LONG_RUN_HOURS);
}
