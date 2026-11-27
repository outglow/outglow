The device's own bounds on its Poll Control attributes, in quarter seconds,
which keep a client's settings from draining the battery (ZCL8 3.16.4.2:
the device may define its own boundaries): the smallest Check-inInterval
other than 0 (Check-inIntervalMin, 3.16.4.1.5), the smallest
LongPollInterval (LongPollIntervalMin, 3.16.4.1.6) and the largest
FastPollTimeout, and fast poll timeout of a Check-in Response
(FastPollTimeoutMax, 3.16.4.1.7). They are constants of the application,
readable as those three attributes and never written.

The table's own range applies besides: a long poll interval of at least
[`LONG_POLL_LOWEST_QS`](LONG_POLL_LOWEST_QS) (1 s) and intervals of at most
[`MAX_QS`](MAX_QS).
