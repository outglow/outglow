Writes a value [`check`](PollControl::check) took. A write of
Check-inInterval restarts its timer, so the next check-in comes one new
interval after the write (3.16.6.3, should), or none for 0. The
application stores the [`record`](PollControl::record) after it if it
keeps one.
