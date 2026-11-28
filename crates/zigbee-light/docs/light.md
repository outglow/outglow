An application that is the lamp or holds it: what the lamp's methods on its
[`Stack`] ([`LightStackExt`]: [`poll`](LightStackExt::poll),
[`set_light`](LightStackExt::set_light),
[`light_settings`](LightStackExt::light_settings), the level and colour
options) need of it.

[`LightApp`] is the lamp itself. A product that adds clusters of its own to
the lamp wraps it in an application of its own that implements this trait
by handing out the lamp it holds, and passes every
[`Application`] method it does not serve on to the lamp. The motion sensing
does this (`zigbee_sense::Sensing<LightApp>`), and the Outglow bulb around
it (`zigbee_bulb::ProductApp<Sensing<LightApp>>`).

[`shown`](Light::shown) (nothing by default) is told every state the
device reports with [`set_light`](LightStackExt::set_light), after the lamp took it: the
light the device actually shows, for an application that has to know when
it changes. Motion sensing ignores the RSSI of a moment in which its own
light changed.
