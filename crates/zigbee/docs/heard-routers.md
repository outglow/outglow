How many routers other than its parent an end device that listens keeps an
incoming frame counter for.

NWK security is hop by hop (Zigbee R22 4.3.1.2): the auxiliary header of a
frame names the last node that relayed it, and the frame is refused when its
counter is below the one remembered for that node (step 3) and the counter
is remembered after it is taken (step 6), in a memory bounded by the
neighbour table. An end device with its receiver on hears the broadcasts of
the routers around it directly, so it remembers the counters of the last
[`HEARD`](crate::stack::limits::HEARD) routers it heard (4 by default), the one
heard longest ago giving its place to a new one. A sleepy end device keeps
none: it takes secured frames from its parent only, so this is 0 for it,
and 0 for a router, whose neighbour table holds the counters.
