The IEEE address (EUI-64) of the node's parent, when the node knows it.

An end device keeps one entry for its parent, apart from any table of
routers (Zigbee R22 3.6.1.4.1 and 3.6.1.4.2: on joining and on rejoining the
NWK layer marks a neighbour as the parent). The address comes from the MAC
Association Response, from the Rejoin Response and from the auxiliary header
of the first secured frame the parent sends; a deep sleep keeps it in the
hibernation record. `None` until one of them has told it, and for a router,
whose parent is an entry of its neighbour table, when that entry is gone.
