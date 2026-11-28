The lamp's constructors of the stack: [`Stack::with`](zigbee::Stack::with)
and [`Stack::with_in`](zigbee::Stack::with_in) with the [`NodeInfo`](zigbee::stack::NodeInfo)
of the [`Identity`] ([`Identity::node`]) and a [`LightApp`] built from it.
`new` returns the stack by value, for hosts and tests; `new_in` builds it in
the slot it is going to live in, as `with_in` does, for a chip whose call
stack cannot hold the stack as a temporary.
