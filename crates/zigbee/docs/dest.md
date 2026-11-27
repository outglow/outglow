Where a frame of the application goes: to the bindings of its endpoint and
cluster, to a group, or to one endpoint of one node by its short address.

For `Cx::send`, which comes with the ticket of client commands (ZCL-04):
`Bindings` is refused when the endpoint has no binding of the cluster
([`SendError::NoBinding`](crate::stack::SendError::NoBinding));
[`Cx::has_binding`](crate::stack::Cx::has_binding) asks first.
