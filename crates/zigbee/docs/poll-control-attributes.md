The attributes of the Poll Control server (ZCL8 3.16.4.1, Table 3-132), all
times in quarter seconds:

| Id | Attribute | Type | Access | Value |
|---|---|---|---|---|
| 0x0000 | Check-inInterval | uint32 | read, write | [`Intervals::check_in_qs`](crate::stack::poll_control::Intervals::check_in_qs), 0x3840 (1 h) by default, 0 for no check-in |
| 0x0001 | LongPollInterval | uint32 | read | [`Intervals::long_qs`](crate::stack::poll_control::Intervals::long_qs), 0x14 (5 s); set by Set Long Poll Interval |
| 0x0002 | ShortPollInterval | uint16 | read | [`Intervals::short_qs`](crate::stack::poll_control::Intervals::short_qs), 0x02 (0.5 s); set by Set Short Poll Interval |
| 0x0003 | FastPollTimeout | uint16 | read, write | [`Intervals::fast_timeout_qs`](crate::stack::poll_control::Intervals::fast_timeout_qs), 0x28 (10 s) |
| 0x0004 | Check-inIntervalMin | uint32 | read | [`PollLimits::check_in_min_qs`](crate::stack::poll_control::PollLimits::check_in_min_qs) |
| 0x0005 | LongPollIntervalMin | uint32 | read | [`PollLimits::long_poll_min_qs`](crate::stack::poll_control::PollLimits::long_poll_min_qs) |
| 0x0006 | FastPollTimeoutMax | uint16 | read | [`PollLimits::fast_poll_timeout_max_qs`](crate::stack::poll_control::PollLimits::fast_poll_timeout_max_qs) |
| 0xFFFD | ClusterRevision | uint16 | read | [`REVISION`](crate::stack::poll_control::REVISION), 3 (3.16.1.1) |

The three limits are optional in the table and recommended (3.16.4.1); they
are always there. None of the attributes is reportable (the table marks
none P).
