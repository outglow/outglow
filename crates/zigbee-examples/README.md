# zigbee-examples

Devices other than the Outglow lamp, written on the core of the Zigbee stack
(`zigbee`) alone: no `zigbee-light`, no `bulb-core`. They are the proof that
the [`Application`](zigbee::stack::Application) trait and
[`Cx`](zigbee::stack::Cx) are enough for a device the core was not written
for. Not published.

- [`Plug`]: a mains-powered smart plug (Home Automation device 0x0051,
  Smart Plug) on endpoint 1 with Basic, Identify, Groups, On/Off (ZCL8 3.8:
  Off, On, Toggle, StartUpOnOff kept in NV) and Electrical Measurement
  (ZCL8 4.9: MeasurementType, RMSVoltage, RMSCurrent, ActivePower and their
  multipliers and divisors), with default reports of OnOff and ActivePower,
  and the OTA Upgrade client of the core as its output cluster. Identify,
  reporting, bindings and OTA are the core's; the relay and the meter are the
  device's, which reads [`Plug::relay`] after each step and hands its
  readings to [`Plug::measured`].
- [`thermometer::ClimateSensor`] (feature `thermometer`): a battery
  temperature and humidity sensor, a sleepy end device with Basic (battery
  powered), Identify, Power Configuration, Poll Control and the Temperature
  Measurement and Relative Humidity of `zigbee-sensors` on one endpoint,
  measuring every [`MEASURE_MS`](thermometer::MEASURE_MS) what its board
  hands it.
- [`switch::Switch`] (feature `switch`): a battery one-button dimmer switch,
  a sleepy end device with Basic, Identify and Power Configuration as a server
  and On/Off and Level Control as a client, woken only by its button and by
  the stack: a press toggles the bound lamps, a hold moves their level, the
  release stops it.

The tests (`tests/`) run the plug as a router on the simulator of the stack
(`zigbee-sim`): joining and the descriptors, On/Off and the reports of a
change, bindings, an OTA download, the factory resets and a restart from NV;
and the battery devices under a lamp of `zigbee-light` as their parent,
through their own sleep loop (`zigbee_sim::sleeper::Sleeper`), pinning the
wakes, the receiver time and the frames of each scenario (`climate.rs`,
`switch.rs`), with `cargo test -p zigbee-examples --all-features`: the
workspace's run keeps the stack to the bulb's features.
