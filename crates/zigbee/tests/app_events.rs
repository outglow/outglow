use crate::application::Rig;
use crate::sim::COORD_EXT;
use zigbee::hal::Hal;
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, Event, Holder, Link, PollRate, State, Status, ZclCommand};
use zigbee::util::Long;

const EP: u8 = 5;
const CLUSTER: u16 = 0xFC01;
const ON_OFF: u16 = 0x0006;
const LEVEL: u16 = 0x0008;
const SCENES: u16 = 0x0005;
const DIAGNOSTICS: u16 = 0x0B05;
const BOTH_SIDES: u8 = 6;
const ENDPOINTS: [Endpoint; 2] = [
    Endpoint { id: EP, profile: 0x0104, device_id: 0x0006, device_version: 1, in_clusters: &[CLUSTER], out_clusters: &[ON_OFF, LEVEL] },
    Endpoint { id: BOTH_SIDES, profile: 0x0104, device_id: 0x0007, device_version: 1, in_clusters: &[DIAGNOSTICS], out_clusters: &[DIAGNOSTICS, ON_OFF] },
];

#[derive(Default)]
struct Remote {
    calls: u32,
    deadline: Option<u32>,
    links: Vec<Link>,
    commands: Vec<(u8, u16, u8, bool, bool, Vec<u8>)>,
    bound: Vec<(u8, u16)>,
    addresses: Vec<u16>,
}

impl Application for Remote {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, _ep: u8, _cluster: u16, _mfr: Option<u16>, _each: &mut dyn FnMut(u16, AttrInfo)) {}

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _out: &mut Long) {}

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        self.commands.push((c.ep, c.cluster, c.id, c.to_client, c.unicast, c.payload.to_vec()));
        Some(if c.id == 0x7F { Status::UNSUP_COMMAND } else { Status::SUCCESS })
    }

    fn next_deadline(&self, _now: u32, _joined: bool) -> Option<u32> {
        self.deadline
    }

    fn event<H: Hal>(&mut self, cx: &mut Cx<'_, H>, event: Event<'_>) {
        match event {
            Event::Link(link) => {
                assert_eq!(link, cx.link(), "the link told is the one the core has");
                self.links.push(link);
            }
            Event::Bound { ep, cluster } => self.bound.push((ep, cluster)),
            Event::Sent { .. } | Event::DefaultResponse { .. } | Event::Response { .. } | Event::Unanswered { .. } => panic!("this application sends nothing: {event:?}"),
            Event::Rejoined | Event::RejoinFailed { .. } | Event::NeedsCommissioning => panic!("a router does not rejoin at its start: {event:?}"),
            Event::LinkKeyExchange { .. } => {}
            Event::Identify { .. } | Event::IdentifyEffect { .. } => panic!("this application serves no Identify: {event:?}"),
            Event::AddressChanged { short } => {
                assert_eq!(short, cx.short(), "the address told is the one the core has");
                self.addresses.push(short);
            }
        }
    }
}

#[test]
fn a_closure_reaches_the_application_and_its_view_of_the_core() {
    let mut rig = Rig::new(Remote::default());
    let before = rig.stack.with_app(|app, cx| {
        app.calls += 1;
        (app.calls, cx.now(), cx.joined(), cx.link())
    });
    assert_eq!(before, (1, rig.net.now(), false, Link::Down), "before the first step");
    let mut rig = Rig::joined(Remote::default());
    rig.run(37);
    let after = rig.stack.with_app(|app, cx| {
        app.calls += 1;
        (app.calls, cx.now(), cx.joined(), cx.link())
    });
    assert_eq!(after, (1, rig.net.now(), true, Link::Up));
    assert_eq!(rig.stack.with_app(|app, _| app.calls), 1, "the closure is called once a call");
}

#[test]
fn the_application_is_told_of_every_change_of_the_link_once() {
    let mut rig = Rig::joined(Remote::default());
    assert_eq!(rig.stack.app().links, [Link::Searching, Link::Up]);
    rig.stack.leave();
    rig.run(1);
    assert_eq!(rig.stack.app().links, [Link::Searching, Link::Up, Link::Down], "left");
    let mut states = Vec::new();
    for _ in 0..30_000 {
        rig.run(1);
        if states.last() != Some(&rig.stack.state()) {
            states.push(rig.stack.state());
        }
    }
    assert_eq!(states, [State::Down, State::Scan, State::AssocPoll, State::AssocWait, State::WaitKey, State::Up], "it joins again");
    assert_eq!(rig.stack.app().links, [Link::Searching, Link::Up, Link::Down, Link::Searching, Link::Up], "four states of searching, one change");
}

