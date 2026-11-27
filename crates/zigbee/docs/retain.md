Memory that outlives the processor's run: two areas, each with its own
methods. See the section `Retain` of [the porting guide](crate::hal).

- The diagnostics, [`retain`](Retain::retain) and
  [`retained`](Retain::retained): the counters and the event log of the
  stack, kept over a reset that is not a power cut.
- The hibernation, [`hibernate`](Retain::hibernate) and
  [`hibernated`](Retain::hibernated): what the stack needs to go on after a
  deep sleep that loses its memory ([`ResetCause::Wake`]), at most
  [`HIBERNATE_MAX`](crate::stack::HIBERNATE_MAX) octets. A HAL whose deep
  sleep keeps the whole stack, or that never sleeps, keeps the defaults:
  nothing is kept and nothing comes back.
