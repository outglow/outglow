How the sending of an application's frame ended, in
[`Event::Sent`](crate::stack::Event::Sent).

| `Outcome` | Meaning |
|---|---|
| `Delivered` | the next hop acknowledged the frame (or, with [`SendOptions::aps_ack`](crate::stack::SendOptions::aps_ack), the destination did) |
| `NoAck` | the MAC or the APS gave up without an acknowledgement (with `aps_ack`: four copies, none acknowledged by the destination) |
| `NoParent` | an end device without a parent to send through (it is rejoining) |
| `NoAddress` | a binding names a node whose short address the core does not know; it asked for it (`NWK_addr_req`), and a later send may reach it |
| `Expired` | the frame waited too long to be sent; not made yet |

With several frames of one send (`Dest::Bindings`) the first that did not go is told; see [`Cx::send`](crate::stack::Cx::send).
