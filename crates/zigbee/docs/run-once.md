One turn of the loop of a battery device: work until idle, sleep, tell the
application why it woke.

1. [`step`](Stack::step), then step again as long as
   [`idle`](Stack::idle) is [`Idle::Busy`]: every step does work, and none
   is made while there is none.
2. Sleep through [`Sleep::sleep`](crate::hal::Sleep::sleep) until the
   deadline of [`Idle::Until`], or without a timer for [`Idle::Forever`], at
   the [`depth`] of the role; a sleepy end device switches its receiver off
   for the sleep and on after it. While it joins (scanning, associating,
   waiting for the network key) it listens: the sleep is light and the
   receiver stays on.
3. [`Stack::woke`](Stack::woke) with the reason, which the returned value
   repeats.

The next turn's first step does the work of the wake. No time is waited
for in any other way: the loop is the same for a wake by the timer, by an
input or by the radio.

Before the sleep, the housekeeping of NV for a battery (`PWR-08`) is to
come here; the receiver is switched on again for the whole of the next
turn until the windows of polling the parent (`ED-08`) narrow it.
