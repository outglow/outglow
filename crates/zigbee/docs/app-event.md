The core tells the application of something that happened, see [`Event`](crate::stack::Event)
(default: nothing).

Called with a [`Cx`](crate::stack::Cx), from inside a step, after the
core has done its own part: [`Event::Link`](crate::stack::Event::Link)
at the end of a step in which the link changed,
[`Event::Bound`](crate::stack::Event::Bound) when the ZDO request is
handled, [`Event::Sent`](crate::stack::Event::Sent) at the start of the
step after the send. A send from inside `event` is told in the next step.
