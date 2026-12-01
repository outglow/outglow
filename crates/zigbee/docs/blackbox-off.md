The black box of a stack built without the feature `blackbox`: nothing.

The type keeps its name and its constant `BlackBox::EMPTY`, so that a HAL
written for either build compiles with both, but it has no size and the
stack records nothing in it, reads no page of it and sets no deadline for
its rows. The Diagnostics cluster has none of the manufacturer-specific
attributes of the pages (`0x6000` and on); reading one is answered
`UNSUPPORTED_ATTRIBUTE`. Built with the feature, the stack records into a
box the HAL lends it (see the feature's documentation).
