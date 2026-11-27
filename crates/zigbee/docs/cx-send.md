Sends a cluster-specific command of the application's client side: from
endpoint `ep`, on `cluster`, command `command` with `payload`, to `to`
([`Dest`](crate::stack::Dest)), and returns the [`Handle`] of its
transaction. The feature `zcl-client` has the table this takes; without it
every send is [`SendError::Busy`].

The core builds the ZCL header (ZCL8 2.4.1): frame type cluster-specific,
direction client to server (bit 3 clear, ZCL8 2.4.1.1.3), the manufacturer
code of [`SendOptions::manufacturer`](crate::stack::SendOptions) if any
(bit 2), Disable Default Response from the options (bit 4, ZCL8 2.4.1.1.4),
the reserved bits zero; so the frame control is 0x01, 0x11 with the Default
Response disabled, 0x05 or 0x15 with a manufacturer code. The transaction
sequence number is a new one of the core's single counter, which the
reports, Green Power and the application's [`next_zcl_seq`](Cx::next_zcl_seq)
also take (ZCL8 2.4.1.3), wrapping from 255 to 0. The frame goes through
APSDE-DATA (ZCL8 2.3.1) under the profile of `ep`:

| `to` | Sent as |
|---|---|
| `Bindings` | one frame to each binding of `ep` and `cluster` in the core's table: an APS group frame for a group binding, a unicast for one to a node, all with the same sequence number. A binding whose node's short address the core does not know gets no frame; the core asks for the address (`NWK_addr_req`, as for a report) |
| `Group(id)` | one APS group frame, broadcast to the nodes with the receiver on (R22 2.2.4.1.1); no Default Response comes of it (ZCL8 2.5.12.2) |
| `Node { short, ep }` | one unicast to that endpoint |

Refused, with nothing sent and no sequence number taken:

| Error | When |
|---|---|
| `NotJoined` | the node is not on its network |
| `NotOutput` | `ep` is not one of the application's endpoints with `cluster` among its output clusters (only the client side of a cluster sends client commands, ZCL8 3.8.3, 3.10.3) |
| `TooLong` | the frame would not fit one APS frame with APS security (60 octets of payload, 58 with a manufacturer code) |
| `NoBinding` | `Bindings`, and `ep` has no binding of `cluster` |
| `Busy` | every entry of the table of transactions is taken |

The result of the sending is told in the next step as
[`Event::Sent`](crate::stack::Event::Sent), once per send: `Delivered` when
every frame went (the parent or the next hop acknowledged it at the MAC, or
it was a broadcast), otherwise the first failure: `NoAck`, `NoParent`
(an end device rejoining, which sends nothing), `NoAddress` (a binding
without a known address). A router whose frame waits for a route discovery
does not know the result when it sends, and tells no `Sent` for it; a frame
it tries again later is told by its first attempt. Until it is told, the
send keeps its entry of the table.
