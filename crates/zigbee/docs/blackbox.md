The black box: a recorder of recent radio traffic, kept in memory the HAL lends.

A `BlackBox` is about 6 kB. The HAL owns the value and lends it to the stack
through [`BlackBoxStore`](crate::hal::BlackBoxStore); `BlackBox::EMPTY` is
the initial value, a constant so that the box can be a `static` or be built
in place. The stack writes into it as it works and never reads it for its
own decisions. It holds three things:

- for each of the 16 neighbours, the outcome of the last 64 unicast
  transmissions to it (how many attempts, acknowledged or not);
- the last 64 network frames the stack sent: when, to whom, what kind, how
  many attempts, with what result;
- one row every two minutes, 360 rows (12 hours): totals of frames sent,
  received, retried and failed, route discoveries, the next hop and link
  cost towards the coordinator, the number of stale neighbours, the noise
  floor.

The contents are read over the air: the Diagnostics cluster has
manufacturer-specific attributes [`BOX_FIRST`] … `BOX_FIRST + BOX_PAGES - 1`,
each an octet string of up to [`BOX_PAGE`] octets of the serialised box
([`BOX_LEN`] octets, format [`VERSION`], starting with a header of
[`HEADER`] octets). Reading the first page freezes the picture for 60 s, so
that pages read one after another belong to the same moment; recording
pauses for that time. The [`kind`] constants are the bits of the frame kind
in a frame entry.

The serialised layout is decoded by the `outglow` tool of the repository and
is not described here.

The box is optional. A HAL that returns `None` from
[`BlackBoxStore::black_box`](crate::hal::BlackBoxStore::black_box) runs
without it; a stack built without the feature `blackbox` has neither this
code nor the attributes of the pages, and `BlackBox` is then a type of no
size (see the crate's features).
