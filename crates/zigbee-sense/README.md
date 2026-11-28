The motion sensing of the Outglow bulb on the Zigbee stack: the bulbs of one
network see a person between them in the RSSI of the frames they hear from
each other (the detector is the crate `sense`; the method is the lab's
`docs/rf-sensing.md`).

The stack (`zigbee`) knows nothing of it. This crate is an
[`Application`](zigbee::stack::Application) that wraps the lamp
([`Sensing<LightApp>`](Sensing)): it passes everything on to the lamp but

- the Occupancy Sensing cluster (0x0406, ZCL 8 clause 4.8) and the
  manufacturer cluster 0xFC5E (manufacturer code of the node) on endpoint 1,
  which it adds to the endpoint's input clusters and serves itself;
- the frames before the MAC
  ([`raw_frame`](zigbee::stack::Application::raw_frame)): it takes the
  probes of the other bulbs, broadcast on the PAN 0x5E55 outside the norm,
  and measures the other frames of its network, which it leaves to the
  stack;
- its own probes, five a second while it senses, sent with
  [`Cx::transmit_raw`](zigbee::stack::Cx::transmit_raw) when the receive
  queue was empty;
- the light the lamp shows ([`Light::shown`](zigbee_light::Light::shown)):
  a change blanks the detector for a moment;
- its NV record 19 ([`RECORD`]), the format of the firmware before the
  sensing left the stack: version 3, the sensitivity, the rate, the delay,
  self-tuning, automatic calibration and each line's sensitivity and
  anchor; version 2 is still read.

Sensing is for a mains-powered router only: it needs the receiver on.

Off out of the box (rate 0): the bulb then sends no probe and takes no
frame, and the air is as without the crate. The tests run the bulb on the
simulated network of `crates/zigbee-sim` with the lamp's model of
`crates/zigbee-light/tests/sim.rs`, and the channel model of the `sense`
crate's tests.
