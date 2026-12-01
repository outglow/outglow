One endpoint of the application, as [`Application::endpoint`] describes it.

| Field | Meaning |
|---|---|
| `id` | the endpoint number, 1 to 240 (0 is ZDO, 242 Green Power, 255 the broadcast endpoint); see [`Application::endpoint`] for why 1 to 64 is safer |
| `profile` | the profile in `Simple_Desc_rsp`, and the one `Match_Desc_req` must name (or the wildcard 0xFFFF); a received frame is delivered to the endpoint only under this profile or the wildcard, and the answers and reports of the endpoint go out under it |
| `device_id`, `device_version` | the device in `Simple_Desc_rsp`; touchlink reports those of the first endpoint |
| `in_clusters` | the server clusters: the clusters whose ZCL frames the core serves on this endpoint, listed in `Simple_Desc_rsp` and matched against the input clusters of a `Match_Desc_req` |
| `out_clusters` | the client clusters, listed in `Simple_Desc_rsp` and matched against the output clusters of a `Match_Desc_req`; the first endpoint that lists OTA Upgrade (0x0019) is the one of the OTA client |

The cluster lists are `&'static`, so an endpoint is usually a `const`.
