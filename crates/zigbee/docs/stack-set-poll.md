Sets the two intervals at which a sleeping end device polls its parent
([`PollRate`](crate::stack::PollRate)), as
[`Cx::set_poll`](crate::stack::Cx::set_poll) does from inside the
application. A product sets it once after construction, before the device
joins; the core keeps it until the next construction. Without the `sleepy`
feature it changes nothing.
