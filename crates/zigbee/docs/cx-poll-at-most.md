Bounds the polling of the parent of a sleepy end device: with `Some(ms)`
neither the long nor the short period is longer than `ms`, with `None` the
periods of the [`PollRate`] apply again. Does nothing without the feature
`sleepy`. The bound is not stored: an application that needs it after a
restart sets it again in `restore`.

The IAS Zone server polls at least every 7 s until it is enrolled
(ZCL8 8.2.2.1.3).
