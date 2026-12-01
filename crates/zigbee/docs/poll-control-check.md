The status of a write of `value` to attribute `id`, for the application's
[`check`](crate::stack::Application::check): `INVALID_VALUE` for a
Check-inInterval or FastPollTimeout that is not
[`valid`](Intervals::valid) with the other settings (3.16.4.1.1 and
3.16.4.1.4 say should, and name INVALID_VALUE for the latter), `READ_ONLY`
for any other attribute, `SUCCESS` otherwise.
