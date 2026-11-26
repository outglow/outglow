Counters the HAL keeps and the stack publishes, returned by [`Platform::counters`].

Each field is a running total since the device started, unless noted. The
stack takes the difference to the previous reading and adds it to its own
diagnostics counters, so the totals may wrap. A HAL fills in what it has and
leaves the rest 0 (`HalCounters::default()`).

| Field | Meaning |
|---|---|
| `cca_busy` | clear channel assessments that found the channel busy |
| `rx_queue_full` | received frames dropped because the receive queue was full |
| `rx_queue_peak` | the most frames that ever waited in the receive queue (a high-water mark, not a total) |
| `flash_erases` | flash sector erases |
| `flash_stores` | persistent writes the device made outside the stack's records (the stack counts its own); the two are added in the diagnostics counter of persistent writes |
| `flash_busy_max_us` | the longest the flash kept the device busy, in µs (a maximum) |
| `loop_max_us` | the longest turn of the main loop, in µs (a maximum) |
| `stack_free`, `irq_stack_free` | free space on the call stacks, in octets, as the device measures it |
| `ble_lends`, `ble_ms`, `ble_lend_max_us` | how often, for how long in total and for how long at most the radio was lent to BLE |
| `ble_connections`, `ble_disconnects`, `ble_links_lost`, `ble_events`, `ble_events_skipped` | totals of the BLE link layer; a change in the first three is written to the stack's event log |

The BLE fields describe the Outglow bulb, whose radio is shared with a BLE
stack. They are part of this type because the stack reports them in its
diagnostics; they are due to leave it.
