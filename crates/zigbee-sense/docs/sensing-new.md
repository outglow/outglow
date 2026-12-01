`app` with the sensing switched off, as a bulb out of the box. `now` is the
stack's clock at construction (the closure of
[`Stack::with`](zigbee::stack::Stack::with) is given it): the first minute
after it is without probes, and a stored line is restored as heard then.
`manufacturer_code` is the node's
([`NodeInfo::manufacturer_code`](zigbee::stack::NodeInfo::manufacturer_code)),
under which 0xFC5E is served and reported. `clusters` are the input clusters
of endpoint 1: those of `app` and [`CLUSTERS`], made by [`with_sensing`].
