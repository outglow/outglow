use super::super::address_tests::{Scripted, IDENTITY};
use super::{upgrade_status, OtaState};
use crate::stack::{Stack, TestApp};
extern crate std;
use std::vec::Vec;

#[test]
fn the_image_upgrade_status_names_each_state_of_the_client() {
    let states = [OtaState::Idle, OtaState::Querying, OtaState::Downloading, OtaState::Finishing, OtaState::Held, OtaState::Waiting];
    assert_eq!(states.map(upgrade_status), [0x00, 0x00, 0x01, 0x02, 0x03, 0x04], "normal, download in progress, download complete, waiting to upgrade, count down (ZCL8 11.10, ImageUpgradeStatus)");
}

fn stack() -> Stack<Scripted, TestApp> {
    Stack::new(Scripted { random: Vec::new(), now: 1_000, sent: Vec::new(), deaf: Vec::new(), busy: false, attempts: 0, bx: None }, IDENTITY)
}

#[test]
fn a_download_kept_over_a_deep_sleep_whose_staged_part_is_gone_starts_again_from_the_beginning() {
    let mut s = stack();
    (s.ota.state, s.ota.version, s.ota.file_size, s.ota.offset, s.ota.server) = (OtaState::Downloading, 0x0002_0000, 3_000, 960, Some((0x0000, 1)));
    let kept = s.ota_kept();
    let mut woken = stack();
    woken.ota_thaw(50_000, &kept);
    assert_eq!((woken.ota.state, woken.ota.offset, woken.ota.version, woken.ota.at), (OtaState::Idle, 0, 0, 50_000), "the HAL cannot resume the staged image: nothing of the download is kept, the next query at the time kept");
    assert_eq!(woken.ota.server, None, "nor the server, found again by the next query");
}

#[test]
fn a_kept_client_in_a_state_that_does_not_exist_starts_again_idle() {
    let mut s = stack();
    (s.ota.state, s.ota.server) = (OtaState::Querying, Some((0x0000, 1)));
    let mut kept = s.ota_kept();
    kept[0] = kept[0] & !0x07 | 0x07;
    let mut woken = stack();
    woken.ota_thaw(50_000, &kept);
    assert_eq!((woken.ota.state, woken.ota.server, woken.ota.at), (OtaState::Idle, None, 50_000));
    kept[0] = kept[0] & !0x07 | 0x01;
    woken.ota_thaw(60_000, &kept);
    assert_eq!((woken.ota.state, woken.ota.server, woken.ota.at), (OtaState::Querying, Some((0x0000, 1)), 60_000), "the same record with the state of a query is taken back");
}
