The cold starts a device is expected to make in its life, for which
[`counter_step`] is checked when the crate is built.

Every start that is not a wake from a sleep jumps the outgoing NWK and APS
frame counters to the bound stored in NV and reserves one more step
([`counter_step`]), so the values a start skips are lost for good. A const
assertion holds `counter_step(role) × LIFETIME_COLD_STARTS` within 2^31 for
every role, half of the counter's range, so that a device restarted 500 000
times (27 starts a day for 50 years: power cuts, battery changes, watchdog
resets) has not used up its counters through the starts alone.
