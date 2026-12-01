Why the processor runs the firmware from its start, as
[`Platform::reset_cause`](crate::hal::Platform::reset_cause) tells it once per
construction of the stack.

- `PowerOn`: a cold start, the first one or after a loss of power. Nothing
  retained is read.
- `Watchdog`, `Software`: a reset with the power kept. The retained
  diagnostics ([`Retain::retained`](crate::hal::Retain::retained)) are taken
  back, the start is counted and logged, and the counters go to NV.
- `Wake`: the processor restarted out of a deep sleep that lost the memory
  of the stack. The stack takes the record of
  [`Retain::hibernated`](crate::hal::Retain::hibernated) back, if it is valid,
  and starts quietly from it: no NV write, no frame counter given up, no
  start counted or logged, no Device_annce and no new exchange of the Trust
  Center link key. With no valid record the start is that of a reset.

A deep sleep that keeps the memory of the stack is no start at all: the
firmware goes on with the stack it has and calls
[`Stack::woke`](crate::Stack::woke) (see [`Sleep`](crate::hal::Sleep)).
