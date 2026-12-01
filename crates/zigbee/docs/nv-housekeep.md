The long work of the storage, done now if it is due and the supply allows
it ([`nv_ready`](Nv::nv_ready)).

The sleep loop ([`run_once`](crate::stack::run_once)) calls it just before
every deep sleep, after the receive window of the last poll has closed and
before the hibernation record is handed over: the moment of an awake period
in which nothing waits for the radio. A log on flash compacts there, erasing
a sector (on the TLSR8258's flash 150 ms typical and 500 ms at most, with
the interrupts off) when its active sector is three quarters full, so that
the writes of the next awake periods fit without one
([`nv_fits`](Nv::nv_fits)). The default does nothing; a HAL that never
refuses room does its work inside `nv_store`.
