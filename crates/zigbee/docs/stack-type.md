The Zigbee stack of one device.

A `Stack<H, A>` is the network half, [`Core`], together with the device's
application `A`, a type that implements [`Application`] (the lamp of the
crate `zigbee-light`, `zigbee_light::LightApp`, is one). It dereferences to [`Core`], so the network methods — [`Core::state`],
[`Core::leave`], the diagnostics — are called on the stack directly, and the
HAL is reachable as `stack.hal`.

The methods defined on every `Stack` are the constructors [`Stack::with`]
and [`Stack::with_in`],
the main loop [`Stack::step`] with [`Stack::next_deadline`] and
[`Stack::wants_poll`], which tell when it next needs a call, and
[`Stack::app`] and [`Stack::app_mut`], which reach the application, and
[`Stack::with_cx`], which reaches it with the view of the stack its methods
get. The crate `zigbee-light` adds the lamp's through traits of its own: the
constructors `NewLightStack::new` and `new_in`, and `LightStackExt` with
`poll`, `set_light` and the settings accessors. The documentation of the
[`stack`](self) module describes how to construct and drive it and has a
complete example; the page of [`Application`] has one of an application.
