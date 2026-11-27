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

These are the radio's and the platform's. Counters of other parts of a
device (the Outglow bulb's BLE stack) are not the HAL's: the application
shows them as attributes of its own
([`BleCounters`](crate::stack::BleCounters) for the lamp) and keeps up to
two among the core's Diagnostics counters
([`DiagCounter`](crate::stack::DiagCounter)).
