Why a frame of the application was not sent by [`Cx::send`](crate::stack::Cx::send).

| `SendError` | Meaning |
|---|---|
| `NotJoined` | the node is not on a network ([`Link::Up`](crate::stack::Link::Up)) |
| `NoBinding` | [`Dest::Bindings`](crate::stack::Dest::Bindings) and the endpoint has no binding of the cluster |
| `NotOutput` | the endpoint does not list the cluster among its output clusters (among its input clusters for a command of the server side, [`SendOptions::server`](crate::stack::SendOptions)), or is not an endpoint of the application |
| `Busy` | the table of transactions is full, or the core has none (built without the feature `zcl-client`) |
| `TooLong` | the payload does not fit in one APS frame with security |
