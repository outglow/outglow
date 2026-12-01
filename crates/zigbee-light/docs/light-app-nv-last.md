The highest identifier among the lamp's records and the core's: 17, the
core's `Reports` (the lamp's [`SCENES`](LightApp::SCENES) is 5); a product
with records of its own beside the lamp's has a higher one (18 with the BLE
settings of `zigbee-bulb`, `zigbee_bulb::NV_LAST`, 19 with the motion
sensing of `zigbee-sense`, `zigbee_sense::NV_LAST`). A store
that keeps the identifiers up to a bound (`bulb_core::nv::NvLog` of the
bulb) is sized by it. The core's record of an end device, 22
(`NvItem::EndDevice`, [`NvItem::MAX_ID`](zigbee::hal::NvItem::MAX_ID)), is
above it and is written only by an end device, never by a router like the
lamp; the store of an end device is sized by the higher of its records and
`NvItem::MAX_ID`.
