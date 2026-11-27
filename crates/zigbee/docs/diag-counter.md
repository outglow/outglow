One of the two counters of the application among the core's Diagnostics
counters, for [`Cx::count`](crate::stack::Cx::count).

The core keeps them with its own: in the snapshot it stores in NV and
retains over a restart, cleared with the others by the Diagnostics command
of the node's manufacturer code. They are the manufacturer-specific
attributes 0x5012 (`First`) and 0x5013 (`Second`) of Diagnostics on
endpoint 1, type uint32, and in the counters of
[`diag_counters`](crate::stack::Core::diag_counters).

They are there because the Diagnostics snapshot of the firmware in the
field has these two places (the Outglow bulb counted the radio lent to BLE
in them, and the lamp still does, from
[`BleCounters`](crate::stack::BleCounters)); a record of an older firmware
loads with them as they were.
