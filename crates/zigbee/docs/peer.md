The node a frame came from, as the core knows it: its network address
`short`, the endpoint `ep` it sent from (0 for ZDO) and its IEEE address
`ext` when the core can tell it (the Trust Center for 0x0000, a neighbour,
the parent, a router heard or the address map), `None` otherwise.
