How the sending of an application's frame ended, in
[`Event::Sent`](crate::stack::Event::Sent).

| `Outcome` | Meaning |
|---|---|
| `Delivered` | the next hop acknowledged the frame (or, with [`SendOptions::aps_ack`](crate::stack::SendOptions::aps_ack), the destination did) |
| `NoAck` | the MAC or the APS gave up without an acknowledgement |
| `NoParent` | an end device without a parent to send through |
| `Expired` | the frame waited too long to be sent |

Not made by the core yet (see [`Handle`](crate::stack::Handle)).
