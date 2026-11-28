Sets the state bits of ZoneStatus (Table 8-6; the fixed bits of
[`new`](IasZone::new) stay as they are). On a change the time is noted and,
if the zone is enrolled, a Zone Status Change Notification goes to the CIE
(ZCL8 8.2.2.3.1): ZoneStatus, Extended Status 0, ZoneID and Delay, the
quarter-seconds from the change to this send, at most 0xFFFF. Before the
zone is enrolled a change is only read.
