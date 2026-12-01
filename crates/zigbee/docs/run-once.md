One turn of the loop of a battery device: work until idle, sleep, tell the
application why it woke.

1. [`step`](Stack::step), then step again as long as
   [`idle`](Stack::idle) is [`Idle::Busy`]: every step does work, and none
   is made while there is none.
2. Sleep through [`Sleep::sleep`](crate::hal::Sleep::sleep) until the
   deadline of [`Idle::Until`], or without a timer for [`Idle::Forever`], at
   the [`depth`] of the role; a sleepy end device switches its receiver off
   for the sleep and on after it. While it joins (scanning, associating,
   waiting for the network key) and while it exchanges the Trust Center
   link key that follows (BDB 10.2.5: the Node_Desc_rsp, the key and the
   Confirm Key come back unasked) it listens: the sleep is light and the
   receiver stays on. With the `sleepy` feature it polls its parent fast
   for these answers instead (`ED-08`) and listens only in the window after
   a poll: the receiver stays on through the joining states, and off
   between the polls during the exchange.
3. [`Stack::woke`](Stack::woke) with the reason, which the returned value
   repeats.

The next turn's first step does the work of the wake. No time is waited
for in any other way: the loop is the same for a wake by the timer, by an
input or by the radio.

Before the sleep, the housekeeping of NV for a battery (`PWR-08`) is to
come here. Without the `sleepy` feature the receiver is switched on again
for the whole of the next turn; with it, a sleepy end device on its network
keeps the receiver off after the wake and switches it on only for a poll of
its parent and the window after it (`ED-08`), and a sleep inside such a
window keeps it on.
