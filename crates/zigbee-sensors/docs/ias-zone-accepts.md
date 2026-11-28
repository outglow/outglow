The answer for `Application::accepts` (ZCL8 8.2.2.1.3): anything not for
the zone's endpoint and cluster goes on; a read of the zone (Read
Attributes, Read Reporting Configuration, the Discover commands) goes on
from anyone; once IAS_CIE_Address is written, the other global commands
and a ZDO Bind_req or Unbind_req for the cluster go on only from the CIE,
and a cluster command (Zone Enroll Response) only from the CIE at any time:
before the address is written there is nothing to check a sender against.
