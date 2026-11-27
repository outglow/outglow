Everything the stack needs from the device, as one bound.

A device implements the parts every node needs ([`Clock`], [`Entropy`],
[`Radio`], [`Nv`], [`Platform`]) and then `Hal` itself, where it says of
each of the other parts whether it has it: [`Present`] when it implements
the part's trait, [`Absent`] when it does not. A part declared present that
the type does not implement does not compile, and a type does not implement
the trait of a part it declares absent, so what a port lacks is written in
its type, not in empty bodies:

```ignore
impl Hal for Board {
    type ParentRadio = Absent;
    type TimedRadio = Absent;
    type NoiseRadio = Absent;
    type SleepyRadio = Present;
    type ExtraPanRadio = Absent;
    type OtaStorage = Absent;
    type Retain = Present;
    type BlackBoxStore = Absent;
    type ZclObserver = Absent;
}
```

What the stack does where a part is absent is in [`part`]: a call that
would hand something to the part does nothing, one that asks it gets the
answer of a device without it (no OTA storage, no noise floor, no retained
memory, no black box). The bulb (`crates/bulb-tc32`) has every part; an end
device needs none of the router's ([`ParentRadio`], [`TimedRadio`]).

[`Stack`](crate::Stack) and [`Core`](crate::stack::Core) are generic over
`H: Hal` (and `Stack` also over its application). The parts are not
features: a device of any role may have any of them, and the role (the
[`Identity`](crate::stack::Identity)) decides which the stack uses.
