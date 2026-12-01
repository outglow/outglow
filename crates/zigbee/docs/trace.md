The numbers used in a [`Trace`].

A trace event has a `kind` and a `detail` whose meaning depends on the kind.
The constants without a prefix are kinds; the prefixed ones are the details
of one kind:

| Kind | About | Details |
|---|---|---|
| `TX` | a network frame the stack sent | `TX_OK`, `TX_NO_ACK`, `TX_BUSY` (the [`TxStatus`]), `TX_FOR_CHILD` (held for a sleepy child), `TX_TOO_LONG` (did not fit a frame; not sent) |
| `RELAY` | a frame relayed for another device | |
| `DROP` | a frame that was to be sent on and was dropped | `DROP_*`: why |
| `HOLD` | a frame put aside, to be sent again or until a route is found | |
| `HELD_FAIL` | a frame put aside and given up | `FAIL_*`: why |
| `NWK_STATUS` | a network status command | |
| `RX_DROP` | a received frame that was rejected | `RX_*`: why |
| `BROADCAST` | the broadcast transaction table | |

The other fields of [`Trace`] are the network sequence number and source of
the frame, the neighbour concerned and a value that depends on the kind.
Their contents per kind are not specified beyond the code. The trace is a
development aid and may change.
