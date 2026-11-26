The Zigbee stack of one device.

A `Stack` is the network half, [`Core`], together with the application built
into the crate today (a lamp). It dereferences to [`Core`], so the network
methods — [`Core::state`], [`Core::leave`], the diagnostics — are called on
the stack directly, and the HAL is reachable as `stack.hal`.

The methods defined on `Stack` itself are the constructors, [`Stack::poll`],
and the interface of the built-in lamp application ([`Stack::set_light`] and
the settings accessors). The documentation of the [`stack`](self) module
describes how to construct and drive it and has a complete example.

The lamp-specific methods will go when the generic application interface
lands; that work is in progress.