#[cfg(feature = "router")]
#[test]
fn the_application_is_told_of_a_new_address_once() {
    let mut rig = Rig::joined(Remote::default());
    rig.run(10_000);
    assert_eq!(rig.stack.app().addresses, [], "joining gives an address, it does not change one");
    let old = rig.stack.short_address().to_le_bytes();
    rig.net.coord.nwk_command(0xFFFD, 30, &[0x03, 0x0D, old[0], old[1]]);
    rig.run(1_000);
    let new = rig.stack.short_address();
    assert_ne!(new, u16::from_le_bytes(old), "another device has its address");
    assert_eq!(rig.stack.app().addresses, [new]);
    rig.stack.leave();
    rig.run(30_000);
    assert_eq!(rig.stack.app().addresses, [new], "nor does leaving and joining again");
}

#[test]
fn every_state_of_the_core_is_one_link() {
    let link = |state: State| match state {
        State::Up => Link::Up,
        State::Scan | State::AssocPoll | State::AssocWait | State::WaitKey => Link::Searching,
        State::Down => Link::Down,
        State::Rejoin => Link::Searching,
    };
    let mut rig = Rig::new(Remote::default());
    let mut seen = Vec::new();
    for _ in 0..20_000 {
        let state = rig.stack.state();
        assert_eq!(rig.stack.with_app(|_, cx| cx.link()), link(state), "{state:?}");
        if !seen.contains(&state) {
            seen.push(state);
        }
        rig.run(1);
    }
    assert!(seen.contains(&State::Up) && seen.contains(&State::Scan), "{seen:?}");
}

#[test]
fn the_earliest_deadline_of_core_and_application_is_reported() {
    let mut rig = Rig::joined(Remote::default());
    rig.run(3_000);
    let now = rig.net.now();
    let core = rig.stack.next_deadline(now).expect("a joined core has timers");
    assert!(core.wrapping_sub(now) > 1, "the core's own deadline is not at once: {now} {core}");
    for (app, expected, case) in [(None, core, "none of the application's"), (Some(now + 1), now + 1, "the application's earlier"), (Some(core + 1_000), core, "the application's later"), (Some(core), core, "the same")] {
        rig.stack.app_mut().deadline = app;
        assert_eq!(rig.stack.next_deadline(now), Some(expected), "{case}");
    }
}

#[test]
fn a_cluster_command_of_a_server_reaches_the_client_side_of_the_application() {
    let mut rig = Rig::joined(Remote::default());
    assert_eq!(rig.asked(EP, ON_OFF, 0x09, 0x01, &[0x42]), [(EP, vec![0x10, 0x0B, 0x01, 0x00])], "a Default Response client to server");
    assert_eq!(rig.asked(EP, ON_OFF, 0x19, 0x01, &[]), [], "none asked for");
    assert_eq!(rig.asked(EP, LEVEL, 0x19, 0x7F, &[]), [(EP, vec![0x10, 0x0B, 0x7F, 0x81])], "an error is answered anyway");
    assert_eq!(rig.asked(0xFF, LEVEL, 0x19, 0x02, &[7]), [], "to every endpoint with the client");
    let seq = rig.send(EP, ON_OFF, &[0x1D, 0x34, 0x12], 0x01, &[]);
    rig.run(100);
    assert_eq!(rig.answers(ON_OFF, 3, seq), [(EP, vec![0x14, 0x34, 0x12, seq, 0x0B, 0x01, 0x81])], "a manufacturer code the application does not take");
    assert_eq!(
        rig.stack.app().commands,
        [(EP, ON_OFF, 0x01, true, true, vec![0x42]), (EP, ON_OFF, 0x01, true, true, vec![]), (EP, LEVEL, 0x7F, true, true, vec![]), (EP, LEVEL, 0x02, true, true, vec![7])]
    );
    assert_eq!(rig.asked(EP, CLUSTER, 0x01, 0x03, &[]), [(EP, vec![0x18, 0x0B, 0x03, 0x00])], "client to server as before");
    assert_eq!(rig.stack.app().commands.last(), Some(&(EP, CLUSTER, 0x03, false, true, vec![])));
}

