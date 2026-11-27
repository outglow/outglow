The device woke, and why ([`Wake`](crate::hal::Wake)); the default does
nothing.

Called by the loop of a battery device after every sleep, before the step
that follows it, so the application reads its sensor or its button before
the core decides what to send. What it changes through the
[`Cx`](crate::stack::Cx) goes out in that step: a value that differs from
the last one reported is reported in that step when its shortest interval
has passed (for an attribute it [announces](Application::announces) through
[`Cx::changed`](crate::stack::Cx::changed)), a frame it sends is sent. A wake by [`Wake::Timer`](crate::hal::Wake::Timer)
is told too: its work is the core's timers and
[`tick`](Application::tick), which the step runs.

[`Wake::Input`](crate::hal::Wake::Input) carries the board's number of the
source. Off a network and with nothing planned the loop sleeps without a
timer, so an input is the only way back: an application that joins on a
button calls [`Cx::commission`](crate::stack::Cx::commission) here.
