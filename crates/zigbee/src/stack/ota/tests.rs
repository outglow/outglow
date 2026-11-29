use super::{upgrade_status, OtaState};

#[test]
fn the_image_upgrade_status_names_each_state_of_the_client() {
    let states = [OtaState::Idle, OtaState::Querying, OtaState::Downloading, OtaState::Finishing, OtaState::Held, OtaState::Waiting];
    assert_eq!(states.map(upgrade_status), [0x00, 0x00, 0x01, 0x02, 0x03, 0x04], "normal, download in progress, download complete, waiting to upgrade, count down (ZCL8 11.10, ImageUpgradeStatus)");
}
