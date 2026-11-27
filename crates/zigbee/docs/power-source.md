The primary power source of the node, the values of the PowerSource
attribute of Basic without its bit 7 (ZCL8 3.2.2.2.8, Table 3-8).

| `PowerSource` | [`code`](PowerSource::code) |
|---|---|
| `Unknown` | 0x00 |
| `Mains` | 0x01, single phase |
| `MainsThreePhase` | 0x02 |
| `Battery` | 0x03 |
| `Dc` | 0x04, a DC source |
| `EmergencyConstant` | 0x05, emergency mains, constantly powered |
| `EmergencyTransfer` | 0x06, emergency mains and a transfer switch |

The attribute shall be one of these, with bit 7 set when and only when the
device has a battery as a backup source:
[`BasicInfo::backup_battery`](crate::stack::basic::BasicInfo::backup_battery).
[`ALL`](PowerSource::ALL) is every variant, once.
