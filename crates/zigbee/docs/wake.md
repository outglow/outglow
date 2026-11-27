Why [`Sleep::sleep`] returned, as the platform tells it.

- `Timer`: the time it was given came (or had already come when it was
  called).
- `Input(n)`: a source of the board's own, numbered by the board: a button,
  the interrupt line of a sensor. The number means nothing to the stack; it
  is handed to [`Application::woke`](crate::stack::Application::woke). An
  input that came while the device was awake is reported by the next
  `sleep`, which returns at once with it, so the application sees every
  input the same way.
- `Radio`: a frame was received. Only a device whose receiver stays on while
  it sleeps (a router, an end device with `rx_on_when_idle`) can be woken so;
  a sleepy end device has its receiver off.
- `Other`: anything else the platform wakes for (a reset of the watchdog's
  window, a source it does not name). The stack treats it as a wake without a
  reason.

Which sources a chip has and how they are armed is the platform's: the
TLSR8258 wakes from suspend and deep sleep by its 32 kHz timer, by pads of a
chosen level and by its low-power comparator; its driver in
`crates/bulb-tc32` maps the 32 kHz timer to `Timer`, a pad to `Input(n)`
with `n` the pad's place in the board's list, and anything else to
`Other`; the release of a pad that was reported wakes the chip but ends no
light sleep (and is `Other` after a deep one).
