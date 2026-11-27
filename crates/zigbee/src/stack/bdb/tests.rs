use super::*;

#[test]
fn the_constants_are_those_of_bdb_table_1_and_the_defaults_those_of_table_3() {
    assert_eq!((MAX_SAME_NETWORK_RETRY_ATTEMPTS, MIN_COMMISSIONING_TIME_S, REC_SAME_NETWORK_RETRY_ATTEMPTS), (10, 180, 3));
    assert_eq!((TC_LINK_KEY_EXCHANGE_TIMEOUT_MS, TC_LINK_KEY_EXCHANGE_ATTEMPTS_MAX), (5_000, 3));
    assert_eq!(PRIMARY_CHANNEL_SET, 0x0210_8800);
    assert_eq!(SECONDARY_CHANNEL_SET, 0x07FF_F800 ^ 0x0210_8800);
    assert_eq!(NODE_COMMISSIONING_CAPABILITY, 0b0000_1001, "steering and touchlink (Table 5)");
}
