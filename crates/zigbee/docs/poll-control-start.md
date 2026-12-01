Takes the settings into the core and starts counting: sets the
[`PollRate`](crate::stack::PollRate) of the long and the short interval
([`Cx::set_poll`](crate::stack::Cx::set_poll)), schedules the next check-in
one Check-inInterval from now, looks at the bindings and forgets any fast
polling (releasing the holder). The application calls it in its
[`restore`](crate::stack::Application::restore), after it took its record
back, so that after a restart, a new battery for example, the check-in is
counted from the start (the time of a check-in is not kept).
