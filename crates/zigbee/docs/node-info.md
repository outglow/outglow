The constant description of the node, the part of the device's description
the core reads, given to the stack at construction.

The fields, since they carry no documentation of their own:

| Field | Meaning | Where it shows |
|---|---|---|
| `manufacturer` | manufacturer name | Basic cluster, attribute 0x0004 |
| `model` | model identifier | Basic cluster, attribute 0x0005 |
| `sw_build` | software build string | Basic cluster, attribute 0x4000 |
| `manufacturer_code` | the manufacturer code of the device's maker | node descriptor; OTA image queries; the manufacturer-specific attributes of Diagnostics and the reports of manufacturer-specific attributes |
| `app_version` | application version | Basic cluster, attribute 0x0001 |
| `hw_version` | hardware version | Basic cluster, attribute 0x0003 |
| `image_type` | OTA image type of this device | OTA image queries; an offered image must match it |
| `file_version` | OTA file version of the running firmware | OTA image queries; an offered image of the same version is not downloaded, one of any other version is |
| `touchlink_master_key` | the touchlink master key, if the maker holds one | with `None` the touchlink target offers only the development and certification keys |
| `install_code` | a 16-octet install code, without its CRC | the link key derived from it (BDB 10.1.2), once when the stack is made, is accepted next to the default keys for the network key at joining and is then the node's key A until the link key exchange replaces it; after the join it is never tried again (BDB 10.2.3), and [`crypto::install_code_with_crc`](crate::crypto::install_code_with_crc) gives the code with its CRC for a label |
| `role` | the device's [`Role`](crate::mac::Role) | capability information and node descriptor only; see there |
| `mains_powered` | whether the device is mains powered | capability information |

The Basic cluster is served by the application, not by the core: the lamp
shows the names and versions there, and another application reads them
through [`Cx::node`](crate::stack::Cx::node) for a Basic cluster of its own.

[`Stack::with`](crate::stack::Stack::with) and
[`Stack::with_in`](crate::stack::Stack::with_in) take a `NodeInfo`; the
lamp's constructors take an [`Identity`](crate::stack::Identity), which
holds the same fields and the lamp's, and give the core its
[`node`](crate::stack::Identity::node). A `NodeInfo` is `Copy` and all its
fields are plain data, so it can be a `const`.
