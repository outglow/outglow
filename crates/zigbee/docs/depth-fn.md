How deep the loop sleeps for a device of `role` that is `idle` at `now`:
[`Depth::Deep`](crate::hal::Depth::Deep) for a sleep without a timer or one
of at least [`deep_sleep_from_ms`] of the role,
[`Depth::Light`](crate::hal::Depth::Light) for a shorter one and always for
a role that never sleeps deep.

Whether the stack holds state that only RAM keeps and a deep sleep would
lose is the second half of the choice; it waits for the resumption from
retained memory of `PWR-07`, and until then [`Sleep`](crate::hal::Sleep)
says what a platform does with a deep sleep.
