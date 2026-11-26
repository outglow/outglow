One endpoint of the application, as [`Application::endpoint`] describes it.

| Field | Meaning |
|---|---|
| `id` | the endpoint number, 1 to 240 (0 is ZDO, 242 Green Power, 255 the broadcast endpoint); see [`Application::endpoint`] for why 1 to 64 is safer |
| `profile` | the profile in `Simple_Desc_rsp`, and the one `Match_Desc_req` must name (or the wildcard 0xFFFF). Received frames are delivered by the Home Automation profile 0x0104 and the wildcard only, whatever this says |
| `device_id`, `device_version` | the device in `Simple_Desc_rsp`; touchlink reports the `device_id` of endpoint 1 |
| `in_clusters` | the server clusters: the clusters whose ZCL frames the core serves on this endpoint, matched by `Match_Desc_req` and listed in `Simple_Desc_rsp` |
| `out_clusters` | the client clusters, listed in `Simple_Desc_rsp` only |

The cluster lists are `&'static`, so an endpoint is usually a `const`.
