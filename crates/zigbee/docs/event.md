What the core tells the application of, through
[`Application::event`](crate::stack::Application::event).

| `Event` | When | Made since |
|---|---|---|
| `Link(link)` | the [`Link`](crate::stack::Link) changed during a step, told at its end | now |
| `Sent { handle, outcome }` | the sending of the frames of one [`Cx::send`](crate::stack::Cx::send) ended, told at the start of the next step | now (feature `zcl-client`) |
| `DefaultResponse { handle, command, status }` | a Default Response came for the application's command `handle` (ZCL8 2.5.12.3), while it waited for one | now (feature `zcl-client`) |
| `Response { handle, frame }` | another frame of the server with the transaction number of `handle` (a cluster response, or a global one such as Read Attributes Response, [`frame.global`](crate::stack::ZclCommand::global)), while it waited | now (feature `zcl-client`) |
| `Unanswered { handle }` | nothing came within the `await_ms` of the [`SendOptions`](crate::stack::SendOptions) | now (feature `zcl-client`) |
| `Bound { ep, cluster }` | a `Bind_req` or `Unbind_req` made or removed a binding of `ep` and `cluster` ([`Cx::has_binding`](crate::stack::Cx::has_binding) says which is left), or finding & binding made one (feature `finding-binding`); a request that changes nothing tells nothing | now |
| `Rejoined` | an end device that started on its network got its Rejoin Response and is `Up` again (BDB 3.0.1 clause 7.1 step 5) | now |
| `RejoinFailed { retry_in_ms }` | a session of that rejoin found no parent, or none that gave it a network key it could read; the next one starts in `retry_in_ms` | now |
| `NeedsCommissioning` | an end device whose Trust Center link key was never verified (no link key exchange, or a Trust Center before r21) failed [`TRUST_CENTER_REJOIN_SESSIONS_MAX`](crate::stack::bdb::TRUST_CENTER_REJOIN_SESSIONS_MAX) rejoin sessions in a row that ended in a Trust Center rejoin: a Trust Center with `allowRejoins` FALSE (R22 Table 4-33) will not take it back, so it is the user's to steer it again; told once, and the later sessions rejoin secured only | now |
| `LinkKeyExchange { ok }` | the exchange of the Trust Center link key that a start resumed (not the one of a steering, whose end is [`Application::commissioned`](crate::stack::Application::commissioned)) ended: `ok` when key B was confirmed or the Trust Center needs none (BDB 10.2.5 step 5); after [`LINK_KEY_SESSIONS_MAX`](crate::stack::bdb::LINK_KEY_SESSIONS_MAX) failures the node keeps key A and tries no more until its RAM is lost | now |
| `Identify { ep, seconds }` | endpoint `ep` starts identifying for `seconds` (an Identify command, a write of IdentifyTime, ZCL8 3.5.2.3.1, 3.5.2.2.1), stops (`seconds` 0: Identify 0, Reset to Factory Defaults, another endpoint starting), or its time ran out (`seconds` 0, told once at the end, ZCL8 3.5.2.2.1); also, with the feature `touchlink-target`, a touchlink initiator's Identify Request (ZLL 7.1.2.2.4, 0xFFFF the default 3 s), which sets no IdentifyTime. What the device shows is the application's; [`Cx::identify_time`](crate::stack::Cx::identify_time) reads the same seconds | now |
| `IdentifyEffect { ep, effect, variant }` | a Trigger Effect command (ZCL8 3.5.2.3.3): the effect identifier (0x00 blink, 0x01 breathe, 0x02 okay, 0x0B channel change, 0xFE finish, 0xFF stop) and its variant, as received; no IdentifyTime | now |
| `AddressChanged { short }` | the node's network address changed during a step in which it was on its network and is `Up` after it: a router that chose a new one after an address conflict, an end device given one by its parent in a Rejoin Response, asked for or not (the NLME-NWK-STATUS.indication "Network Address Update" of R22 3.6.1.9.3), told after `Link` | now |

For one send the order is `Sent`, then at most one of `DefaultResponse`,
`Response` and `Unanswered`; an answer that comes before `Sent` was told
has `Sent` told first. A command of a server to the application's
client side without a transaction of the application is not an event: a
cluster-specific one
reaches [`Application::command`](crate::stack::Application::command) with
[`ZclCommand::to_client`](crate::stack::ZclCommand::to_client) set, a
global one is answered by the core (the
[`Application`](crate::stack::Application) page, "Commands").

`Response` borrows the received frame, so the event is made while the frame
is handled, and the application may not keep it beyond the call. That a
touchlink initiator asks the node to identify is `Identify` on the first
endpoint of the application. The events of Identify are told with a
[`Cx`](crate::stack::Cx) whose [`hold_reply`](crate::stack::Cx::hold_reply)
holds the Default Response of the command, as for a command of the
application.
