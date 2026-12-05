The highest identifier among the lamp's records and the core's: 25, the
core's `Bindings1` (the 9th to 16th bindings of a router), above the lamp's
[`TRANSITIONS`](LightApp::TRANSITIONS) (24) and the core's `Reports1` (23,
the second record of the configured reports; the lamp's
[`SCENES`](LightApp::SCENES) is 5). It is above the records of a product
beside the lamp (18 for the BLE settings of `zigbee-bulb`, 19 for the motion
sensing of `zigbee-sense`), so their bounds, `zigbee_bulb::NV_LAST` and
`zigbee_sense::NV_LAST`, are 25 too. A store that keeps the identifiers up
to a bound (`bulb_core::nv::NvLog` of the bulb) is sized by it. The core's
record of an end device, 22 (`NvItem::EndDevice`), is below it but is
written only by an end device, never by a router like the lamp.
