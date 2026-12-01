What the stack needs next, for a device that sleeps between steps
([`Stack::idle`](crate::Stack::idle)).

- `Busy`: a step now would do work: [`wants_poll`](crate::Stack::wants_poll)
  is true, the last step stopped before the HAL's queue of received
  frames was empty, or the next deadline has come (a timer a step set for
  now, such as the report of a value the application changed in it).
- `Until(at)`: nothing until the clock reads `at`, later than now, the
  [`next_deadline`](crate::Stack::next_deadline): the soonest of the core's
  timers and of [`Application::next_deadline`](crate::stack::Application::next_deadline),
  never more than [`MAX_SLEEP_MS`](crate::stack::MAX_SLEEP_MS) away.
- `Forever`: nothing at any time: the device is on no network, is not
  looking for one, and neither the core nor the application has a timer.
  It waits for an input (a button that starts the joining, through
  [`Cx::commission`](crate::stack::Cx::commission)). A device on a network
  always has a deadline.