#[test]
fn the_client_side_of_a_cluster_the_core_serves_is_the_application_s() {
    let mut rig = Rig::joined(Remote::default());
    assert_eq!(rig.asked(BOTH_SIDES, DIAGNOSTICS, 0x09, 0x00, &[]), [(BOTH_SIDES, vec![0x10, 0x0B, 0x00, 0x00])], "not the core's Diagnostics server");
    let seq = rig.send(BOTH_SIDES, DIAGNOSTICS, &[0x0D, 0x41, 0x11], 0x00, &[]);
    rig.run(100);
    assert_eq!(rig.answers(DIAGNOSTICS, 3, seq), [(BOTH_SIDES, vec![0x14, 0x41, 0x11, seq, 0x0B, 0x00, 0x81])], "nor its manufacturer command, which clears the counters");
    assert_eq!(rig.asked(BOTH_SIDES, DIAGNOSTICS, 0x01, 0x00, &[]), [(BOTH_SIDES, vec![0x18, 0x0B, 0x00, 0x81])], "client to server it stays the core's");
    assert_eq!(rig.asked(0xFF, ON_OFF, 0x19, 0x02, &[]), [], "a broadcast to both clients");
    assert_eq!(rig.stack.app().commands, [(BOTH_SIDES, DIAGNOSTICS, 0x00, true, true, vec![]), (EP, ON_OFF, 0x02, true, true, vec![]), (BOTH_SIDES, ON_OFF, 0x02, true, true, vec![])]);
}

#[test]
fn a_frame_of_a_server_for_no_client_of_the_endpoint_is_unsupported_and_a_response_is_not() {
    let mut rig = Rig::joined(Remote::default());
    let cases = [
        (CLUSTER, 0x09, Some(0xC3), "a cluster the endpoint serves, not a client of it"),
        (SCENES, 0x09, Some(0xC3), "a cluster it does not have"),
        (SCENES, 0x08, Some(0x00), "a Read Attributes Response asking for a Default Response"),
        (SCENES, 0x18, None, "one with Disable Default Response set"),
    ];
    for (cluster, fc, answer, case) in cases {
        let seq = rig.send(EP, cluster, &[fc], 0x01, &[]);
        rig.run(100);
        let expected: Vec<(u8, Vec<u8>)> = answer.into_iter().map(|status| (EP, vec![0x10, seq, 0x0B, 0x01, status])).collect();
        assert_eq!(rig.answers(cluster, 1, seq), expected, "{case}");
    }
    assert_eq!(rig.stack.app().commands, [], "the application is not called");
}


#[test]
fn the_application_sees_its_bindings() {
    let mut rig = Rig::joined(Remote::default());
    let bound = |rig: &mut Rig<Remote>| {
        rig.stack.with_app(|_, cx| {
            [cx.has_binding(EP, ON_OFF), cx.has_binding(EP, LEVEL), cx.has_binding(1, ON_OFF), cx.bound_to(EP, ON_OFF, 0x0000), cx.bound_to(EP, ON_OFF, 0x1234), cx.bound_to(EP, LEVEL, 0x0000)]
        })
    };
    assert_eq!(bound(&mut rig), [false; 6], "no binding");
    assert_eq!(rig.bind_to(EP, ON_OFF), 0x00);
    assert_eq!(bound(&mut rig), [true, false, false, true, false, false], "On/Off to the coordinator");
    let mut group = crate::sim::rig::EXT.to_le_bytes().to_vec();
    group.extend_from_slice(&[EP, 0x08, 0x00, 0x01, 0x34, 0x12]);
    assert_eq!(rig.zdo(0x0021, &group)[0], 0x00);
    assert_eq!(bound(&mut rig), [true, true, false, true, false, false], "Level to a group: bound, but to no node");
    let mut unbind = crate::sim::rig::EXT.to_le_bytes().to_vec();
    unbind.extend_from_slice(&[EP, 0x06, 0x00, 0x03]);
    unbind.extend_from_slice(&COORD_EXT.to_le_bytes());
    unbind.push(1);
    assert_eq!(rig.zdo(0x0022, &unbind)[0], 0x00);
    assert_eq!(bound(&mut rig), [false, true, false, false, false, false], "unbound");
    assert_eq!(rig.stack.app().bound, [(EP, ON_OFF), (EP, LEVEL), (EP, ON_OFF)], "told of each change");
}

fn name(who: Holder) -> &'static str {
    match who {
        Holder::App => "the application",
        Holder::Transaction => "a transaction",
        Holder::PollControl => "Poll Control",
        Holder::Ota => "OTA",
        Holder::Commissioning => "commissioning",
    }
}

#[test]
fn the_holders_are_every_variant_once() {
    let names: Vec<&str> = Holder::ALL.iter().map(|h| name(*h)).collect();
    let mut unique = names.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), names.len());
    assert_eq!(names.len(), 5);
}

