A record of the application, by its identifier, for
[`Cx::nv_load`](crate::stack::Cx::nv_load) and
[`Cx::nv_store`](crate::stack::Cx::nv_store).

The application chooses the number and makes the item with
[`new`](AppItem::new), best as a `const`. The numbers of the core's records
([`NvItem::of`]) and 0 and 255 are not the application's: `new` panics for
them, which in a `const` is an error at compile time. So no value of this
type names a record of the core, and `Cx` writes only the application's
records. Every other number from 1 to 254 is handed to the HAL as it is (as
an [`NvId`]), so a record keeps its number across firmware updates, as the
core's do.

The lamp uses 5 (`zigbee_light::LightApp::SCENES`) and 24
(`zigbee_light::LightApp::TRANSITIONS`), the bulb 18 (`zigbee_bulb::RECORD`,
its BLE settings) and the motion sensing around it (`zigbee-sense`) 19: 5, 18
and 19 the numbers these records had when they were part of [`NvItem`], so a
bulb updated over the air keeps them, 24 the first above the core's when it
was added (the core's `Bindings1`, 25, came later). A
HAL whose store keeps only the identifiers up to a bound (the bulb's,
`bulb_core::nv::NvLog`) must be sized for the application's records too
(`zigbee_light::LightApp::NV_LAST` for the lamp).

Records are at most 160 octets, as the core's.
