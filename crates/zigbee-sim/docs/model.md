The device a node of the simulated network is: its application, the identity
the node is built from, and the state of the hardware around the stack.

[`Net`] builds each node's [`Stack`] from `IDENTITY` (or the identity a test
gives) through [`node`](Model::node) and [`app`](Model::app), and keeps one
`Model` value next to it ([`Node::model`], which the node also dereferences
to). On every poll of the node it calls [`work`](Model::work), which by default
only steps the stack, and then [`tick`](Model::tick). [`started`](Model::started)
runs after the stack is built or rebuilt by a power cycle (a lamp reports its
light there). [`waits_for_harness`](Model::waits_for_harness) keeps a node
awake for the harness's own timers in the leaping runs, and
[`poll_once`](Model::poll_once) is the poll the leaping runs make before a
deadline, which must give nothing.
