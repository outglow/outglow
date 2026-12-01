A node of the stack with an application of the test's own, `A`, on a network
of nodes of the model `M`: the stack is outside [`Net::nodes`], so the test
steps it itself ([`run`](Rig::run)) and can rebuild it with another value of
its application ([`restart`](Rig::restart)). Its extended address is [`EXT`].
It talks to the coordinator through ZCL frames to an endpoint and cluster of
the application ([`EP`] and [`CLUSTER`] unless said otherwise), ZDO requests,
bindings to the coordinator and inter-PAN touchlink frames, and reads back the
coordinator's answers, the reports it received and the node's NV tables.
