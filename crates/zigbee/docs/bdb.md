The numbers of the Base Device Behavior specification (BDB 3.0.1, document
16-02828-012) the stack uses, under the names of the specification.

The constants of clause 5.1 (Table 1):

- `bdbcMaxSameNetworkRetryAttempts`, 10: [`MAX_SAME_NETWORK_RETRY_ATTEMPTS`].
- `bdbcMinCommissioningTime`, 180 s: [`MIN_COMMISSIONING_TIME_S`]; how long
  the node opens the network after its join.
- `bdbcRecSameNetworkRetryAttempts`, 3: [`REC_SAME_NETWORK_RETRY_ATTEMPTS`].
- `bdbcTCLinkKeyExchangeTimeout`, 5 s: [`TC_LINK_KEY_EXCHANGE_TIMEOUT_MS`];
  the wait for each answer of the Trust Center link key exchange of clause
  10.2.5.

Defaults of the attributes of clause 5.3 (Table 3):

- `bdbTCLinkKeyExchangeAttemptsMax`, 3:
  [`TC_LINK_KEY_EXCHANGE_ATTEMPTS_MAX`]; each request of the exchange is
  sent at most this many times.
- `bdbPrimaryChannelSet` 0x02108800 (channels 11, 15, 20, 25) and
  `bdbSecondaryChannelSet`, the other channels of 0x07fff800:
  [`PRIMARY_CHANNEL_SET`] and [`SECONDARY_CHANNEL_SET`].
- `bdbNodeCommissioningCapability` (Table 5), network steering and
  touchlink: [`NODE_COMMISSIONING_CAPABILITY`].

[`NODE_COMMISSIONING_CAPABILITY`]: crate::stack::bdb::NODE_COMMISSIONING_CAPABILITY
[`MAX_SAME_NETWORK_RETRY_ATTEMPTS`]: crate::stack::bdb::MAX_SAME_NETWORK_RETRY_ATTEMPTS
[`MIN_COMMISSIONING_TIME_S`]: crate::stack::bdb::MIN_COMMISSIONING_TIME_S
[`REC_SAME_NETWORK_RETRY_ATTEMPTS`]: crate::stack::bdb::REC_SAME_NETWORK_RETRY_ATTEMPTS
[`TC_LINK_KEY_EXCHANGE_TIMEOUT_MS`]: crate::stack::bdb::TC_LINK_KEY_EXCHANGE_TIMEOUT_MS
[`TC_LINK_KEY_EXCHANGE_ATTEMPTS_MAX`]: crate::stack::bdb::TC_LINK_KEY_EXCHANGE_ATTEMPTS_MAX
[`PRIMARY_CHANNEL_SET`]: crate::stack::bdb::PRIMARY_CHANNEL_SET
[`SECONDARY_CHANNEL_SET`]: crate::stack::bdb::SECONDARY_CHANNEL_SET
