The input clusters of the lamp's endpoint 1 for this identity, as its
simple descriptor lists them: Basic, Identify, Groups, Scenes, On/Off,
Level Control, Color Control when `color_temperature`, Diagnostics,
Touchlink and, when `ble`, the BLE settings cluster 0xFC5F.

A `const fn`, for a product that adds clusters of its own to the lamp's
endpoint and needs the whole list as a `'static` slice
(`zigbee_sense::with_sensing` makes one at compile time).
