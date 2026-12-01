The kinds of the event log ([`Cx::event`](crate::stack::Cx::event)) for the
Bluetooth LE link of a product that has one: a connection, a disconnection and
a link lost (kinds 15 to 17). The stack writes none of them itself; they are
kept here, next to its own kinds ([`ev`](crate::stack::ev)), so that the two
never take the same number and the firmware log decodes both.
