The bindings of endpoint `ep` and `cluster`, one item each: the short
address of the node of a binding to a node when the core knows it, `None`
for a group binding or a node whose short address the core does not know
yet (a frame to the bindings sends it nothing until an `NWK_addr_rsp` gives
it, [`Cx::send`](crate::stack::Cx::send)). What a server that expects an
answer from each of its clients counts on: Poll Control waits for the
Check-in Response of each node it checked in with
([`poll_control`](crate::stack::poll_control)).
