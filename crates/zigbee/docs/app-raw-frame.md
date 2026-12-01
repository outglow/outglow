A received MPDU before the MAC looks at it: `true` takes the frame, which the
core then never sees. `false` by default.

The core calls it in every step for every frame
[`Radio::receive`](crate::hal::Radio::receive) returned, joined or not,
with its octets as the HAL gave them and its RSSI, before it counts the frame
or parses its MAC header. A frame the application keeps (returns `false`
for) goes on to the MAC as if the hook were not there; it may look at it and
still leave it to the core. Nothing of the core has changed between the
receive and the call, so [`Cx`] shows the node as it was when the frame
came.

It is called on the hot path of a router, once per frame. The default
returns a constant, so for an application without the hook the call and
the check compile to nothing.

The motion sensing of the Outglow bulb (the crate `zigbee-sense`) takes
its probes, broadcast under another PAN identifier
([`Cx::extra_pan`]), and measures the RSSI of the other frames of the
bulbs of its network, which it leaves to the core. It sends its own probes
with [`Cx::transmit_raw`] when [`Cx::rx_drained`] says the receive queue
was empty.