#[cfg(feature = "sleepy")]
#[test]
fn every_holder_keeps_fast_polling_until_its_own_time_runs_out() {
    for first in Holder::ALL {
        for second in Holder::ALL.into_iter().filter(|h| *h != first) {
            let case = format!("{} for 1 s, {} for 3 s", name(first), name(second));
            let mut rig = Rig::joined(Remote::default());
            let start = rig.net.now();
            assert_eq!(rig.stack.fast_poll_until(start), None, "{case}: nobody holds it");
            assert_eq!(rig.stack.poll_interval(start), Some(PollRate::DEFAULT.long_ms));
            rig.stack.with_app(|_, cx| {
                cx.stay_awake(first, 1_000);
                cx.stay_awake(second, 3_000);
            });
            assert_eq!(rig.stack.fast_poll_until(start), Some(start + 3_000), "{case}: the longest");
            assert_eq!(rig.stack.poll_interval(start), Some(PollRate::DEFAULT.short_ms));
            rig.stack.with_app(|_, cx| cx.release(first));
            assert_eq!(rig.stack.fast_poll_until(start), Some(start + 3_000), "{case}: releasing the first does not end it");
            rig.run(2_999);
            let now = rig.net.now();
            assert_eq!((rig.stack.fast_poll_until(now), rig.stack.poll_interval(now)), (Some(start + 3_000), Some(500)), "{case}: 1 ms before the end");
            assert_eq!(rig.stack.next_deadline(now), Some(start + 3_000), "{case}: the end of the hold is the next deadline");
            rig.run(1);
            let now = rig.net.now();
            assert_eq!((rig.stack.fast_poll_until(now), rig.stack.poll_interval(now)), (None, Some(5_000)), "{case}: at the end");
            rig.stack.with_app(|_, cx| cx.stay_awake(first, 1_000));
            rig.stack.with_app(|_, cx| cx.stay_awake(second, 2_000));
            rig.stack.with_app(|_, cx| cx.release(second));
            assert_eq!(rig.stack.fast_poll_until(now), Some(now + 1_000), "{case}: the first, held again, outlives the second released");
            rig.run(1_000);
            assert_eq!(rig.stack.fast_poll_until(rig.net.now()), None, "{case}: and ends at its own time");
        }
    }
}

#[cfg(feature = "sleepy")]
#[test]
fn a_holder_asking_again_keeps_the_later_end_and_the_rate_is_the_application_s() {
    let mut rig = Rig::joined(Remote::default());
    let now = rig.net.now();
    rig.stack.with_app(|_, cx| {
        cx.set_poll(PollRate { long_ms: 7_000, short_ms: 250 });
        cx.stay_awake(Holder::Transaction, 2_000);
        cx.stay_awake(Holder::Transaction, 500);
    });
    assert_eq!((rig.stack.fast_poll_until(now), rig.stack.poll_interval(now)), (Some(now + 2_000), Some(250)), "a shorter ask does not cut it");
    rig.stack.with_app(|_, cx| cx.stay_awake(Holder::Transaction, 4_000));
    assert_eq!(rig.stack.fast_poll_until(now), Some(now + 4_000), "a longer one moves it");
    rig.stack.with_app(|_, cx| cx.release(Holder::Transaction));
    assert_eq!((rig.stack.fast_poll_until(now), rig.stack.poll_interval(now)), (None, Some(7_000)));
}

#[cfg(feature = "sleepy")]
#[test]
fn a_holder_that_ran_out_long_ago_is_not_held_again_when_the_clock_comes_round() {
    let mut rig = Rig::joined(Remote::default());
    rig.stack.with_app(|_, cx| cx.stay_awake(Holder::App, 10));
    let start = rig.net.now();
    rig.run(20);
    rig.net.air.borrow_mut().now = start.wrapping_add(10).wrapping_add(1 << 31).wrapping_add(5);
    assert_eq!(rig.stack.fast_poll_until(rig.net.now()), None);
}

#[cfg(not(feature = "sleepy"))]
#[test]
fn without_sleepy_nothing_polls_and_holding_changes_nothing() {
    let mut rig = Rig::joined(Remote::default());
    let now = rig.net.now();
    rig.stack.with_app(|_, cx| {
        cx.set_poll(PollRate { long_ms: 7_000, short_ms: 250 });
        for who in Holder::ALL {
            cx.stay_awake(who, 1_000);
        }
        cx.release(Holder::App);
    });
    rig.run(10);
    assert_eq!((rig.stack.fast_poll_until(now), rig.stack.poll_interval(now)), (None, None));
}
