The earliest of the times `at`, seen from `now` on the wrapping millisecond
clock: a time already past is `now` itself. `None` when `at` is empty. The
deadlines of an application ([`Application::next_deadline`](crate::stack::Application::next_deadline))
are combined with it, as the stack combines its own.
