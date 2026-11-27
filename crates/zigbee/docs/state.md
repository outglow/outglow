Where the stack is on its way into a network.

| State | Meaning |
|---|---|
| `Down` | on no network; waiting to scan (at once after start, 3 to 5 s after a failed round), or, with no steering procedure running, for [`Core::commission`](crate::stack::Core::commission) |
| `Scan` | sending beacon requests channel by channel and collecting beacons; also the state while a joined stack that lost its network searches for it |
| `AssocPoll` | an association request was acknowledged; about to ask the parent for the response |
| `AssocWait` | waiting for the association response |
| `WaitKey` | has an address; waiting for the network key |
| `Up` | joined: routing, answering, relaying |
| `Rejoin` | an end device on its network (the `Network` record is kept) without a parent: started cold and rejoining it (BDB 3.0.1 clause 7.1), or it took its parent for lost, was told to leave and rejoin, saw its parent leave, has an address another device has, or its local timeout ran out with a frame to send (R22 2.5.4.5.5, 3.6.10.6); waiting for a Rejoin Response or for the next attempt; it takes in no frame but a Rejoin Response and sends nothing but its rejoin |

Only `Up` means the device is on a network ([`Core::is_joined`]).

The numeric values of the variants are not a stable interface, although the
firmware of this repository publishes `state as u8` on its debug link.
