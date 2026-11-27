The values of the node's Basic cluster, built from the node's
[`NodeInfo`](crate::stack::NodeInfo) (default: `None`, no Basic). See the
[`basic`](crate::stack::basic) module: the application's
[`read`](Application::read) answers the cluster from this, and the core
takes the power source of the node from it
([`Stack::basic`](crate::stack::Stack::basic)). It should not change while the stack runs.
