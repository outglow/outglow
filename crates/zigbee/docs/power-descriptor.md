The Node Power Descriptor a node answers Power_Desc_req with (Zigbee R22
2.3.2.4, Figure 2-37): four fields of four bits, from the lowest,

- `mode`, the current power mode (2.3.2.4.1): [`SYNCHRONIZED`](Self::SYNCHRONIZED)
  (the receiver follows the receiver-on-when-idle bit of the node
  descriptor's MAC capability flags, which covers both a router and an end
  device that polls its parent), [`PERIODIC`](Self::PERIODIC) or
  [`STIMULATED`](Self::STIMULATED) (the receiver comes on only when, say, a
  button is pressed);
- `sources`, the available power sources (2.3.2.4.2), any of
  [`MAINS`](Self::MAINS), [`RECHARGEABLE`](Self::RECHARGEABLE) and
  [`DISPOSABLE`](Self::DISPOSABLE);
- `current`, the current power source (2.3.2.4.3), one of those bits;
- `level`, the level of the current source (2.3.2.4.4):
  [`CRITICAL`](Self::CRITICAL), [`THIRD`](Self::THIRD) (33 %),
  [`TWO_THIRDS`](Self::TWO_THIRDS) (66 %) or [`FULL`](Self::FULL) (100 %).

R22 2.3.2.4 calls it dynamic: the stack asks
[`Application::power_descriptor`](crate::stack::Application::power_descriptor)
at every request, so a battery's level is the one measured last. A
mains-powered node is [`MAINS_POWERED`](Self::MAINS_POWERED), `0xC110`.
