The server on endpoint `ep` with the defaults of Table 3-132 and the
device's `limits`, not started ([`start`](PollControl::start) takes it into
the core). Panics, an error of the build in a `const`, when the defaults do
not hold under the limits (a Check-inIntervalMin above 1 h, a
LongPollIntervalMin above 5 s, a FastPollTimeoutMax below 10 s): such a
device gives its own with [`with_intervals`](PollControl::with_intervals).
