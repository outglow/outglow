A node of the stack under test with an application of its own (a battery
device next to the lamps of a [`Net`]) that is not stepped every millisecond
but runs its own loop, [`run_once`]: steps until the stack has no more work,
sleeps until its next wake ([`Idle`](zigbee::stack::Idle)), is woken by the
timer, a frame heard with the receiver on or an [`input`](crate::sleep::input),
and steps again. [`turn`](Sleeper::turn) is one such pass; the network runs
while the node sleeps ([`in_world`](crate::sleep::in_world)), so the lamps,
the parents and the coordinator answer as they would. After a turn the node
has just woken and not yet worked, which is where a test tells the
application what its hardware measured.

Its port is that of a battery device: no retained area to refresh every
second, no noise measurement and no black box, the HAL of a sensor's image,
so that the only wakes are the stack's and the application's.

[`Counts`] are what a battery pays for: the wakes, the milliseconds with the
receiver on, the frames sent (each MAC frame once, its retries at the MAC not
counted) and among them the MAC Data Requests (polls of the parent).
