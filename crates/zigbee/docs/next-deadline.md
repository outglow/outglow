When the stack next needs a call of [`step`](Stack::step) (for the lamp,
`zigbee_light::LightStackExt::poll`) with nothing received, as a reading of the HAL's
millisecond clock. It is never more than
[`MAX_SLEEP_MS`](crate::stack::MAX_SLEEP_MS) (2³⁰ ms, 12.4 days) away, also when no timer is
waiting, so that the stack sees every half of the range of the `u32` clock
and no deadline is read on the wrong side of the wrap. A platform whose own
counter wraps sooner (the TLSR8258's system timer after 268 s) must wake
itself before that, whatever this says.

`now` is the clock reading the device has; the answer is never earlier
than `now`, so a deadline that has passed comes back as `now`. It is the
soonest of the timers of the core that run in the stack's present
[`State`](crate::stack::State) (joining, or on a network: link status,
retries, reports, OTA, diagnostics, the black box row, the children of a
parent and the rest) and of
[`Application::next_deadline`](crate::stack::Application::next_deadline).

A call before the deadline, with no frame received and
[`wants_poll`](Stack::wants_poll) false, changes nothing: no frame goes out,
no record is written, the state is the same. A device that sleeps between
calls may therefore wake only for a received frame, for `wants_poll` and
for this deadline. The answer moves only through a call that does work or
a change the device makes (a frame received, `zigbee_light::LightStackExt::set_light`,
[`app_mut`](Stack::app_mut)); ask again after each.

An application may ask for every call: the motion sensing of
`zigbee-sense`, while it senses, makes the deadline always `now`.
