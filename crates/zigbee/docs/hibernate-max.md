The longest record the stack hands to
[`Retain::hibernate`](crate::hal::Retain::hibernate): what of a sleepy end
device must survive a deep sleep that loses the memory of the stack.

The record carries its own version and checksum; the HAL stores it as it is
given, and an empty one means that there is nothing valid to give back. It
holds, and nothing else:

- the outgoing NWK and APS frame counters, so that a wake needs no NV write
  and gives up none of the 1024 counters a start reserves; they must lie
  below the reservation in NV, or the start is a reset's;
- the incoming frame counter of the parent (its short and extended address,
  LQI, counter and key sequence number) and of the Trust Center's APS
  frames, so that a frame of the parent replayed after the wake is refused
  as it would be by a stack that kept its memory;
- the MAC, NWK, APS, ZDO and ZCL sequence numbers, so that the parent does
  not take the first frames after a wake for duplicates;
- the step, tries and time of the exchange of the Trust Center link key and
  a pending Device_annce, so that a wake neither restarts nor forgets them;
- `nwkParentInformation` and the end-device timeout the parent agreed to,
  which are in no NV record either (`ED-05`), so that the frames after a
  wake are marked as before it, and of the keep-alive the time of the next
  one, the end of the local timeout, whether it ran out and the parent link
  failures in a row (`ED-06`), so that a wake neither sends a keep-alive
  early nor forgets one, nor takes a parent that may have forgotten it for
  one that keeps it; the 500 ms wait for an End Device Timeout Response is
  not kept, so a response that comes after such a wake is not taken;
- with the `sleepy` feature, the time of the last poll of the parent
  (`ED-08`), from which the next one is counted, so that a device woken
  more often than it polls still polls at its rate instead of putting the
  poll off at each wake; the receive window after a poll and the count of
  frames promised and not delivered are not kept (the device never sleeps
  deep while a window is open), and without the feature the field is 0;
- of an end device rejoining after a cold start (`SEC-04`), when the next
  session starts or the wait for a Rejoin Response ends, the wait before
  the session after it, whether this session scanned already and the parent
  asked and its depth, so that a deep sleep between or inside the sessions
  neither starts the rejoin over nor takes the device for one that is up;
- the times that run through a sleep: the start of the up-time (of the
  stack and of the diagnostics), the last frame heard, the next OTA query,
  the reporting tick, the next diagnostics snapshot, and the last value and
  time of every report, so that a periodic report is neither repeated nor
  delayed by a wake, with whether a change announced through
  [`Cx::changed`](crate::stack::Cx::changed) waits to be looked at and the
  bindings a report is still held for (`ZCL-02`), so that a change
  announced before a sleep is reported after it. These are times of
  [`Clock::now_ms`](crate::hal::Clock::now_ms), which therefore has to go on
  counting through such a sleep.

The rest starts empty after such a wake, as after a reset: the routing and
broadcast tables, the route discoveries and the frames held for children (a
sleepy end device routes nothing and has no children), the APS duplicates
and fragments (a transaction does not outlive a sleep the device chose
while idle), the address map and the neighbours other than the parent
(learnt again from the frames heard), and the diagnostics counters other
than what [`Retain::retained`](crate::hal::Retain::retained) or NV give back.
What is in NV (the network, the tables, the reports, the children, the
proxies) is read from it again.
