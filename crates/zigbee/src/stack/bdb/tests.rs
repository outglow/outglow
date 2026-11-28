use super::*;
extern crate std;
use std::vec::Vec;

fn with(config: Commissioning) -> Bdb {
    let mut b = Bdb::new();
    b.configure(config);
    b
}

fn scanned(b: &Bdb) -> Vec<u8> {
    (0..b.channel_count()).map(|i| b.channel(i)).collect()
}

#[test]
fn the_default_sets_are_those_of_bdb_table_3_and_scan_the_primary_channels_first() {
    assert_eq!(PRIMARY_CHANNEL_SET, 0x0210_8800);
    assert_eq!(SECONDARY_CHANNEL_SET, 0x07FF_F800 ^ 0x0210_8800);
    for b in [Bdb::new(), with(Commissioning::AUTO)] {
        assert_eq!(scanned(&b), [11, 15, 20, 25, 12, 13, 14, 16, 17, 18, 19, 21, 22, 23, 24, 26]);
        assert_eq!((b.channel_count(), b.primary_count()), (16, 4));
        assert_eq!(b.config, Commissioning::AUTO);
    }
}

#[test]
fn a_secondary_channel_that_is_also_primary_and_bits_outside_page_0_are_left_out() {
    let b = with(Commissioning { primary_channels: 1 << 15 | 1 << 10 | 1 << 27, secondary_channels: 1 << 26 | 1 << 15 | 1 << 11, ..Commissioning::AUTO });
    assert_eq!(scanned(&b), [15, 11, 26]);
    assert_eq!((b.primary_count(), b.config.primary_channels, b.config.secondary_channels), (1, 1 << 15, 1 << 26 | 1 << 11));
    let b = with(Commissioning { primary_channels: 0, secondary_channels: 1 << 20, ..Commissioning::AUTO });
    assert_eq!((scanned(&b), b.primary_count()), ([20].to_vec(), 0));
}

#[test]
fn with_no_channel_in_either_set_the_defaults_are_scanned() {
    let b = with(Commissioning { primary_channels: 1 << 10, secondary_channels: 1 << 27, ..Commissioning::AUTO });
    assert_eq!(scanned(&b), scanned(&Bdb::new()));
    assert_eq!(b.primary_count(), 4);
}

#[test]
fn the_constants_are_those_of_bdb_table_1_and_the_defaults_those_of_table_3() {
    assert_eq!((MAX_SAME_NETWORK_RETRY_ATTEMPTS, MIN_COMMISSIONING_TIME_S, REC_SAME_NETWORK_RETRY_ATTEMPTS), (10, 180, 3));
    assert_eq!((TC_LINK_KEY_EXCHANGE_TIMEOUT_MS, TC_LINK_KEY_EXCHANGE_ATTEMPTS_MAX), (5_000, 3));
    assert_eq!(NODE_COMMISSIONING_CAPABILITY, 0b0000_0001 | (cfg!(feature = "touchlink-target") as u8) << 3, "steering, and touchlink with its feature (Table 5)");
    assert_eq!(Bdb::new().status, CommissioningStatus::Success);
    assert_eq!(Commissioning::ON_REQUEST.scan_rounds.map(|n| n.get()), Some(3));
    assert_eq!((Commissioning::ON_REQUEST.start, Commissioning::AUTO.start, Commissioning::AUTO.scan_rounds), (Start::OnRequest, Start::Auto, None));
    let values = [JoinLinkKey::DefaultGlobal, JoinLinkKey::Distributed, JoinLinkKey::InstallCode, JoinLinkKey::Touchlink].map(|k| k as u8);
    assert_eq!(values, [0, 1, 2, 3], "Table 6");
}

#[test]
fn off_a_network_steering_starts_by_itself_only_under_auto_and_forgets_the_join_key() {
    let mut b = Bdb { join_key: Some(JoinLinkKey::Distributed), ..Bdb::new() };
    b.off_network();
    assert_eq!((b.rounds, b.status, b.join_key), (Some(0), CommissioningStatus::InProgress, None));
    b.rounds = Some(2);
    b.off_network();
    assert_eq!(b.rounds, Some(2), "a running procedure goes on");
    let mut b = with(Commissioning::ON_REQUEST);
    b.join_key = Some(JoinLinkKey::DefaultGlobal);
    b.off_network();
    assert_eq!((b.rounds, b.status, b.join_key), (None, CommissioningStatus::Success, None));
}

#[test]
fn a_procedure_ends_after_its_last_round_and_says_so_once() {
    let mut b = with(Commissioning { scan_rounds: core::num::NonZeroU8::new(2), ..Commissioning::ON_REQUEST });
    b.begin();
    b.round_begins();
    b.round_over();
    assert_eq!((b.rounds, b.finished), (Some(1), None));
    b.round_begins();
    b.round_over();
    assert_eq!((b.rounds, b.status, b.finished), (None, CommissioningStatus::NoNetwork, Some(CommissioningStatus::NoNetwork)));
    assert!(!b.steering());
    b.round_begins();
    assert_eq!(b.rounds, None, "no round counts outside a procedure");
}

