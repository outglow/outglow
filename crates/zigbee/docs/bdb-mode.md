A commissioning procedure of BDB 3.0.1 clause 8 that
[`Core::commission`](crate::stack::Core::commission) can start: network
steering (`Steering`), by clause 8.1 when the node is on a network, by
clause 8.2 when it is not; with the feature `finding-binding`, finding &
binding as an initiator for endpoint `ep` (`FindingBinding { ep }`, clause
8.5, unicast bindings) and, with `groups` too, `FindingBindingGroup { ep,
group }` (bindings to `group`, which each respondent is added to); see the
module [`finding_binding`](crate::stack::finding_binding). Formation and
touchlink are not implemented.
