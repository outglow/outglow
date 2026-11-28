The lamp: the [`Application`] of the Outglow bulbs.

`LightApp` is the application the stack was written with. A device builds
it with [`LightApp::new`], or lets [`NewLightStack::new`] and
[`NewLightStack::new_in`] build it together with the stack, from the
lamp fields of the [`Identity`] (`color_temperature`, `ct_min`, `ct_max`,
`color`, `ble`, and its `manufacturer_code`). [`LightStack<H>`](LightStack) is a name for
`Stack<H, LightApp>`.

It serves, through the [`Application`] trait like any other application:

- **endpoint 1**, a Dimmable Light, a Color Temperature Light
  (`color_temperature`) or an Extended Color Light (`color`), with Basic,
  Identify (served by the core; the lamp blinks on its events), Groups, Scenes, On/Off, Level Control, Color Control (with
  `color_temperature`), Diagnostics (served by the core), the touchlink
  commissioning cluster, the product's BLE settings cluster 0xFC5F (with
  `ble`); OTA Upgrade as its output cluster
  ([`LightApp::clusters`] lists the input clusters; the motion sensing of
  the crate `zigbee-sense` adds its two after them);
- **endpoints 2 to 8**, one Analog Input, Analog Output or Binary Output
  cluster each, showing values of the router from [`Cx`]: relayed frames
  lost, MAC retries, the BLE share of radio time, neighbours, children,
  whether end devices may join (writable), and the BLE window after
  power-on (writable).

What it adds on top of the trait are the methods of [`LightStackExt`] on
its stack: [`poll`](LightStackExt::poll) (a step, then the oldest queued
lamp command), [`set_light`](LightStackExt::set_light),
[`light_settings`](LightStackExt::light_settings),
[`set_level_options`](LightStackExt::set_level_options),
[`set_color_options`](LightStackExt::set_color_options) and the BLE
accessors. The commands and the state are types of the `bulb-core` crate.
The page of this crate shows the main loop of a lamp.
