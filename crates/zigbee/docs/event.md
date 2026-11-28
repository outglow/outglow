What the core tells the application of, through
[`Application::event`](crate::stack::Application::event).

| `Event` | When | Made since |
|---|---|---|
| `Link(link)` | the [`Link`](crate::stack::Link) changed during a step, told at its end | now |
| `Sent { handle, outcome }` | the sending of the frames of one [`Cx::send`](crate::stack::Cx::send) ended, told at the start of the next step | now (feature `zcl-client`) |
| `DefaultResponse { handle, command, status }` | a Default Response came for the application's command `handle` (ZCL8 2.5.12.3), while it waited for one | now (feature `zcl-client`) |
| `Response { handle, frame }` | another frame of the server with the transaction number of `handle` (a cluster response, or a global one such as Read Attributes Response, [`frame.global`](crate::stack::ZclCommand::global)), while it waited | now (feature `zcl-client`) |
| `Unanswered { handle }` | nothing came within the `await_ms` of the [`SendOptions`](crate::stack::SendOptions) | now (feature `zcl-client`) |
| `Bound { ep, cluster }` | a `Bind_req` or `Unbind_req` made or removed a binding of `ep` and `cluster` ([`Cx::has_binding`](crate::stack::Cx::has_binding) says which is left); a request that changes nothing tells nothing | now |
| `Rejoined` | an end device that started on its network got its Rejoin Response and is `Up` again (BDB 3.0.1 clause 7.1 step 5) | now |
| `RejoinFailed { retry_in_ms }` | a session of that rejoin found no parent, or none that gave it a network key it could read; the next one starts in `retry_in_ms` | now |
| `NeedsCommissioning` | an end device whose Trust Center link key was never verified (no link key exchange, or a Trust Center before r21) failed [`TRUST_CENTER_REJOIN_SESSIONS_MAX`](crate::stack::bdb::TRUST_CENTER_REJOIN_SESSIONS_MAX) rejoin sessions in a row that ended in a Trust Center rejoin: a Trust Center with `allowRejoins` FALSE (R22 Table 4-33) will not take it back, so it is the user's to steer it again; told once, and the later sessions rejoin secured only | now |
| `LinkKeyExchange { ok }` | the exchange of the Trust Center link key that a start resumed (not the one of a steering, whose end is [`Application::commissioned`](crate::stack::Application::commissioned)) ended: `ok` when key B was confirmed or the Trust Center needs none (BDB 10.2.5 step 5); after [`LINK_KEY_SESSIONS_MAX`](crate::stack::bdb::LINK_KEY_SESSIONS_MAX) failures the node keeps key A and tries no more until its RAM is lost | now |
| `AddressChanged { short }` | the node's network address changed during a step in which it was on its network and is `Up` after it: a router that chose a new one after an address conflict, an end device given one by its parent in a Rejoin Response, asked for or not (the NLME-NWK-STATUS.indication "Network Address Update" of R22 3.6.1.9.3), told after `Link` | now |

For one send the order is `Sent`, then at most one of `DefaultResponse`,
`Response` and `Unanswered`; an answer that comes before `Sent` was told
has `Sent` told first. A command of a server to the application's
client side without a transaction of the application is not an event: it
reaches [`Application::command`](crate::stack::Application::command) with
[`ZclCommand::to_client`](crate::stack::ZclCommand::to_client) set.

`Response` borrows the received frame, so the event is made while the frame
is handled, and the application may not keep it beyond the call. That a
touchlink initiator asks the node to identify is not an event either; it has
its own hook, [`Application::identify`](crate::stack::Application::identify).
