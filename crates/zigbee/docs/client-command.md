A cluster command of the client role, as one of the functions of
[`client`](crate::stack::client) builds it: the cluster, the command
identifier and the payload, which [`payload`](Command::payload) reads. It is
what [`Cx::send`](crate::stack::Cx::send) takes, in three arguments.
