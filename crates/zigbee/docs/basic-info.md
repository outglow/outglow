What the Basic cluster of a node says: the fields of
[`NodeInfo`](crate::stack::NodeInfo) it shares, and those only Basic has.

[`BasicInfo::new`] takes the names and versions of the node and fills the
rest with what ZCL8 3.2.2.2 gives as defaults: no date code, the power
source `Unknown`, no backup battery, the device class and type 0xFF
(unspecified). An application overrides what it knows, normally the power
source:

```
# use zigbee::mac::Role;
# use zigbee::stack::NodeInfo;
use zigbee::stack::basic::{BasicInfo, PowerSource};
# const NODE: NodeInfo = NodeInfo {
#     manufacturer: "Example", model: "door-sensor", sw_build: "0.1.0", manufacturer_code: 0xFFFF,
#     app_version: 1, hw_version: 1, image_type: 0x0001, file_version: 1,
#     touchlink_master_key: None, install_code: None, role: Role::EndDevice { rx_on_when_idle: false }, mains_powered: false,
#     #[cfg(feature = "sense")]
#     sense: false,
# };
let info = BasicInfo { power_source: PowerSource::Battery, device_type: 0xE3, ..BasicInfo::new(&NODE) };
assert_eq!(info.power_source_value(), 0x03);
let backed = BasicInfo { power_source: PowerSource::Mains, backup_battery: true, ..info };
assert_eq!(backed.power_source_value(), 0x81);
```

[`power_source_value`](BasicInfo::power_source_value) is the value of the
attribute: the code of the source, with bit 7 for the backup battery. The
lamp says mains, the lighting class (0x00) and an LED bulb (0x05).
