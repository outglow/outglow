The numbers of the ZCL frame an application writes itself (ZCL8 2.4, 2.6):
the frame control octets of a cluster-specific response, the attribute
identifier ClusterRevision, the status codes ([`status`](crate::stack::zcl_codes::status)) and the data
types of attributes ([`ty`](crate::stack::zcl_codes::ty), for [`AttrInfo::ty`](crate::stack::AttrInfo::ty)).

They are plain constants, so a table of attributes or a `match` on a status
can be a `const`. The core uses the same ones; an application does not need
copies of its own.

| Constant | Value | Meaning |
|---|---|---|
| [`CLUSTER_REVISION`](crate::stack::zcl_codes::CLUSTER_REVISION) | 0xFFFD | the global attribute ClusterRevision (ZCL8 2.3.5.4), every cluster has it |
| [`FC_CLUSTER`](crate::stack::zcl_codes::FC_CLUSTER) | 0x01 | frame type: cluster specific (2.4.1.1.1) |
| [`FC_MANUFACTURER`](crate::stack::zcl_codes::FC_MANUFACTURER) | 0x04 | a manufacturer code follows (2.4.1.1.2) |
| [`FC_TO_CLIENT`](crate::stack::zcl_codes::FC_TO_CLIENT) | 0x08 | direction: server to client (2.4.1.1.3) |
| [`FC_NO_DEFAULT_RESPONSE`](crate::stack::zcl_codes::FC_NO_DEFAULT_RESPONSE) | 0x10 | disable the Default Response (2.4.1.1.4) |
| [`FC_CLUSTER_RSP`](crate::stack::zcl_codes::FC_CLUSTER_RSP) | 0x19 | the three together: the response of a server to a client's cluster command |

[`ZclCommand::respond`](crate::stack::ZclCommand::respond) writes the whole
header of a response to a received command, the manufacturer code and the
direction included, so an application rarely needs the bits.
