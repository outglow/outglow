Whether secured frames are held back because the outgoing frame counters
have reached the bound stored in NV and the stack could not store a new one.

The stack never sends a frame counter above the stored bound (Zigbee R22
4.3.4, see [`counter_step`](crate::stack::counter_step)). When the bound is
reached and the HAL refuses the write ([`Nv::nv_ready`](crate::hal::Nv::nv_ready)
says the supply is too low, or [`Nv::nv_fits`](crate::hal::Nv::nv_fits) says
there is no room until [`Nv::nv_housekeep`](crate::hal::Nv::nv_housekeep)),
every frame that needs NWK security is dropped before a counter is taken
for it (traced as `TX_COUNTER_HELD`), and the next one tries to store the
bound again; frames without security (a MAC Data Request among them) go out
as before. This is `true` while it lasts, so that an application can tell a
user its battery is too weak to send.

It is also `true`, for good, once an outgoing counter has reached
2^32 − 1: Zigbee R22 4.3.1.1 step 1 fails the security procedure of a frame
whose counter would be that value, so the NWK counter stops there and every
frame that needs NWK security is dropped (`TX_COUNTER_HELD`), and the APS
counter stops there and every frame that needs APS security is dropped. The
counters never wrap; only leaving every network and a new device identity
would give the node a fresh range, which the stack does not do (R22 4.3.4
keeps the counter through a factory reset).

On a device whose HAL never refuses a write (the bulb's), it is `true` only
in that last case.
