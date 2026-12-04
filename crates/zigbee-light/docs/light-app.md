The lamp: the [`Application`] of a Zigbee light, and nothing else.

`LightApp` is the application the stack was written with. A device builds
it with [`LightApp::new`], or lets [`NewLightStack::new`] and
[`NewLightStack::new_in`] build it together with the stack, from the
lamp fields of the [`Identity`] (`color_temperature`, `ct_min`, `ct_max`,
`color`). [`LightStack<H>`](LightStack) is a name for `Stack<H, LightApp>`.

It serves, through the [`Application`] trait like any other application,
**endpoint 1**: a Dimmable Light, a Color Temperature Light
(`color_temperature`) or an Extended Color Light (`color`), with Basic,
Identify (served by the core; the lamp blinks on its events), Groups,
Scenes, On/Off, Level Control, Color Control (with `color_temperature`),
Diagnostics (served by the core) and the touchlink commissioning cluster;
OTA Upgrade as its output cluster ([`LightApp::clusters`] lists the input
clusters). A product adds its own around it: the motion sensing of the
crate `zigbee-sense` its two clusters after the lamp's, the Outglow bulb of
`zigbee-bulb` its standard objects on endpoints 2 to 10 (the BLE settings
among them) and the BLE counters of Diagnostics.

What it adds on top of the trait are the methods of [`LightStackExt`] on
its stack: [`poll`](LightStackExt::poll) (a step, then the oldest queued
lamp command), [`set_light`](LightStackExt::set_light),
[`light_settings`](LightStackExt::light_settings),
[`set_level_options`](LightStackExt::set_level_options) and
[`set_color_options`](LightStackExt::set_color_options). The commands and
the state are types of the `bulb-core` crate. The page of this crate shows
the main loop of a lamp.
