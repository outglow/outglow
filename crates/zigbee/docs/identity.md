The constant description of a lamp, given to the lamp's constructors
[`Stack::new`](crate::stack::Stack::new) and
[`Stack::new_in`](crate::stack::Stack::new_in).

It holds every field of [`NodeInfo`](crate::stack::NodeInfo), with the same
meaning (see there), and the lamp's own. The constructors give the core the
first ([`Identity::node`]) and the lamp application,
[`LightApp`](crate::stack::LightApp), the second; the core never reads the
lamp's fields:

| Field | Meaning |
|---|---|
| `color_temperature` | the lamp has tunable white: adds the Color Control cluster and makes the device a Color Temperature Light instead of a Dimmable Light |
| `ct_min`, `ct_max` | the range of colour temperatures, in mireds |
| `color` | the lamp has full colour: an Extended Color Light |
| `ble` | the product's BLE settings cluster is offered |

The lamp takes its own manufacturer-specific frames (the BLE settings
cluster) only with `manufacturer_code`.

A device with an application of its own fills in a `NodeInfo` instead and
constructs the stack with [`Stack::with`](crate::stack::Stack::with) or
[`Stack::with_in`](crate::stack::Stack::with_in). An `Identity` is `Copy`
and all its fields are plain data, so it can be a `const`.
