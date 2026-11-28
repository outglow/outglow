The attributes of the server (ZCL8 Tables 8-3 and 8-8): ZoneState (enum8),
ZoneType (enum16), ZoneStatus (map16), IAS_CIE_Address (EUI64, the only one
writable), ZoneID (uint8) and ClusterRevision ([`REVISION`] 2, ZCL8
8.2.1.1). None is reportable: the zone tells its changes by Zone Status
Change Notification. The optional sensitivity levels are not served.
