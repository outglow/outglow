A cluster-specific ZCL command, as [`Application::command`] receives it.

| Field | Meaning |
|---|---|
| `src` | the short address of the sender |
| `src_ep` | the sender's endpoint |
| `ep` | the application's endpoint the command is for; for a frame to the broadcast endpoint 0xFF, the endpoint being served (the command is offered once per endpoint that has the cluster) |
| `cluster` | the cluster: one of the input clusters of `ep`, or of its output clusters when `to_client` |
| `mfr` | the manufacturer code of a manufacturer-specific command (one that [`Application::manufacturer`] accepted), `None` otherwise |
| `id` | the command identifier |
| `seq` | the ZCL transaction sequence number, for a response |
| `unicast` | whether the frame was an APS unicast to this node; `false` for a broadcast or a group |
| `to_client` | the direction bit of the frame control (ZCL8 2.4.1.1.3): `true` for a command of a server to the client side of the application, `false` for one of a client to its server side |
| `payload` | the command's payload, after the ZCL header |

The type is `#[non_exhaustive]`: the core builds it, an application only
reads it.
