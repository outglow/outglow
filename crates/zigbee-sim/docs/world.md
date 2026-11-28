Runs `run` with `world` as the rest of the network: while a node of a
[`SimHal`](crate::SimHal) outside the world sleeps (a stack driven by
[`run_once`](zigbee::stack::run_once) instead of stepped every millisecond by
[`Net::run`](crate::Net::run)), the sleep passes the world's time with `pass`
instead of moving the clock alone: with the receiver off in one pass up to the
wake (the timer or the next [`input`]), with the receiver on one millisecond
at a time until a frame is heard. Without a world a sleep moves the clock to
its wake at once, as before. Returns the world and what `run` returned.
