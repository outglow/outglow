Everything the stack needs from the device, as one bound.

`Hal` has no methods of its own. It is the sum of the part traits of this
module and is implemented for every type that implements all of them, so a
device never writes `impl Hal`.

[`Stack`](crate::Stack) and [`Core`](crate::stack::Core) are generic over
`H: Hal` (and `Stack` also over its application). On this branch that means every part is required whatever the
device does; an unused part is implemented with empty bodies, as the example
in the documentation of [this module](self) shows.

With the `sense` feature the sum also contains `SenseRadio`.
