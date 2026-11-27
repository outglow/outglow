How deep to sleep, as the loop asks for it ([`depth`](crate::stack::depth)).

- `Light`: a sleep the device leaves quickly and with everything as it was,
  for a short wait (the TLSR8258's suspend: about 100 µs back to work, the
  SRAM and almost all registers kept).
- `Deep`: the platform's lowest-current sleep in which the stack survives,
  for a long one or for none at all (the TLSR8258's deep sleep with its
  32 kB of retention SRAM; see [`Sleep`] for what surviving means).

It is a request: a platform that has only one sleep uses it for both.
