The lamp (or any application `A`) with motion sensing on endpoint 1.

Every [`Application`](zigbee::stack::Application) method is passed on to
`A` but for the two clusters of the sensing on endpoint 1, which `A` must
not have, and a few hooks the sensing also needs:

- **Endpoint 1** lists the input clusters given to [`Sensing::new`]
  instead of those of `A`.
- **Attributes** of 0x0406 and 0xFC5E on endpoint 1 are this type's:
  listed, read, checked and written here. Occupancy (0x0406/0x0000) is
  the one reportable attribute, without a manufacturer code. A cluster
  command to either is answered by `A` (the lamp says `UNSUP_COMMAND`).
- **Manufacturer frames** with the node's code for 0xFC5E on endpoint 1
  are taken ([`manufacturer`](zigbee::stack::Application::manufacturer)).
- **Reset to Factory Defaults** (Basic, served by the core, which calls
  [`reset_to_defaults`](zigbee::stack::Application::reset_to_defaults)):
  after `A`, the room is reported empty if it was occupied, the sensing
  goes back to its defaults and its record is stored.
- **Leaving the network**
  ([`factory_reset`](zigbee::stack::Application::factory_reset)): after
  `A`, the defaults, not stored.
- **A start** ([`restore`](zigbee::stack::Application::restore)): the
  record is read before `A` restores its own, and the extra PAN of the
  probes is set (or taken away) in the receive filter.
- **Each step** ([`tick`](zigbee::stack::Application::tick)): after `A`,
  the detector's timers, the reports and the probes, while the sensing is
  on.
- **The deadline**: while the sensing is on and the node on its network,
  every poll ([`next_deadline`](zigbee::stack::Application::next_deadline)
  is now); otherwise `A`'s.

With `A: Light` it is [`Light`](zigbee::stack::Light) itself, so the lamp's
methods of `Stack` work on `Stack<H, Sensing<LightApp>>` as on the lamp.
