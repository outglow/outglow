What the core tells the application of, through
[`Application::event`](crate::stack::Application::event).

| `Event` | When | Made since |
|---|---|---|
| `Link(link)` | the [`Link`](crate::stack::Link) changed during a step, told at its end | now |
| `Sent { handle, outcome }` | the sending of the frames of one [`Cx::send`](crate::stack::Cx::send) ended, told at the start of the next step | now (feature `zcl-client`) |
| `DefaultResponse { handle, command, status }` | a Default Response came for the application's command `handle` (ZCL8 2.5.12.3) | client responses (ZCL-05) |
| `Response { handle, frame }` | another response with the transaction number of `handle` | ZCL-05 |
| `Unanswered { handle }` | nothing came within the `await_ms` of the [`SendOptions`](crate::stack::SendOptions) | ZCL-05 |
| `Bound { ep, cluster }` | a `Bind_req` or `Unbind_req` made or removed a binding of `ep` and `cluster` ([`Cx::has_binding`](crate::stack::Cx::has_binding) says which is left); a request that changes nothing tells nothing | now |
| `Rejoined` | an end device that started on its network got its Rejoin Response and is `Up` again (BDB 3.0.1 clause 7.1 step 5) | now |
| `RejoinFailed { retry_in_ms }` | a session of that rejoin found no parent; the next one starts in `retry_in_ms` | now |

The variants that are not made yet are here so that the shape of the
interface is fixed: an application matches them all today and needs no
change when they start to come. A command of a server to the application's
client side without a transaction of the application is not an event: it
reaches [`Application::command`](crate::stack::Application::command) with
[`ZclCommand::to_client`](crate::stack::ZclCommand::to_client) set.

`Response` borrows the received frame, so the event is made while the frame
is handled, and the application may not keep it beyond the call. That a
touchlink initiator asks the node to identify is not an event either; it has
its own hook, [`Application::identify`](crate::stack::Application::identify).
