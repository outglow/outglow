The constant description of a device, given to the stack at construction.

The fields, since they carry no documentation of their own:

| Field | Meaning | Where it shows |
|---|---|---|
| `manufacturer` | manufacturer name | Basic cluster, attribute 0x0004 |
| `model` | model identifier | Basic cluster, attribute 0x0005 |
| `sw_build` | software build string | Basic cluster, attribute 0x4000 |
| `manufacturer_code` | the manufacturer code of the device's maker | node descriptor; OTA image queries; the manufacturer-specific attributes of Diagnostics on endpoint 1 and the reports of manufacturer-specific attributes; the lamp takes its own manufacturer-specific frames only with this code |
| `app_version` | application version | Basic cluster, attribute 0x0001 |
| `hw_version` | hardware version | Basic cluster, attribute 0x0003 |
| `image_type` | OTA image type of this device | OTA image queries; an offered image must match it |
| `file_version` | OTA file version of the running firmware | OTA image queries; an offered image of the same version is not downloaded, one of any other version is |
| `touchlink_master_key` | the touchlink master key, if the maker holds one | with `None` the touchlink target offers only the development and certification keys |
| `install_code` | a 16-octet install code, without its CRC | the link key derived from it is accepted, next to the default keys, for the network key at joining |
| `role` | the device's [`Role`](crate::mac::Role) | capability information and node descriptor only; see there |
| `mains_powered` | whether the device is mains powered | capability information |

The Basic cluster is served by the application, not by the core: the lamp
shows these fields there, and another application can read them through
[`Cx::identity`](crate::stack::Cx::identity) for a Basic cluster of its own.

The remaining fields belong to the lamp application,
[`LightApp`](crate::stack::LightApp), and to the Outglow product. Every
device fills them in on this branch; an application of another type is free
to ignore them (the core reads only `sense`, with the `sense` feature). They
will move out of `Identity` with the rest of the lamp:

| Field | Meaning |
|---|---|
| `color_temperature` | the lamp has tunable white: adds the Color Control cluster and makes the device a Color Temperature Light instead of a Dimmable Light |
| `ct_min`, `ct_max` | the range of colour temperatures, in mireds |
| `color` | the lamp has full colour: an Extended Color Light |
| `ble` | the product's BLE settings cluster is offered |
| `sense` | (only with the `sense` feature) the product's motion sensing is offered |

An `Identity` is `Copy` and all its fields are plain data, so it can be a
`const`.