#[test]
fn without_a_limit_rounds_go_on_and_their_count_stops_at_its_top() {
    let mut b = Bdb::new();
    b.begin();
    b.rounds = Some(u8::MAX);
    b.round_begins();
    b.round_over();
    assert_eq!((b.rounds, b.finished), (Some(u8::MAX), None));
    assert!(b.steering());
}

#[test]
fn only_the_install_code_key_is_admitted_when_joining_in_the_install_code_mode() {
    let all = [None, Some(JoinLinkKey::DefaultGlobal), Some(JoinLinkKey::Distributed), Some(JoinLinkKey::InstallCode)];
    let open = Bdb::new();
    let only = with(Commissioning { install_code_only: true, ..Commissioning::AUTO });
    for key in all {
        assert!(open.admits(true, key) && open.admits(false, key) && only.admits(false, key), "{key:?}");
        assert_eq!(only.admits(true, key), key == Some(JoinLinkKey::InstallCode), "{key:?}");
    }
}

#[test]
fn a_network_is_passed_over_after_its_attempts_only_while_steering_and_until_the_next_procedure() {
    let (a, b) = (0xAAAA_AAAA_AAAA_AAAA, 0xBBBB_BBBB_BBBB_BBBB);
    let mut s = with(Commissioning::ON_REQUEST);
    s.join_failed(a);
    s.join_failed(a);
    s.join_failed(a);
    assert!(!s.passed_over(a), "not while no procedure runs");
    s.begin();
    assert!(!s.passed_over(a), "a procedure counts anew");
    for n in 1..=3 {
        s.join_failed(a);
        assert_eq!(s.passed_over(a), n == 3, "bdbcRecSameNetworkRetryAttempts (BDB 8.2 steps 8 and 10), after {n}");
    }
    assert!(!s.passed_over(b), "another network is not");
    s.join_failed(b);
    assert!(s.passed_over(a) && !s.passed_over(b));
    s.finish(CommissioningStatus::Success);
    assert!(!s.passed_over(a), "nor after the procedure ended");
}

#[test]
fn the_attempts_on_one_network_are_capped_at_bdbc_max_same_network_retry_attempts() {
    let mut s = with(Commissioning { same_network_attempts: core::num::NonZeroU8::new(255), ..Commissioning::ON_REQUEST });
    s.begin();
    for n in 1..=MAX_SAME_NETWORK_RETRY_ATTEMPTS {
        assert!(!s.passed_over(7), "{n}");
        s.join_failed(7);
    }
    assert!(s.passed_over(7));
    let mut s = with(Commissioning::AUTO);
    s.begin();
    (0..20).for_each(|_| s.join_failed(7));
    assert!(!s.passed_over(7), "without a limit, as the bulb");
    assert_eq!(Commissioning::ON_REQUEST.same_network_attempts.map(|n| n.get()), Some(REC_SAME_NETWORK_RETRY_ATTEMPTS));
}

#[test]
fn a_fifth_network_takes_the_place_of_the_one_that_failed_least() {
    let mut s = with(Commissioning::ON_REQUEST);
    s.begin();
    for (net, times) in [(1, 3), (2, 1), (3, 2), (4, 2)] {
        (0..times).for_each(|_| s.join_failed(net));
    }
    (0..3).for_each(|_| s.join_failed(5));
    assert!(s.passed_over(1) && s.passed_over(5));
    assert_eq!((s.tries.failures(2), s.tries.failures(3), s.tries.failures(4)), (0, 2, 2), "the network with one failure forgotten");
    s.join_failed(2);
    assert_eq!(s.tries.failures(2), 1, "and counted from one when it fails again");
}

#[test]
fn the_wait_between_rejoin_sessions_doubles_up_to_its_maximum_and_starts_over_after_a_rejoin() {
    let mut s = with(Commissioning { rejoin_interval_ms: 1_000, max_rejoin_interval_ms: 5_000, ..Commissioning::ON_REQUEST });
    s.rejoin_begins();
    let waits: Vec<u32> = (0..5).map(|_| s.rejoin_failed(false)).collect();
    assert_eq!(waits, [1_000, 2_000, 4_000, 5_000, 5_000], "R22 2.5.4.5.5: :Config_Rejoin_Interval up to :Config_Max_Rejoin_Interval");
    assert_eq!(s.news, Some(RejoinNews::Failed { retry_in_ms: 5_000 }));
    s.rejoined();
    assert_eq!((s.rejoining, s.news), (None, Some(RejoinNews::Rejoined)));
    s.rejoin_begins();
    assert_eq!(s.rejoin_failed(false), 1_000, "a rejoin resets the interval to its initial value");
    assert_eq!((Commissioning::AUTO.rejoin_interval_ms, Commissioning::AUTO.max_rejoin_interval_ms), (REJOIN_INTERVAL_MS, MAX_REJOIN_INTERVAL_MS));
    assert_eq!((REJOIN_INTERVAL_MS, MAX_REJOIN_INTERVAL_MS), (30_000, 900_000));
}
