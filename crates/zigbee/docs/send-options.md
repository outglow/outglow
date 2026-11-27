How a frame of the application is sent, for [`Cx::send`](crate::stack::Cx::send).

| Field | Meaning |
|---|---|
| `disable_default_response` | bit 4 of the frame control (ZCL8 2.4.1.1.4): the receiver answers with a Default Response only on an error |
| `aps_ack` | ask for an APS acknowledgement of the destination; not made yet (the APS acknowledgement of data is SEC-10's), so it changes nothing |
| `manufacturer` | a manufacturer code: the command is manufacturer-specific (bit 2 of the frame control, ZCL8 2.4.1.1.2, and the code after it) |
| `server` | the command is one of the server side of the cluster (a Check-in of Poll Control, ZCL8 3.16.4.4): direction server to client (bit 3 of the frame control, ZCL8 2.4.1.1.3), from an endpoint that lists the cluster among its input clusters instead of its output clusters; an answer it waits for is a frame of the client side |
| `await_ms` | 0: nothing is awaited, and a sleeping end device polls no more than it would have; otherwise the transaction stays open for this long or until the answer: a sleeping end device polls fast ([`Holder::Transaction`](crate::stack::Holder::Transaction)), the first time 100 ms after the send, and stops at the answer, and the core tells [`Event::DefaultResponse`](crate::stack::Event::DefaultResponse), [`Event::Response`](crate::stack::Event::Response) or, at the end of the time, [`Event::Unanswered`](crate::stack::Event::Unanswered) |

`Default` is all off.
