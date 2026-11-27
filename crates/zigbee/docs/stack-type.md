The Zigbee stack of one device.

A `Stack<H, A>` is the network half, [`Core`], together with the device's
application `A`, a type that implements [`Application`]; without a second
parameter it is the lamp, [`LightApp`] ([`LightStack<H>`](LightStack)). It
dereferences to [`Core`], so the network methods — [`Core::state`],
[`Core::leave`], the diagnostics — are called on the stack directly, and the
HAL is reachable as `stack.hal`.

The methods defined on every `Stack` are the constructors [`Stack::with`]
and [`Stack::with_in`],
the main loop [`Stack::step`] with [`Stack::next_deadline`] and
[`Stack::wants_poll`], which tell when it next needs a call, and
[`Stack::app`] and [`Stack::app_mut`], which reach the application. `Stack<H, LightApp>` adds the lamp's:
the constructors [`Stack::new`] and [`Stack::new_in`], [`Stack::poll`],
[`Stack::set_light`] and the settings accessors. The documentation of the
[`stack`](self) module describes how to construct and drive it and has a
complete example of the lamp; the page of [`Application`] has one of
another application.
