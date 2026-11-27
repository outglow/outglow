The two intervals of polling the parent, in milliseconds: `long_ms` while
no [`Holder`](crate::stack::Holder) holds the node, `short_ms` while one
does.

[`DEFAULT`](PollRate::DEFAULT) is 5 s and 0.5 s, the defaults of the
LongPollInterval and ShortPollInterval attributes of Poll Control (20 and 2
quarter seconds, ZCL8 3.16.4.1, Table 3-132).
[`Cx::set_poll`](crate::stack::Cx::set_poll) changes it; the core keeps it
until the next construction. A parent of this stack keeps a frame for its
child 7.68 s, so a long interval above that loses frames sent to the node
outside the window after its own transmissions. Without the `sleepy`
feature it is not kept.
