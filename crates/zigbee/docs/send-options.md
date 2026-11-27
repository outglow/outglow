How a frame of the application is sent (for `Cx::send`, ZCL-04).

| Field | Meaning |
|---|---|
| `disable_default_response` | bit 4 of the frame control (ZCL8 2.4.1.1.4): the receiver answers with a Default Response only on an error |
| `aps_ack` | ask for an APS acknowledgement of the destination |
| `await_ms` | 0: nothing is awaited; otherwise the core holds the node awake ([`Holder::Transaction`](crate::stack::Holder::Transaction)) for this long or until the answer, then tells [`Event::DefaultResponse`](crate::stack::Event::DefaultResponse), [`Event::Response`](crate::stack::Event::Response) or [`Event::Unanswered`](crate::stack::Event::Unanswered) |

`Default` is all off.
