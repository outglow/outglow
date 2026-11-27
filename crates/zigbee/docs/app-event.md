The core tells the application of something that happened, see [`Event`](crate::stack::Event)
(default: nothing).

Called with a [`Cx`](crate::stack::Cx), from inside a step, after the
core has done its own part. On this branch only
[`Event::Link`](crate::stack::Event::Link) is made, at the end of a step in
which the link changed.
