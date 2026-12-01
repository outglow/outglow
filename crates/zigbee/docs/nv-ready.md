Whether the supply allows a flash write or erase now.

The stack asks before every write it makes, and the HAL before its own
erases (see [`nv_housekeep`](Nv::nv_housekeep)). `false` makes the stack
keep the write for later: a record that changes on an event (`Network`,
`Tables`, `Reports`, `Diagnostics`) waits, without asking for an earlier
wake ([`Stack::wants_poll`](crate::stack::Stack::wants_poll) leaves it out),
and is stored at a later step once the gate opens; a new bound of the frame
counters cannot wait, so the stack stops sending secured frames until it is
stored ([`Core::counters_held`](crate::stack::Core::counters_held)); a
record of the application is not stored and
[`Cx::nv_store`](crate::stack::Cx::nv_store) says so.

The default, for a device on mains, is `true`, and the stack asks only a
HAL whose [`NV_GATED`](Nv::NV_GATED) is `true`. A battery device compares
its supply with what its flash needs (on the TLSR8258 the vendor writes
nothing below 2.0 V and resumes above 2.2 V), measured where it can be:
the threshold is the board's. The method may take time (an ADC reading);
the stack calls it only when it has something to write.
