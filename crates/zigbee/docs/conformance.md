
# Conformance and known deviations

**The stack is not certified.** It has not been through the Connectivity
Standards Alliance's certification programme or its test harness, and this
page does not claim that the stack is complete or conformant. It says which
documents the stack was written against, what is implemented, where the code
is known to differ, and how much testing stands behind it.

## Specifications

| Document | Number and revision | Used for |
|---|---|---|
| Zigbee Specification | 05-3474-22 (R22) | NWK, APS, ZDO, security. The node descriptor reports stack compliance revision 22 |
| Zigbee Cluster Library | 07-5123 revision 8 | ZCL foundation and clusters, OTA Upgrade (chapter 11), touchlink (chapter 13). Basic reports ZCLVersion 8 |
| Base Device Behavior | 16-02828-012, version 3.0.1 | commissioning, Trust Center link key exchange, reset |
| Green Power Basic | 14-0563-19, version 1.1.2 | the Green Power proxy |
| Lighting & Occupancy Device Specification | 15-0014-05, version 1.0 | the device types of the lamp application, `LightApp` of the crate `zigbee-light` |

The MAC frame formats follow IEEE 802.15.4 as Zigbee uses it: the 2.4 GHz
band, channels 11 to 26, a non-beacon PAN, short and extended addresses, no
MAC-layer security. The stack was not compared with the text of
IEEE 802.15.4 itself, nor with the Zigbee PRO stack profile document; where
the Zigbee specification defers to those for a value, the code uses a value
of its own.

## What is implemented

**MAC framing.** Data, beacon and command frames; beacon request and beacon;
association request and response; data request; orphan notification and
coordinator realignment for the stack's own children. Frames with MAC
security are dropped. Channel access, acknowledgement and retransmission are
the HAL's.

**NWK.** Joining by MAC association and by NWK rejoin (secured, and through
the Trust Center). Network security with the frame formats, nonce and CCM\*
of R22 clause 4.3, at security level 5 (encryption with a 32-bit integrity
code); replay protection with a frame counter per neighbour; the active and
one alternate network key. Mesh routing: route discovery,
many-to-one routes, route records, relaying of source-routed frames; Link
Status and link costs; broadcasts with a broadcast transaction table and
retransmission; network status reports; detection of address and PAN
identifier conflicts; network update (channel and PAN identifier change);
leave. As a parent: end-device children with the end-device timeout
protocol, indirect transmission to sleepy children, child rejoin.

**APS.** Unicast, broadcast and group addressing; group table and binding
table; duplicate rejection; acknowledgement of frames that request one;
fragmentation in both directions up to 250 octets. APS security and the key
commands: Transport Key, Update Device, Remove Device, Request Key, Switch
Key, Verify Key, Confirm Key, Tunnel. Install codes. The well-known link
keys of centralized and distributed networks.

**ZDO (server).** `NWK_addr`, `IEEE_addr`, `Node_Desc`, `Power_Desc`,
`Simple_Desc`, `Active_EP`, `Match_Desc`, `Device_annce`, `Parent_annce`,
`Bind`, `Unbind`, `Mgmt_Lqi`, `Mgmt_Rtg`, `Mgmt_Bind`, `Mgmt_Leave`,
`Mgmt_Permit_Joining`, `Mgmt_NWK_Update`. As a client the stack sends only
what it needs itself.

