Whether the node is on its network, as an application sees it: one value
for the several [`State`](crate::stack::State)s of joining.

| `Link` | [`State`](crate::stack::State) |
|---|---|
| `Up` | `Up`: on the network |
| `Searching` | `Scan`, `AssocPoll`, `AssocWait`, `WaitKey`: looking for a network, associating or waiting for the network key |
| `Down` | `Down`: neither, for example in the step after the node left its network |
| `Searching` | `Rejoin`: an end device on its network that rejoins it after a cold start (and `Scan` when it scans its network's channels for another parent) |

[`Cx::link`](crate::stack::Cx::link) answers it at any time, and
[`Event::Link`](crate::stack::Event::Link) tells the application of every
change, once: the core compares the link before and after each
[`Stack::step`](crate::stack::Stack::step) (and the lamp's
[`Stack::poll`](crate::stack::Stack::poll)) and calls
[`Application::event`](crate::stack::Application::event) at the end of the
step when it differs. Passing from `Scan` to `WaitKey` is one `Searching`,
not four. A change during construction is not an event: the application
learns whether a network was stored from
[`restore`](crate::stack::Application::restore).

A rejoin of a node that is up (the network key missed, a new channel, an
end device whose local timeout ran out) keeps the state `Up` and so the
link `Up`. The rejoin of an end device after a cold start does not: it
starts `Searching` and the link becomes `Up` with the Rejoin Response.
