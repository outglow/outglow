How far ahead of the outgoing frame counters the bound stored in NV is
moved when the counters reach it, for a device of this role (the record
`Counters`, see [`NvItem`](crate::hal::NvItem)).

Zigbee R22 4.3.4 wants the outgoing NWK frame counter kept across a reset
(also a factory reset), so the stack never sends a counter it may have sent
before: it uses counters below the stored bound without writing, and when it
reaches the bound it stores a new one this step higher before the frame goes
out. A larger step means fewer writes and more counters skipped at a cold
start, where the stack goes on from the bound.

- A router and an end device with its receiver on: 1024, as before.
- A sleepy end device: 4096. A battery sensor sends a few hundred secured
  frames a day (a report every 5 minutes is 288), so it stores its bound
  about once in 14 days instead of every 3.5 days, and its cold starts are
  rare (a battery change, a reset); 4096 is a proposal to be checked against
  a measured device (`PWR-12`).

[`LIFETIME_COLD_STARTS`] bounds the step: a const assertion holds every
role's step times that many starts within 2^31.
