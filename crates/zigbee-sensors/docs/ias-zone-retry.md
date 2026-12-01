The tries of a Zone Status Change Notification whose frame did not leave
(`Event::Sent` with another outcome than `Delivered`): up to `tries` more,
the first `first_ms` later, each next one twice as late, each with the
Delay of its own moment. ZCL8 does not ask for them; how hard an alarm is
pushed is the product's policy. The default: 6 tries from 500 ms, about
32 s in all.
