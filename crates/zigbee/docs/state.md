Where the stack is on its way into a network.

| State | Meaning |
|---|---|
| `Down` | on no network; waiting to scan (at once after start, 3 to 5 s after a failed round), or, with no steering procedure running, for [`Core::commission`](crate::stack::Core::commission) |
| `Scan` | sending beacon requests channel by channel and collecting beacons; also the state while a joined stack that lost its network searches for it |
| `AssocPoll` | an association request was acknowledged; about to ask the parent for the response |
| `AssocWait` | waiting for the association response |
| `WaitKey` | has an address; waiting for the network key |
| `Up` | joined: routing, answering, relaying |

Only `Up` means the device is on a network ([`Core::is_joined`]).

The numeric values of the variants are not a stable interface, although the
firmware of this repository publishes `state as u8` on its debug link.
