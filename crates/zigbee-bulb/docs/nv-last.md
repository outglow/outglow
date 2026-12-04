The highest identifier among the product's records, the lamp's and the
core's: 23, the core's second record of the configured reports
(`zigbee::hal::NvItem::Reports1`), above the product's own [`RECORD`] (18). A
store that keeps the identifiers up to a bound (`bulb_core::nv::NvLog` of the
bulb) is sized by it; with the motion sensing of `zigbee-sense` the bound is
the higher of this and `zigbee_sense::NV_LAST`, 23 as well.
