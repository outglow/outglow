The product's standard objects (ZCL8 3.14), each the one server cluster of
an endpoint of its own, as the Home Automation profile has them: what a hub
reads without a description of the bulb.

| ep | cluster | object | PresentValue | only with BLE |
|---|---|---|---|---|
| 2 | Analog Input | Relayed frames lost | count since the start | |
| 3 | Analog Input | MAC retries per APS message | average | |
| 4 | Analog Input | Radio time lent to BLE | percent | yes |
| 5 | Analog Input | Router neighbours | count | |
| 6 | Analog Input | End-device children | count | |
| 7 | Binary Value | Allow end devices to join | writable | |
| 8 | Analog Value | BLE window after power-on | minutes, 1 to 1440, writable | yes |
| 9 | Multistate Value | BLE mode | 1 Always on, 2 Power-on window, 3 Off; writable | yes |
| 10 | Binary Input | BLE running | | yes |

Every object has Description, OutOfService (always FALSE and read-only, as
R\*W allows), StatusFlags (so 0: no alarm, fault, override or out of
service), ApplicationType ("other" of its group where ZCL names no usage)
and ClusterRevision; the analog inputs MinPresentValue, MaxPresentValue and
Resolution, the analog ones EngineeringUnits, the binary ones ActiveText
and InactiveText, the multistate one NumberOfStates and StateText (an array
of character strings). PresentValue and StatusFlags are reportable, as each
of these clusters mandates. The settings (7, 8, 9) are stored, the rest is
measured.
