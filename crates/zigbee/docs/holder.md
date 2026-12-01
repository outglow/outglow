Who keeps a sleeping end device polling its parent fast.

An end device polls its parent slowly (the long poll interval of
[`PollRate`](crate::stack::PollRate)) when it expects nothing, and fast
(the short one) while it does; it knows that it expects something only when
it began a transaction itself (ZCL8 3.16.2). Several reasons to poll fast
can overlap: a transaction of the application, Poll Control, an OTA
download, the window after joining (`Commissioning`, opened by the core
after an association or a rejoin of a sleepy end device for 3 minutes,
extended by 15 s by each ZDO request and global ZCL command up to
10 minutes). Each is one `Holder`, and the node
polls fast until the time of every holder has run out; releasing or ending
one does not end the others (with several Poll Control clients, the longest
request holds, ZCL8 3.16.6.2).

[`Cx::stay_awake(who, ms)`](crate::stack::Cx::stay_awake) holds for `ms`
from now; asked again by the same holder, the later of the two ends holds,
so a shorter ask does not cut a longer one.
[`Cx::release(who)`](crate::stack::Cx::release) ends that holder's time at
once. [`Stack::fast_poll_until`](crate::stack::Stack::fast_poll_until)
answers when fast polling ends and
[`Stack::poll_interval`](crate::stack::Stack::poll_interval) the interval
that applies now. The holders are the positions of one bit mask with a time
each; a time that has run out is cleared at the start of the next step, so
that it is not taken for a time to come after the clock wraps (2³¹ ms
later). The end of each holder's time is a deadline of
[`Stack::next_deadline`](crate::stack::Stack::next_deadline): the poll
interval changes then and its bit is cleared, so a device that leaps from
deadline to deadline does both when one polled every millisecond would.

All of this is the `sleepy` feature's. Without it a node does not poll,
the calls change nothing and the state takes no octet: the lamp, a router,
has none. The polling itself (when the poll is sent, and the receive
window after it) is the core's (ED-08), which also polls fast on its own
while it waits for an answer; this is the decision of how fast an
application asks for.

[`ALL`](Holder::ALL) is every holder, once.
