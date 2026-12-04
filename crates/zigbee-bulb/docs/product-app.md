The application of the Outglow bulb: the lamp (`A`, a
[`Light`](zigbee_light::Light): the [`LightApp`](zigbee_light::LightApp) or
an application around it) and the product's own clusters beside it (see the
crate's page).

`ProductApp` serves the standard objects of endpoints 2 to 10 (among them
the BLE settings) and the BLE counters of Diagnostics, and passes
every other [`Application`] call on to `A`, endpoint 1 and its input
clusters among them: the product adds no cluster to it. Before a write of its own
attributes it settles the lamp's On/Off counts
([`LightApp::settle_counts`](zigbee_light::LightApp::settle_counts)), as
the lamp does before each of its own. On a Reset to Factory Defaults
(Basic, ZCL8 3.2.2.3.1) it sets BLE back to on with the default window and
stores that, then lets `A` reset; on a factory reset of the node it forgets
the settings in RAM (the core erases the records).
