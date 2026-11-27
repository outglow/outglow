The role every node of this platform takes, when the platform fixes one.

`None` (the default): the stack plays the role of the
[`NodeInfo`](crate::stack::NodeInfo) it is given, read at run time.
`Some(role)`: [`Core::role`](crate::stack::Core::role) is `role` whatever the
node says, a constant, so the compiler drops the code of every other role.
A platform names a role here only when it builds a single kind of node, and
then the role of that node: the bulb's `Tc32Hal` names the bulb's
(`Role::Router`), and in the sensor's image the sensor's, a sleepy end
device (`Role::EndDevice { rx_on_when_idle: false }`), so that image drops
the code of a node that listens when idle.

The feature `router` cannot do this for a router: a stack built with it may
still be given the role of an end device (the tests of the end device run
with every feature), so the code of an end device is in every build that
has one. A role fixed by the platform drops it from the image of a router
only, and every test whose HAL leaves the default keeps both roles.
