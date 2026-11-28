The input clusters of the lamp's endpoint 1 for this identity, as its
simple descriptor lists them: Basic, Identify, Groups, Scenes, On/Off,
Level Control, Color Control when `color_temperature`, Diagnostics and
Touchlink (each of the last three when the stack serves it).

A `const fn`, for a product that adds clusters of its own to the lamp's
endpoint and needs the whole list as a `'static` slice
(`zigbee_sense::with_sensing` and `zigbee_bulb::endpoint_clusters` make
one at compile time).
