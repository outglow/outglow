How deep the loop sleeps for a device of `role` that is `idle` at `now`:
[`Depth::Deep`](crate::hal::Depth::Deep) for a sleep without a timer or one
of at least [`deep_sleep_from_ms`] of the role,
[`Depth::Light`](crate::hal::Depth::Light) for a shorter one and always for
a role that never sleeps deep.

Before a deep sleep the loop hands the record of what must survive a sleep
that loses memory to [`Retain::hibernate`](crate::hal::Retain::hibernate);
what a platform may do in a deep sleep is in [`Sleep`](crate::hal::Sleep).
