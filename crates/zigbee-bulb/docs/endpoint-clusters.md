The input clusters of the product's endpoint 1, as one list for
[`ProductApp::new`]: the lamp's (`lamp`,
[`LightApp::clusters`](zigbee_light::LightApp::clusters)), then the BLE
settings cluster 0xFC5F when `ble`, then those of the applications around
the lamp (`more`, the two of `zigbee_sense::CLUSTERS`). This is the order
the simple descriptor of the bulb always had.

`const fn`s, so that the firmware makes the list at compile time:

```
use zigbee_bulb::{endpoint_clusters, endpoint_clusters_len, SETTINGS};
const LAMP: &[u16] = &[0x0000, 0x0003, 0x0006];
const MORE: &[u16] = &[0x0406];
static ALL: [u16; endpoint_clusters_len(LAMP, true, MORE)] = endpoint_clusters(LAMP, true, MORE);
assert_eq!(ALL, [0x0000, 0x0003, 0x0006, SETTINGS, 0x0406]);
```
