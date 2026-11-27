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

The lamp uses 5 ([`LightApp::SCENES`](crate::stack::LightApp::SCENES)), 18
([`LightApp::SETTINGS`](crate::stack::LightApp::SETTINGS)), and the
motion sensing around it (`zigbee-sense`) 19: the numbers these records had when
they were part of [`NvItem`], so a bulb updated over the air keeps them. A
HAL whose store keeps only the identifiers up to a bound (the bulb's,
`bulb_core::nv::NvLog`) must be sized for the application's records too
([`LightApp::NV_LAST`](crate::stack::LightApp::NV_LAST) for the lamp).

Records are at most 160 octets, as the core's.
