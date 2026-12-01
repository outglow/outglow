Builds the stack of any application in place, in the `Option` it is going
to live in, and returns a reference to it there.

The in-place counterpart of [`Stack::with`], for a device whose call stack
cannot hold the stack as a temporary (about 15 kB, see the
[`stack`](crate::stack) module): `slot` is normally a field of a `static`.
The HAL, the [`NodeInfo`] and the closure that makes the application are those
of [`Stack::with`], and so is everything after construction: the persistent
records are read, [`Application::tables_bytes_loaded`] and
[`Application::restore`] are called and a stored network is resumed.

If `slot` already holds a stack, it is kept as it is, the HAL and the
closure are dropped unused, and only the persistent records are read again
and the network resumed again, with the costs of a construction (one NV
write, the stored frame counters moved forward by 1024).

The crate `zigbee-light`'s `NewLightStack::new_in` is this for the lamp.
