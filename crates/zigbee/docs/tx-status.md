The outcome of [`Radio::transmit`].

| Variant | Meaning | [`delivered`](TxStatus::delivered) |
|---|---|---|
| `Sent` | sent; the frame asked for no acknowledgement | `true` |
| `Acked { frame_pending }` | acknowledged; `frame_pending` is the pending bit of the ACK | `true` |
| `NoAck` | sent, with all retries, and never acknowledged | `false` |
| `ChannelBusy` | the channel was not clear | `false` |

The stack does not read `frame_pending` yet: it is there for an end device
polling its parent.

[`TxStatus::code`] is the number the status has in a [`Trace`]
(`trace::TX_OK`, `trace::TX_NO_ACK`, `trace::TX_BUSY`).
