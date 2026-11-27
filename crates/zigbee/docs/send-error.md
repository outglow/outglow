Why a frame of the application was not sent (for `Cx::send`, ZCL-04).

| `SendError` | Meaning |
|---|---|
| `NotJoined` | the node is not on a network ([`Link::Up`](crate::stack::Link::Up)) |
| `NoBinding` | [`Dest::Bindings`](crate::stack::Dest::Bindings) and the endpoint has no binding of the cluster |
| `Busy` | the core cannot take another transaction now |
| `TooLong` | the payload does not fit in one frame |
