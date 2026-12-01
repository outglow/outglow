Whether `records` records of `octets` octets in all can be stored now
without the long work of the storage (on flash, erasing a sector).

The stack asks before every write it makes; on `false` the write waits as it
does when [`nv_ready`](Nv::nv_ready) is `false`, until
[`nv_housekeep`](Nv::nv_housekeep) has made room. A pair
([`nv_store_pair`](Nv::nv_store_pair)) is asked for as two records.

The stack asks only a HAL whose [`NV_GATED`](Nv::NV_GATED) is `true`. The
default, `true`, lets [`nv_store`](Nv::nv_store) do whatever it has to
inside the call, the bulb's way: its log compacts itself when a record does
not fit, and erases its spare sector in idle moments ahead of time. A
battery device should not erase in the middle of its radio window, so its
log answers here from the room left in its active sector and compacts only
in `nv_housekeep`.
