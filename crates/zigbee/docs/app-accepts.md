Whether the application lets the core act on `request` for `cluster` of
endpoint `ep` from `from` (default: always). Asked only with the feature
`sender-check`; without it the core never asks.

A ZCL command toward a server cluster the endpoint has is asked after the
checks of the cluster and the manufacturer code and before anything is
done; a refusal is answered with a Default Response NOT_AUTHORIZED (0x7E,
ZCL8 2.6.3) to a unicast and nothing to a broadcast. A response the
application waits for (`SendOptions::await_ms`) is matched to its
transaction before the question and is not asked about. A unicast ZDO
Bind_req or Unbind_req is asked with the cluster and the source endpoint
of its binding entry; a refusal is answered with the status NOT_AUTHORIZED
(0x8D) and the binding table is left as it was.

The IAS Zone server needs this: once IAS_CIE_Address is written it acts
only on commands from that address, and refuses a binding for its cluster
from anyone else (ZCL8 8.2.2.1.3).
