# zigbee-sensors

The ZCL clusters of sensors on the `zigbee` stack, `no_std` and without
allocation. Each cluster is a value the application owns and delegates to
from its `Application` methods, behind a feature of its own:

| Feature | Cluster |
|---|---|
| `ias-zone` | IAS Zone 0x0500 (ZCL8 8.2) |
