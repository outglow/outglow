The server of the IAS Zone cluster 0x0500 (ZCL8 8.2) on one endpoint: the
zone's type and its ZoneStatus, the CIE written to IAS_CIE_Address (its
IEEE address and the endpoint it wrote from), whether the zone is enrolled
and the ZoneID the CIE gave it, and the Zone Enroll Request and Zone Status
Change Notification on their way. The application owns it and serves the
cluster through it: `attributes`, `read`, `check`, `write`, `command`,
`event`, `tick`, `next_deadline`, `restore`, `factory_reset` and `accepts`
of its `Application` delegate to the methods of the same name (`reset` for
`factory_reset`), for the endpoint and cluster of the zone.

The zone keeps its record (`RECORD_LEN` octets: version, flags, ZoneID,
the CIE's endpoint and IEEE address) under the application's `AppItem`
given to [`new`](IasZone::new), written when IAS_CIE_Address is written
and when the zone is enrolled, read back by [`restore`](IasZone::restore).

Enrollment (ZCL8 8.2.2.1.3), by the [`Enroll`] method of the zone:

- trip-to-pair: after IAS_CIE_Address is written, [`trip`](IasZone::trip)
  (a user's input) sends a Zone Enroll Request while the zone is not
  enrolled;
- auto-enroll-response: a Zone Enroll Response the zone never asked for,
  from the CIE, enrolls it, whatever the method;
- auto-enroll-request: the request is sent as soon as IAS_CIE_Address is
  written, and again `ENROLL_AGAIN_MS` after a request left unanswered.

A Zone Enroll Response with code 0 (ZCL8 Table 8-10) enrolls the zone with
its Zone ID; another code leaves it as it was and is told by
[`take_told`](IasZone::take_told). Until it is enrolled a sleepy zone polls
its parent at most `UNENROLLED_POLL_MS` (7 s) apart, and fast (the short
period of the stack's `PollRate`, 2 s or less as ZCL8 recommends) for
`FAST_AFTER_JOIN_MS` after it joined or restarted on its network.
