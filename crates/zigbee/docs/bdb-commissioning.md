How the core commissions the node: the settings an application returns from
[`Application::commissioning`](crate::stack::Application::commissioning),
read once when the stack is constructed.

- `start`: whether steering starts by itself or on request ([`Start`]).
- `primary_channels`, `secondary_channels`: `bdbPrimaryChannelSet` and
  `bdbSecondaryChannelSet` (BDB 3.0.1 clauses 5.3.8 and 5.3.10), bit `n` for
  channel `n` of page 0, 11 to 26. A round scans the primary channels first,
  then the secondary ones that are not primary, each in ascending order.
  Bits outside 11 to 26 are ignored; with no channel left in either set the
  defaults are used. The sets also bound the search of a joined node for its
  network.
- `scan_rounds`: the rounds of one steering procedure before it ends with
  `NoNetwork`; `None` scans until the node is in.
- `tclk_attempts_max`: `bdbTCLinkKeyExchangeAttemptsMax` (clause 5.3.12):
  each request of the Trust Center link key exchange is sent at most this
  many times before the exchange has failed.
- `install_code_only`: when joining, take the network key only under the key
  derived from [`NodeInfo::install_code`](crate::stack::NodeInfo::install_code)
  (the mode of clause 6.4 that considers only networks requiring it). Without
  an install code nothing is accepted then.
- `same_network_attempts`: how many joins of one network (one extended PAN
  identifier) may fail in one steering procedure before the rest of the
  procedure passes the network over; `None` tries it as often as it is
  found. A failure is an association that was refused, unacknowledged or
  unanswered, and a network key that did not come or could not be
  decrypted within `apsSecurityTimeOutPeriod` (BDB 3.0.1 clause 8.2 steps 8
  and 10). More than [`MAX_SAME_NETWORK_RETRY_ATTEMPTS`] is taken as that
  many, the most the clause allows.

- `rejoin_interval_ms`, `max_rejoin_interval_ms`: the wait after the first
  failed session of the rejoin of an end device that started on its network
  (`:Config_Rejoin_Interval` of R22 2.5.4.5.5) and the longest wait
  (`:Config_Max_Rejoin_Interval`); each failed session doubles the wait up
  to the longest, a successful rejoin starts again from the first. The
  defaults, [`REJOIN_INTERVAL_MS`] (30 s) and [`MAX_REJOIN_INTERVAL_MS`]
  (15 minutes), are a choice of this crate: neither specification gives
  values.

[`Commissioning::AUTO`] is the behaviour of the bulb and the default:
steering by itself, without limit, on the default channel sets, three
attempts, no limit on the same network. [`Commissioning::ON_REQUEST`] waits
for the application, gives up after [`REC_SAME_NETWORK_RETRY_ATTEMPTS`]
rounds and passes a network over after as many failed joins.

[`MAX_SAME_NETWORK_RETRY_ATTEMPTS`]: crate::stack::bdb::MAX_SAME_NETWORK_RETRY_ATTEMPTS
[`REJOIN_INTERVAL_MS`]: crate::stack::bdb::REJOIN_INTERVAL_MS
[`MAX_REJOIN_INTERVAL_MS`]: crate::stack::bdb::MAX_REJOIN_INTERVAL_MS
