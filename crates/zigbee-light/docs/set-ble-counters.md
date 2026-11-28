Hands the lamp the counters of the device's BLE stack, as running totals
since the start ([`BleCounters`](crate::BleCounters)). The Outglow bulb calls it from its main
loop whenever BLE runs.

The lamp adds what `lends` and `ms` grew by since the previous call to the
core's application counters ([`DiagCounter`](zigbee::stack::DiagCounter)), keeps the rest for its
Diagnostics attributes, and writes a change of `connections`,
`links_lost` or `disconnects` to the event log ([`Cx::event`](zigbee::stack::Cx::event)): a lost
link as [`ble_ev::LOST`], otherwise a disconnection as
[`ble_ev::DISCONNECT`], and a connection as [`ble_ev::CONNECT`].
