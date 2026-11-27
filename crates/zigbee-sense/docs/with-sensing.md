`clusters` followed by Occupancy Sensing and 0xFC5E ([`CLUSTERS`]), for the
input clusters of endpoint 1 given to [`Sensing::new`]. `N` is
`clusters.len() + 2`; another `N` fails to compile in a `static`.

```
use zigbee::stack::LightApp;
# let identity = zigbee::stack::Identity {
#     manufacturer: "", model: "", sw_build: "", manufacturer_code: 0x1141, app_version: 1,
#     hw_version: 1, color_temperature: false, ct_min: 153, ct_max: 454, color: false,
#     image_type: 0, file_version: 0, touchlink_master_key: None, install_code: None,
#     role: zigbee::mac::Role::Router, mains_powered: true, ble: false,
# };
let lamp = LightApp::clusters(&identity);
let all: [u16; 10] = zigbee_sense::with_sensing(lamp);
assert_eq!(all[..8], *lamp);
assert_eq!(all[8..], zigbee_sense::CLUSTERS);
```
