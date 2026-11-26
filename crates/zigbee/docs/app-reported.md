The present value of an attribute of the three fixed report slots (On/Off
0x0006/0x0000, Level Control 0x0008/0x0000, Color Control 0x0300/0x0007
on endpoint 1), as the first two octets of [`read`](Application::read)
would give it, without a [`Cx`](crate::stack::Cx); `None` (the default)
when the application cannot tell.

The core asks it only to tell its
[next deadline](crate::stack::Stack::next_deadline): a report of a change
is due once the shortest interval has passed after the last report, and
only if the value has changed. A value of `None` counts as changed, so an
application on endpoint 1 with one of these clusters and no answer here
asks for a step at every call once the shortest interval has passed; the
reports themselves are still made from `read`. An answer that differs from
`read` makes the deadline wrong.