**ZCL.** Foundation: read and write attributes (also undivided and without
response), configure reporting, read reporting configuration, attribute
reports, discover attributes (also extended), discover commands, default
response; these are the core's, for any application. Clusters, all as
server: Identify, served by the core on any endpoint that lists it (what
the device shows is the application's); Basic, Groups, Scenes, On/Off,
Level Control and Color Control in the lamp application (`LightApp`, in
the crate `zigbee-light`, which this conformance covers too); Power Configuration (battery
voltage and percentage, the voltage thresholds and BatteryAlarmState) for
an application to serve, with the feature `power-config`; Poll Control
(the check-in, the fast polling a client asks for, the long and short
interval of polling) for an application to serve, with the feature
`poll-control`; Diagnostics, served by the core
on any endpoint that lists it; the OTA Upgrade client; the touchlink
commissioning target; the Green Power proxy on endpoint 242. Clusters of the
Outglow product share the crate.

**Green Power.** Proxy basic: commissioning mode, the proxy table (5
entries), forwarding of Green Power frames to sinks as notifications, and
transmission of a sink's response to the device.

Table sizes are constants of the crate: 16 neighbours, 16 routes, 80
broadcast transactions, 32 children, 24 held frames, 8 groups, 16 bindings
on a router (8 on an end device).

## Not implemented

- The **end-device role** beyond joining through association with the
  receiver on and sending and receiving its unicasts and broadcasts through
  the parent, asking for its end-device timeout and keeping its place by
  the keep-alive, rejoining after a cold start and after losing its parent,
  and leaving or rejoining when its parent asks it to, and resolving a
  conflict of its address through its parent: polling and sleepy end
  devices.
- The **coordinator** and **Trust Center** roles. The stack cannot form a
  centralized network. (As a touchlink target it can start a
  distributed-security network on the initiator's request.)
- The **touchlink initiator**.
- **ZCL client behaviour beyond the application's.** The application sends
  cluster commands of its client side and hears the Default Responses and
  responses of its transactions (`Cx::send`, the feature `zcl-client`); the
  stack keeps no client state of its own for a cluster: a global request
  to a client side the endpoint lists (reading the attributes of a client,
  its ClusterRevision included) is answered `UNSUP_COMMAND`, one to a
  client side it does not list `UNSUPPORTED_CLUSTER` (ZCL8 2.5.12.2), and
  only the OTA client's attributes are read (ZCL-10). The OTA client keeps
  its own sequence numbers.
- MAC beacon-enabled operation and MAC security.

## Known deviations

These were read off the code on this branch.

- **Network steering of the bulb never gives up.** By default
  ([`Commissioning::AUTO`](crate::stack::Commissioning::AUTO)) steering
  starts whenever the stack has no network and its rounds follow each other
  without limit, so the same network can be tried more than the
  `bdbcMaxSameNetworkRetryAttempts` times in succession of BDB 3.0.1 clause
  8.2 steps 8 and 10; the stack counts this as the manufacturer specific
  retry of step 17. An application can limit the rounds and the joins of
  one network ([`Commissioning::same_network_attempts`](crate::stack::Commissioning::same_network_attempts))
  or start steering only on request (the [`bdb`](crate::stack::bdb) module).
  `apsSecurityTimeOutPeriod` is 5 s; R22 Table 4-28 leaves it to the stack
  profile, which was not at hand. Finding & binding,
  formation and touchlink as initiator are not implemented, and
  `bdbCommissioningStatus` is one value for the node, not one per endpoint.
- **A role of `EndDevice` is acted on in joining, in unicasts and in
  broadcasts**: an end device picks a parent with room for end devices,
  joins it through association with its receiver on, takes up none of the
  duties of a parent, of Link Status, of routing or of passing broadcasts
  on, hands each of its unicasts and broadcasts to its parent and asks it
  for its timeout, but a sleepy one does not poll its parent, and
  `nwkParentInformation` is not kept across a restart.
- **The broadcasts of an end device ask for the MAC acknowledgement** of the
  parent they are handed to, though R22 3.6.5 has broadcasts not use it.
- **An install code does not exclude the default key by default.** With an
  install code configured, a network key sent under the default Trust Center
  link key is still accepted, as BDB 3.0.1 clause 6.4 requires of a retail
  node without a switch between the two modes; the mode that considers only
  networks requiring the install code is
  [`Commissioning::install_code_only`](crate::stack::Commissioning::install_code_only).
- **Outgoing application data asks for an APS acknowledgement only when the
  application asks** ([`SendOptions::aps_ack`](crate::stack::SendOptions::aps_ack),
  with the feature `zcl-client`); reports, responses and the frames of
  `Cx::aps_data` never do and are not retried end to end. Fragmented
  transfers are acknowledged, as they must be.
- **The APS duplicate window** (R22 2.2.8.4.2 leaves it to the
  implementation) is 6.4 s from the last copy received; on a sleeping end
  device 12.48 s, the three retries of a sender (3 × 1.6 s) and the time its
  parent keeps the last of them (`macTransactionPersistenceTime`, 7.68 s).
- **The touchlink target cannot be disabled**, and always offers the
  development and certification keys.
- **The OTA client accepts one image format** (a Telink image in the first
  image element of the file) and reports anything else as invalid.
- **Reporting** (ZCL8 2.5.11.2): a report to a binding whose short address
  is not known is held and sent once a `NWK_addr_rsp` gives it, rather than
  not generated; reports of attributes the application does not announce
  are looked at once a second, so a change of one is reported up to a
  second late (the minimum interval permitting); Read Reporting
  Configuration answers SUCCESS with the intervals 0xFFFF for a reportable
  attribute with no configuration, where 2.5.10.1.2 asks for NOT_FOUND;
  a `double` is compared by its four low octets as a discrete value.
- **Power Configuration** (ZCL8 3.3, the feature `power-config`):
  BatterySize, BatteryQuantity and BatteryRatedVoltage are read-only, where
  Table 3-22 has them writable; battery alarms are told only through the
  reporting of BatteryAlarmState, without the Alarms cluster (3.3.2.2.4.7
  allows either); BatteryVoltage is reportable as a manufacturer option;
  the thresholds not set (0 or 0xFF) are left out of the rising order of
  3.3.2.2.4.8; the mains attributes, the percentage thresholds and battery
  sources 2 and 3 are not there.
- **Poll Control** (ZCL8 3.16, the feature `poll-control`): the three
  optional limits (Check-inIntervalMin, LongPollIntervalMin,
  FastPollTimeoutMax) are always there; the should of Check-in ≥ Long ≥
  Short (3.16.4.2) is a rule, so a write or command that breaks it is
  refused; a Check-in Response with a boolean other than 0 or 1 is
  INVALID_FIELD; the wait after a check-in is 7.68 s and ends early only
  when every node checked in with answered, so with a group binding it is
  always the full time; the fast polling of at most four clients is kept,
  and the time of the next check-in is counted from a restart, not kept.
- **Attribute data types** known to the foundation are booleans, bitmaps,
  enumerations and integers up to 32 bits, single-precision floats, octet
  and character strings (short and long), and arrays, sets and bags of any
  of these (an application reads them, for example the StateText of a
  Multistate object; a write of one is parsed whole, so it is answered
  READ_ONLY or its own status and the records after it are read). Others,
  for example IEEE addresses and structures, cannot be written or configured
  for reporting.

A clause-by-clause reading of an earlier state of this code against the
documents above was done on 2026-11-11 (the project's audit, kept in the
project's lab notes and not part of this repository). It looked at 1040
requirements and classed 676 as conforming, 246 as deviating, 34 as
missing, 67 as optional and absent and 15 as impossible to decide from the
documents at hand; most deviations were of low weight (a status code, a
timing constant), the weightiest concerned the parent role and rare key
events. Several of its findings have been fixed since and the reading has
not been repeated, so those numbers describe that day, not this branch.

## How it was tested

- **Host tests** (`cargo test -p zigbee`): the stack against a simulated
  air with a scripted coordinator, end devices and Green Power devices. The
  repository checks their line and region coverage against a baseline that
  may only rise and runs mutation testing over them. Their limit: the simulated peers were written by the
  same authors as the stack and share its reading of the specifications.
- **Emulator scenarios** (`cargo sims`): whole firmware images, instruction
  by instruction, on an emulated chip and a modelled radio, in networks of
  several devices.
- **Specification tests** (`cargo spec`): tests whose expected results are
  taken from clauses of the documents above, run against the firmware in the
  emulator. They exercise one device against scripted peers over an ideal
  radio; route selection by cost, lossy links, touchlink, Green Power
  proxying and the OTA transfer are outside what they see.
- **Hardware.** The repository's README states the status of the firmware
  that contains this stack: "experimental. Outglow runs on a real bulb in a
  real home network, but on one bulb so far. Expect bugs." Nothing more than
  that is known about the stack on real radios, and nothing about
  interoperability beyond that one network.
