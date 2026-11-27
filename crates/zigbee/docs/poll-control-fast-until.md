When the fast polling this cluster asks for ends: the later of the wait for
Check-in Responses and the longest request still running, or `None`. The
module holds [`Holder::PollControl`](crate::stack::Holder::PollControl)
until exactly then, so it is what
[`Stack::fast_poll_until`](crate::stack::Stack::fast_poll_until) says when
no other holder holds longer.
