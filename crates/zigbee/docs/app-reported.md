The present value of the attribute of one of the
[default reports](Application::default_reports), as the first two octets
of [`read`](Application::read) would give it, without a
[`Cx`](crate::stack::Cx); `None` (the default) when the application cannot
tell.

The core asks it only to tell its
[next deadline](crate::stack::Stack::next_deadline): a report of a change
is due once the shortest interval has passed after the last report, and
only if the value has changed. A value of `None` counts as changed, so an
application with default reports and no answer here asks for a step at
every call once their shortest interval has passed; the reports
themselves are still made from `read`. An answer that differs from `read`
makes the deadline wrong. Configured reports are checked once a second
and need no answer here.
