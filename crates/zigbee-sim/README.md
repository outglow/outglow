# zigbee-sim

The simulated air, coordinator, parents, end devices and Green Power devices
that the host tests of the stack (`crates/zigbee/tests`) and of its
applications (`crates/zigbee-light/tests`, `crates/zigbee-sense/tests`) run
the stack against. Not published: it is a test helper of this repository.

- [`Air`] and [`Port`]: one channel shared by every radio, with links, losses,
  acknowledgements, frame pending, the receiver's duty cycle and the airtime
  of every port ([`airtime`]).
- [`SimHal`]: the stack's whole HAL on a port of the air, with an NV store that
  counts its writes and can lose its supply, OTA storage, a retained area and
  a black box.
- [`Coord`]: a Trust Center and coordinator written from the specification,
  not from the stack (its own NWK and APS security, key transport, device
  table, ZDO, ZCL, Green Power and OTA server sides).
- [`Parent`], [`Zed`] and [`Gpd`]: a parent router, scripted end devices and
  routers, and Green Power devices.
- [`Net`]: the coordinator, parents and the nodes of the stack under test. By
  default the clock jumps from one event of the network to the next (a node's
  deadline, a frame, a timer of the coordinator), as in a discrete-event
  simulator; `ZIGBEE_SIM_POLLING=every` runs it millisecond by millisecond,
  `watch` checks every millisecond that a call before a node's deadline
  changes nothing and `leap` calls only the nodes that are due ([`leap`]).
- [`sleeper::Sleeper`]: a battery node with an application of its own next to
  the nodes of a [`Net`], run by its own sleep loop while the network runs on
  in its sleeps, with the counts of its wakes, receiver time and frames.

A node is a [`Stack`](zigbee::Stack) with an application and the model of the
device around it ([`Model`]): what the harness does with what the stack asks
for (a lamp's commands) and what it tells the stack. [`plain::Plain`] is a node
with no device at all, for the tests of the stack itself; the lamp's model
lives with the lamp's tests (`crates/zigbee-light/tests/sim.rs`).
