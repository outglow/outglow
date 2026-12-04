The highest identifier among the lamp's records and the core's: 24, the
lamp's [`TRANSITIONS`](LightApp::TRANSITIONS), above the core's 23
(`Reports1`, the second record of the configured reports; the lamp's
[`SCENES`](LightApp::SCENES) is 5). It is above the records of a product
beside the lamp (18 for the BLE settings of `zigbee-bulb`, 19 for the motion
sensing of `zigbee-sense`), so their bounds, `zigbee_bulb::NV_LAST` and
`zigbee_sense::NV_LAST`, are 24 too. A store that keeps the identifiers up
to a bound (`bulb_core::nv::NvLog` of the bulb) is sized by it. The core's
record of an end device, 22 (`NvItem::EndDevice`), is below it but is
written only by an end device, never by a router like the lamp.
