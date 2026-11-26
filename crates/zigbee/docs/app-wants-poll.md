Whether the application has work for the next step that does not wait for
time: `false` by default. `joined` says whether the core is on a network.
[`Stack::wants_poll`](crate::stack::Stack::wants_poll) is true while this
is.

The lamp says yes while a command is queued for the device (each
[`Stack::poll`](crate::stack::Stack::poll) hands out one) and, on a
network, while its scenes wait to be stored.
