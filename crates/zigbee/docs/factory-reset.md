Takes the node off its network and back to factory new, in any state, the
local reset of BDB 9.5 (a long press of a button, say; the stack knows no
buttons).

On a network ([`State::Up`](crate::stack::State::Up)) the node sends a NWK
Leave at the next step, without the request, rejoin or remove-children bits
(a router broadcasts it, an end device sends it to its parent, unicast and
acknowledged, at once, without waiting for a poll), and then forgets the
network. Off a network, while it searches or in a rejoin session, there is
nobody to tell, so it only forgets: the rejoin session or the steering in
progress ends.

Forgetting is what a Leave received from the network does (BDB 9.3, 9.4):
the stack erases its NV records and tables, calls
[`Application::factory_reset`](crate::stack::Application::factory_reset)
once, and stores its outgoing frame counters again, which BDB 9 and
Zigbee R22 4.3.4 keep through every reset. The application hears
[`Event::Link`](crate::stack::Event::Link)`(Link::Down)`. With
[`Start::Auto`](crate::stack::Start::Auto) the node starts network
steering again; with [`Start::OnRequest`](crate::stack::Start::OnRequest)
it stays silent until [`commission`](crate::stack::Cx::commission).

The Basic cluster's Reset to Factory Defaults is not this: it resets only
attributes (BDB 9.1,
[`Application::reset_to_defaults`](crate::stack::Application::reset_to_defaults)).
