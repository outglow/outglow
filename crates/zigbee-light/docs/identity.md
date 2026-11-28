The constant description of a lamp, given to the lamp's constructors
[`Stack::new`](crate::NewLightStack::new) and
[`Stack::new_in`](crate::NewLightStack::new_in).

It holds every field of [`NodeInfo`](zigbee::stack::NodeInfo), with the same
meaning (see there), and the lamp's own. The constructors give the core the
first ([`Identity::node`]) and the lamp application,
[`LightApp`](crate::LightApp), the second; the core never reads the
lamp's fields:

| Field | Meaning |
|---|---|
| `color_temperature` | the lamp has tunable white: adds the Color Control cluster and makes the device a Color Temperature Light instead of a Dimmable Light |
| `ct_min`, `ct_max` | the range of colour temperatures, in mireds |
| `color` | the lamp has full colour: an Extended Color Light |

The lamp has no manufacturer-specific cluster; a product around it that has
one takes its frames with `manufacturer_code` (the BLE settings of
`zigbee_bulb`).

A device with an application of its own fills in a `NodeInfo` instead and
constructs the stack with [`Stack::with`](zigbee::stack::Stack::with) or
[`Stack::with_in`](zigbee::stack::Stack::with_in). An `Identity` is `Copy`
and all its fields are plain data, so it can be a `const`.
