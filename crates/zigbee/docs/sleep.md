The platform's sleep, for the loop of a battery device
([`run`](crate::stack::run), [`run_once`](crate::stack::run_once)).

`sleep(until, depth)` stops the chip until the clock of [`Clock::now_ms`]
reads `until` or later, or until one of the platform's wake sources fires,
whichever comes first, and says why it returned ([`Wake`]). `until` of
`None` is a sleep without a timer: only an input ends it. It returns at once,
with [`Wake::Timer`], when `until` has already come, and with the pending
reason when an input came or (with the receiver on) a frame was received
while the device was awake. It may return early with [`Wake::Other`].

What the stack relies on:

- **The clock runs through it.** After `sleep` returns, `now_ms` has moved
  on by the time slept, as [`Clock`] requires; a wake by `Timer` reads at
  least `until`.
- **The stack's memory is as it was, or the platform starts again.**
  `sleep` returns into the loop with the [`Stack`](crate::Stack) unchanged.
  A [`Depth::Deep`] sleep may instead restart the processor, and then
  `sleep` never returns:
  - with the memory of the stack kept (the TLSR8258's deep sleep with
    retention), the firmware starts, finds the stack where it left it and,
    without constructing it again, calls [`Stack::woke`](crate::Stack::woke)
    with the reason and goes on with the loop: the radio is set again, and
    nothing is stored or announced;
  - with it lost, the firmware constructs the stack again, the platform
    giving [`ResetCause::Wake`] and the record the loop handed to
    [`Retain::hibernate`] just before the sleep; the stack goes on from it
    quietly (see [`ResetCause`]).

  The TLSR8258's driver is not in this crate: `crates/bulb-tc32`
  (`src/sleep.rs`, `boot/start.S`) sleeps deep with 32 KB of retention, so
  its start-up code tells that wake from any other start, leaves the
  retained memory alone and resumes the stack; it reports
  [`ResetCause::Wake`] after a deep sleep that kept nothing.
- **The watchdog is the platform's.** `sleep` feeds it before the chip
  sleeps and when it wakes, and keeps a sleep longer than the watchdog's
  period from resetting the chip (by stopping the watchdog in sleep or by
  waking to feed it, returning `Other` or sleeping on).
- **The receiver.** The loop switches it off before the sleep of a sleepy
  end device on a network (or off one and not joining), but, without the
  `sleepy` feature, while it exchanges the Trust Center link key, and on
  again after it, through
  [`SleepyRadio`](crate::hal::SleepyRadio), setting its channel and filter
  again too, as a deep sleep may lose them; `sleep` itself leaves it as it
  finds it. With the feature, on a network, the polling of the parent
  switches it instead: on for a poll and the window after it, off between
  (`ED-08`), and a sleep inside a window keeps it on.

`Sleep` is not a part of [`Hal`]: only the loop needs it. The firmware of
the TLSR8258 implements it for its sensor image; the bulb, a router that
never sleeps, keeps its own loop and does not use it.
