The network half of the stack: everything that does not know what the device is.

`Core` holds the HAL, the network parameters and keys, the neighbour,
routing, child, group and binding tables, the Green Power proxy, the OTA
client and the diagnostics. It is not constructed on its own: a [`Stack`]
contains one and dereferences to it, so every method here is called as a
method of the stack.

Two fields are public:

- `hal` — the HAL the stack was constructed with. The device may use it
  between calls of `step` or `poll` (to read its own clock, to reach its driver).
- `stats` — a few running totals, [`Stats`].

The public methods fall into three groups: where the stack is in the network
([`Core::state`], [`Core::is_joined`], [`Core::short_address`],
[`Core::pan_id`], [`Core::channel`], [`Core::role`]), leaving
([`Core::leave`]), and diagnostics ([`Core::uptime_s`],
[`Core::mac_counters`], [`Core::event`] and the others listed in the
documentation of the [`stack`](self) module).
