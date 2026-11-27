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
    assert_eq!(NODE_COMMISSIONING_CAPABILITY, 0b0000_1001, "steering and touchlink (Table 5)");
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
