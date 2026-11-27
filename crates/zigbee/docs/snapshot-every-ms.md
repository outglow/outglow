How often the stack stores a snapshot of its diagnostics counters in NV (the
record `Diagnostics`) for a device of this role, or `None` when it does not
store one by the clock.

- A router and an end device with its receiver on: every hour, the first
  half an hour after the start, as before.
- A sleepy end device: `None`. A device on a battery writes its flash only
  when something changes that it could not make again, so its snapshot goes
  with a write that happens anyway: with every new bound of the frame
  counters ([`counter_step`], the two records in one
  [`nv_store_pair`](crate::hal::Nv::nv_store_pair)), and before a reset the
  stack plans (the activation of an OTA image), besides the writes every
  role makes (at a start that was not a power-on, when the device leaves its
  network, when a client clears the counters). The counters lost to a power
  cut are those since the last of them; the RAM copy of
  [`Retain`](crate::hal::Retain), which a warm reset keeps, is as before.
