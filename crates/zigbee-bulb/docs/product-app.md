The application of the Outglow bulb: the lamp (`A`, a
[`Light`](zigbee_light::Light): the [`LightApp`](zigbee_light::LightApp) or
an application around it) and the product's own clusters beside it (see the
crate's page).

`ProductApp` serves the BLE settings cluster 0xFC5F on endpoint 1, the
objects of endpoints 2 to 8 and the BLE counters of Diagnostics, and passes
every other [`Application`] call on to `A`. It replaces the input clusters
of endpoint 1 with the list it was built with. Before a write of its own
attributes it settles the lamp's On/Off counts
([`LightApp::settle_counts`](zigbee_light::LightApp::settle_counts)), as
the lamp does before each of its own. On a Reset to Factory Defaults
(Basic, ZCL8 3.2.2.3.1) it sets BLE back to on with the default window and
stores that, then lets `A` reset; on a factory reset of the node it forgets
the settings in RAM (the core erases the records).
