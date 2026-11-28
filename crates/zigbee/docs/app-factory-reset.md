The node leaves its network: whoever asked for it (a Leave from the
network, [`Cx::factory_reset`], touchlink giving it a new network; see the
[`stack`](crate::stack) module, "Leaving and factory reset"). The
application forgets what belongs to the network (the lamp its scenes) and
puts back the settings a factory-new device has.

The order matters for records of the application's own. Just before this
call the core erased the whole NV ([`Nv::nv_erase`](crate::hal::Nv::nv_erase)),
the application's records ([`AppItem`](crate::hal::AppItem)) with its own,
so any record the application loads after a restart is gone at this point
and `nv_load` finds nothing. A record that is to survive the reset (a
setting of the device rather than of the network, like the plug's
StartUpOnOff, or a counter of the product's) is kept in RAM and written
again here with [`Cx::nv_store`]; the core's NV is usable during the call.
After it the core stores its outgoing frame counters and clears its tables
(bindings, groups, reports), so the group table and the bindings are still
those of the old network while it runs.

The erase is the core's: leaving leaves nothing of the old network behind
(BDB 9.3, 9.4), and the HAL's NV is erased as a whole, so the core cannot
spare a record of the application without a list of them it does not have.
Writing a kept record again costs one NV write per reset.
