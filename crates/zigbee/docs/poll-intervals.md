The four settings of Poll Control, in quarter seconds: Check-inInterval,
LongPollInterval, ShortPollInterval and FastPollTimeout (ZCL8 3.16.4.1).
[`DEFAULT`](Intervals::DEFAULT) is Table 3-132's: 1 h, 5 s, 0.5 s and
10 s. [`rate`](Intervals::rate) is the long and the short interval as the
core's [`PollRate`](crate::stack::PollRate), the default of which they
match.
