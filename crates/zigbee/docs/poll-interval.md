The interval of polling the parent that applies at `now`: the short one of
the [`PollRate`] while [`fast_poll_until`](Stack::fast_poll_until) is
`Some`, the long one otherwise. `None` without the `sleepy` feature: such a
node does not poll.

Neither is longer than the bound an application set with
[`Cx::poll_at_most`](crate::stack::Cx::poll_at_most).
