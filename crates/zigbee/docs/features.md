The role a device plays in the network.

This page also holds the reference for the crate's Cargo features, because
role and features answer the same question: which parts of the stack does
this device need.

# The role today

A device states its role in [`NodeInfo::role`](crate::stack::NodeInfo):

- `Role::Router` — a router: it relays frames, takes part in route
  discovery, sends Link Status and may be the parent of end devices. The
  variant exists only with the feature `router` (CFG-16): a stack built
  without it cannot be given the role, and [`Role::ROUTER`] says whether
  the build has one.
- `Role::EndDevice { rx_on_when_idle }` — an end device, with its receiver
  on while idle (`true`) or switched off between polls of its parent
  (`false`, a sleepy device).

**The router is implemented; of the end device, joining through
association with the receiver on.** On this branch the role changes:

- the capability information sent when associating and rejoining
  ([`capability`]),
- the logical type in the node descriptor,
- the parent asked to associate: of the beacons heard in a scan a router
  takes only those with room for routers, an end device only those with room
  for end devices ([`Beacon::room_for`]; R22 3.6.1.4.1, the Router capacity
  and End device capacity fields of Table 3-71 in 3.6.7). A parent that
  refuses the association is passed over for the next one heard;
- the duties of a parent and of a router, which an end device does not take
  up once it has its network key: it answers no Association Request, Data
  Request, Orphan Notification or Beacon Request (only a coordinator or a
  router that permits joining runs the parent procedure of 3.6.1.4.1), sends
  no Link Status and does not age its neighbours (3.6.3.4), hands no list
  of children to the radio and, started again with children in its table,
  sends no `Parent_annce` for them;
- what follows the join (BDB 3.0.1 clause 8.2): every node broadcasts
  `Mgmt_Permit_Joining_req` (step 14), but only a router opens itself for
  joining (step 15);
- the way out of its own unicasts: an end device hands every one to its
  parent as the next hop, whatever the destination and whoever else it
  hears (R22 3.6.3.3, where the routing address of an end device is its
  parent's and only a device with routing capacity looks in a routing
  table), with the discover-route field left set so that the parent may find
  a route. It asks for no route, holds no frame and tries no frame again
  above the MAC's own retries; a frame the parent does not acknowledge is
  given up at once, counted as a failed APS unicast when it is data and
  traced as a parent link failure (the status 0x09 of 3.6.3.7.1), one of
  the failures in a row after which it takes its parent for lost and
  rejoins (ED-09, [`bdb`](crate::stack::bdb), "Losing the parent");
- what it takes of the frames it receives: R22 3.6.2.2 gives relaying and
  route discovery to a coordinator and an operating router only, so an end
  device drops at once, counted as a frame that failed validation, a unicast
  for another device and a frame with the End Device Initiator bit set (step
  1 of the processing of that bit), and ignores the Route Request, Route
  Reply, Rejoin Request, Link Status and End Device Timeout Request it hears,
  secured or not. The Network Status addressed to it is taken as before,
  and as its routing table stays empty it removes no route;
- the Green Power proxy, which BDB 3.0.1 clause 6.10 asks of a coordinator
  and a router only: an end device takes no Green Power device frame off the
  air, so it tunnels nothing to a sink and answers no device. Built with
  the feature `green-power-proxy` (which `router` enables), an end device
  does not describe its endpoint 242 either (`Active_EP_rsp`,
  `Simple_Desc_rsp` and `Match_Desc_rsp` list the application's endpoints
  only, as without the feature) and drops the commands of a sink there,
  as a frame to an endpoint it does not have, so nothing starts the proxy's
  timers; built without it, the endpoint, the commands and the timers are
  gone from the code as well (CFG-13, below);
- broadcasts (R22 3.6.5). An end device sends each broadcast of its own,
  the `Device_annce` and the `Mgmt_Permit_Joining_req` among them, once, as
  a MAC unicast to its parent, which sends it on, and queues no
  retransmission and copies nothing for sleeping children. 3.6.5 says
  broadcasts do not use the MAC acknowledgement, but it also has an end
  device address the frame to its parent; the frame asks for the
  acknowledgement, as other stacks do, so that a lost `Device_annce` is
  seen (traced as a parent link failure, not counted as a failed unicast).
  Its leave of its own goes to its parent the same way (3.6.1.10.1). Of
  what it hears it takes only the broadcast addresses of its kind of device
  (Table 3-69): `0xFFFF` always, `0xFFFD` while its receiver is on while
  idle, `0xFFFC` never. It passes none on, copies none for children and
  notes no neighbour as relaying. An end device with its receiver on keeps
  the broadcast transaction table, for its own broadcasts too, so that a
  broadcast heard from two neighbours is delivered once and the parent's
  copy of its own is its echo; a sleepy one keeps none (3.6.5 does not ask
  it to), and duplicates from its parent are left to the parent's frame
  counter and the APS duplicate table. A sleepy end device hears only what
  its parent keeps for it, and its parent keeps only broadcasts to `0xFFFF`
  (3.6.5), for the time it holds an indirect frame, so it does not get the
  `Device_annce` of others, a Network Status about an address conflict
  (both `0xFFFD`), Link Status or Route Requests (`0xFFFC`), nor a
  broadcast to all it did not poll for in time. The table of broadcast
  transactions has the size of a router's (80) in every role;
- the end-device timeout (R22 3.6.10.2, 3.6.10.5, 3.4.11, 3.4.12). Once it
  has the network key after a join, and after every secured rejoin, to the
  same parent too, an end device sends its parent one End Device Timeout
  Request: the timeout of
  [`set_end_device_timeout`](crate::stack::Core::set_end_device_timeout)
  ([`EndDeviceTimeout`](crate::stack::EndDeviceTimeout), 256 minutes by default, the parent's own default),
  a configuration of 0, a radius of 1, both IEEE addresses (the parent's is
  left out only while it is not known) and the MAC acknowledgement. It waits
  `macResponseWaitTime` (500 ms) for the response of its parent, by MAC and
  NWK source; with SUCCESS it keeps the Parent Information in
  `nwkParentInformation`
  ([`parent_information`](crate::stack::Core::parent_information),
  [`end_device_timeout`](crate::stack::Core::end_device_timeout), the same
  on [`Cx`](crate::stack::Cx)), and any other status or no response leaves
  it 0 and the timeout not set. It asks once per join. While `nwkParentInformation` is not 0 every
  frame it starts has the End Device Initiator bit set (3.3.1.1.9); the
  value is set to 0 before an association, before a rejoin and on leaving
  (3.6.1.4.1, 3.6.1.4.2, 3.2.2.13, 3.6.1.10.4). It is not kept in NV yet,
  so a restart starts from 0 (3.6.8 says it should be kept), and a sleepy
  end device would have to poll for the response, which it does not yet;
- the keep-alive (R22 3.6.10.3, 3.6.10.4, 3.6.10.6, 3.6.10.8). With the
  timeout agreed, an end device, with its receiver on or not, keeps its
  place three times a timeout (a third of it, 3 333 ms for 10 s, by
  [`EndDeviceTimeout::ms`](crate::stack::EndDeviceTimeout::ms)), counted
  from the last keep-alive only, not from other frames: by a MAC Data
  Request from its short address while bit 0 of `nwkParentInformation`
  is set, otherwise by an End Device Timeout Request while bit 1 is,
  otherwise not at all. An acknowledged data poll or a SUCCESS response
  keeps its place for a whole timeout from then; a poll not acknowledged,
  or a request not acknowledged, unanswered within 500 ms or refused, is a
  parent link failure, counted in a row by
  [`parent_link_failures`](crate::stack::Core::parent_link_failures) (a busy
  channel is none; one the parent acknowledges, a frame or a poll, counts
  from 0 again). At the third failure in a row it takes its parent for lost
  and rejoins through a scan of its network (ED-09, [`bdb`](crate::stack::bdb), "Losing the parent"). When a whole
  timeout passes without a keep-alive taken, it takes its parent to have
  forgotten it
  ([`parent_may_have_forgotten`](crate::stack::Core::parent_may_have_forgotten)),
  goes on with its keep-alives, and drops the next frame it would send to
  start a secured rejoin with the same parent on its channel instead,
  without a scan, in `State::Rejoin`; frames during that rejoin are dropped
  too, and when the parent does not answer the scan follows, as after a
  cold start.
  After a restart the keep-alive is due at once, though without
  `nwkParentInformation` in NV it has no method to use yet. A sleepy end
  device wakes for its keep-alive as for any deadline; with the `sleepy`
  feature the keep-alive by data poll is one of its polls (below). An
  end device does not look for its network after 180 s of silence as a
  router does, since a sleepy one hears nothing between its wakes; the
  keep-alive and its local timeout have that role.
- **The configuration window** (ZCL-03, `sleepy`): after an association
  and after every rejoin a sleepy end device holds fast polling for
  [`Holder::Commissioning`](crate::stack::Holder::Commissioning) for
  3 minutes, so that the coordinator can interview, bind and configure
  it; every ZDO request and global ZCL command received in the window
  extends it to 15 s from then, up to 10 minutes after it opened (ZCL8
  3.16.3 configures an end device while it polls fast; 8.2.2.1.3 has a
  sleepy IAS Zone server poll at least every 7 s after joining). A device
  that listens has no window.
- **Polling the parent** (ED-08, `sleepy`): a sleepy end device asks its
  parent for what it holds with a MAC Data Request (R22 3.6.2.2: with
  macRxOnWhenIdle FALSE the NWK layer polls the parent through
  MLME-POLL.request; 3.2.2.24.3 NLME-SYNC.request) from its extended
  address before it has a short one (the Association Response) and from
  its short one after (the network key, every answer). It switches its
  receiver on for the poll and off again at once unless the acknowledgement
  carries the frame pending bit (R22 3.6.10.4 leaves the bit to IEEE
  802.15.4-2015, the indirect transmission of the MAC); then it listens for
  50 ms, the window, and takes the frame. A frame whose own MAC header has
  the pending bit set is followed by another poll at once; a window that
  ends without a frame closes the receiver and is counted
  ([`missed_frames`](crate::stack::Core::missed_frames)), with no extra
  poll. The polls come at the long interval of
  [`PollRate`](crate::stack::PollRate) (R22 2.5.4.5.5
  `:Config_NWK_indirectPollRate`) and at the short one while a
  [`Holder`](crate::stack::Holder) holds the device (the configuration
  window above among them) or while the core waits for an answer: the
  network key, a Rejoin Response (3.6.1.4.2 asks a device that does not
  listen to poll for it, more than once if it likes), an End Device
  Timeout Response, the exchange of the Trust Center link key, a
  fragmented message coming in (2.5.4.5.5: at least once every
  macTransactionPersistenceTime) until it is complete or its reassembly
  time of 6.4 s since the last block ends, a block going out until it is
  acknowledged or given up (with a first poll 100 ms after each block), a
  frame sent with an APS acknowledgement until it comes or the last retry
  ends (SEC-10) and an OTA request until its answer: the search for the
  server and the query, each Image Block Request and the Upgrade End
  Request, not the gaps between blocks nor a WAIT_FOR_DATA (ZCL-10, ZCL8
  11.8.2, 11.13.8.4; BDB 6.8: fast while
  waiting for a response, at least once every 3 s). The first poll for an
  answer comes 100 ms after its request, inside the 500 ms the device
  waits for an End Device Timeout Response. When the parent takes data
  polls as keep-alives (`nwkParentInformation` bit 0) every poll is one and
  puts the next keep-alive off: one clock for both. The receiver is
  switched only by the polling, on in the joining states (which listen as
  before) and off between the polls once on the network; the time of the
  last poll survives a deep sleep that loses the memory
  ([`HIBERNATE_MAX`](crate::stack::HIBERNATE_MAX)). A device that listens,
  and every device without the feature, sends a Data Request only for the
  association and for a keep-alive by data poll, and takes no octet for
  any of it. Not done: the pending bit of the acknowledgement of the
  device's own data frames (our parents set it only for a Data Request), a
  wait for the network key longer than the 5 s of a router. A poll the
  parent does not acknowledge is a parent link failure like a keep-alive
  (ED-09).
- **Leaving** (ED-10): an end device takes a Leave request (the request
  bit set), and a `Mgmt_Leave_req` about itself (the zero or its own IEEE
  address), only from its parent: from a frame addressed to its own
  network address, not to a broadcast address, that came with the parent's
  MAC source address (R22 3.6.1.10.3, steps 1 and 3, the same for both; a
  router does not look at the sender, step 2a). A Leave request of anyone
  else is dropped and traced (`RX_DROP` with `RX_NOT_FROM_PARENT`), and a
  `Mgmt_Leave_req` of anyone else, the coordinator's sent to it straight
  among them, is answered `NOT_AUTHORIZED` (2.4.4.4.5); the coordinator's
  routed through the parent comes with the parent's MAC address and is
  taken. It leaves in the next step, not 100 ms or 500 ms later as a router
  does, so that a sleepy one need not keep the time through a deep sleep:
  its own Leave (request and remove children 0, rejoin copied) goes as a
  MAC unicast to its parent (3.6.1.10.1), then with rejoin it forgets
  `nwkParentInformation` and rejoins through a scan of its network, as
  after losing its parent (the Leave of 3.6.10.4.1 by which a parent says
  it has forgotten the child; its own Leave goes out without the End
  Device Initiator bit, so that our parent does not answer it with
  another), and without rejoin it leaves the network (3.6.1.10.4: the
  network in NV, the NIB with `nwkParentInformation`, its keep-alive, the
  count of parent link failures). A Leave without the request bit from
  its parent, the parent leaving the network itself, is a lost parent:
  it rejoins through a scan at once, without waiting for three failures.
  A sleepy end device does not hear it (it goes to `0xFFFD`) and finds
  out by its polls (ED-09).
- **Addresses** (ED-11): an end device does not choose an address itself.
  A conflict on its own address (a frame for its address with another
  destination IEEE address, a broadcast from its address heard after
  `nwkNetworkBroadcastDeliveryTime`, a `Device_annce` of another device
  with its address, R22 3.6.1.9.2) is reported once, by a Network Status
  0x0D with its address to `0xFFFD` through its parent, unless it learned
  of it from such a Network Status (3.6.1.9.3), and then it rejoins to
  get a new address (3.6.1.9.3: an end device shall rejoin): it enters
  `State::Rejoin` and waits 2 s for its parent's unsolicited Rejoin
  Response (a parent informed of a conflict of its child shall pick it a
  new address and send one; our router does), polling for it when it
  sleeps, and when none comes rejoins through a scan of its network from
  its old address, the parent deciding the address. Conflicts of other
  addresses are not looked for (it keeps no tables a router keeps, and the
  report is a router's duty, 3.6.1.9.3), and a Rejoin Response for its
  address with another destination IEEE address while it rejoins is
  dropped, not taken for a conflict. Up, an end device takes an
  unsolicited Rejoin Response (3.6.1.4.2: "at any other time") only when
  it is secured, comes from its parent's MAC address with the parent's
  source IEEE address and its own destination IEEE address, has status 0
  and a valid new address: it takes the address for the radio and in NV,
  sends a `Device_annce` 50 to 250 ms later, as a router does after
  choosing one, and the application is told
  ([`Event::AddressChanged`](crate::stack::Event)). After a secured
  rejoin its `Device_annce` goes at once, before its End Device Timeout
  Request (3.6.1.9.2: before other messages); after a join by association
  it still goes 50 ms after the request. The `Device_annce` carries the
  capability of its role (the table below) and goes to `0xFFFD` through
  its parent (ED-04).

| Role | Mains powered | Capability information |
|---|---|---|
| `Router` | yes | `0x8E` |
| `Router` | no | `0x8A` |
| `EndDevice { rx_on_when_idle: true }` | yes | `0x8C` |
| `EndDevice { rx_on_when_idle: true }` | no | `0x88` |
| `EndDevice { rx_on_when_idle: false }` | yes | `0x84` |
| `EndDevice { rx_on_when_idle: false }` | no | `0x80` |

A stack given a sleepy end-device role without the `sleepy` feature does
not poll its parent after the association, so the network key it is held
never reaches it. Do not ship that. The rest of the end-device behaviour
(sleep) is in progress.

# Cargo features

Declared in the crate's `Cargo.toml`. `default` is empty, on purpose: other
crates of a build may depend on this one too, and with a non-empty default
their dependency would switch code on in a device that did not ask for it.

**Every feature but `touchlink-initiator` gates code now.** They were
declared ahead of the code so that consumers can name what they use.
`router` holds routing
(below) and sizes the tables, `parent` holds the role of a parent of end
devices (below), `green-power-proxy` holds the Green Power proxy (below),
`blackbox` holds the frame recorder (below), `fragmentation` the APS
fragmentation (below), `diagnostics` the counters, the event log and their
records (below), `ota-client` the OTA client, `touchlink-target` the
touchlink target and `groups` the group table (below), `sleepy` holds
the configuration window and the fast polling, `power-config` adds the
module [`power_config`](crate::stack::power_config) and `poll-control` the
module [`poll_control`](crate::stack::poll_control); `touchlink-initiator`
is a reserved name, and a build with it and one without contain the same
stack.

| Feature | Enables | Gates |
|---|---|---|
| `router` | `green-power-proxy` | gates (CFG-16): `Role::Router`, mesh routing, route discovery, frames held for a route, Link Status and the ageing of neighbours, rebroadcasting with passive acknowledgements, `Mgmt_Rtg` |
| `parent` | `router` | gates (CFG-15): end-device and router children, indirect (held) frames, their association, rejoin, timeout and ageing, `Parent_annce`, the children's NV records |
| `green-power-proxy` | | gates (CFG-13): the Green Power proxy (basic), endpoint 242, its timers and its six NV records |
| `touchlink-target` | | gates (CFG-09): the touchlink target (inter-PAN commissioning, BDB 3.0.1 clause 8.7), its transaction, the Touchlink Commissioning cluster 0x1000 of the lamp and bit 3 of `NODE_COMMISSIONING_CAPABILITY` |
| `touchlink-initiator` | | nothing: a reserved name, the stack has no touchlink initiator |
| `ota-client` | | gates (CFG-08): the client of the OTA Upgrade cluster 0x0019, its state, its timers and its record `OtaProgress`, and the output cluster 0x0019 of the lamp |
| `fragmentation` | | gates (CFG-11): APS fragmentation in both directions, its three buffers of 250 octets, and with it the size of the largest ASDU (250 octets, one frame of 80 without) |
| `groups` | | gates (CFG-12): the group table in RAM, so the frames to a group the APS filter delivers, and the Groups cluster 0x0004 of the lamp |
| `diagnostics` | | gates (CFG-14): the 46 counters, the event log, the copy in RAM for a restart, the records `Diagnostics` and `Boot`, the Diagnostics cluster 0x0B05 and the public readers of the counters |
| `blackbox` | `diagnostics` | gates (CFG-10): the frame recorder, its seven calls from the core and the manufacturer-specific attributes of its pages in the Diagnostics cluster |
| `sleepy` | | polling the parent and sleeping |
| `power-config` | | the Power Configuration cluster (ZCL-07): the module [`power_config`](crate::stack::power_config), which a battery application serves; the core holds none of its state, so without the feature nothing changes |
| `poll-control` | `sleepy`, `zcl-client` | the Poll Control cluster (ZCL-08): the module [`poll_control`](crate::stack::poll_control), which a sleepy application serves; it sets the core's poll rate and holds its fast polling, and sends its Check-in through [`Cx::send`](crate::stack::Cx::send), so it takes the polling and the sending; the core holds none of its state |
| `zcl-client` | | commands of the application in the client role ([`Cx::send`](crate::stack::Cx::send)) and the table of their transactions (ZCL-04, ZCL-05); without it the core keeps no table and refuses every send |
| `finding-binding` | | finding & binding as an initiator (SEC-13, BDB 3.0.1 8.5): the module [`finding_binding`](crate::stack::finding_binding), [`Mode::FindingBinding`](crate::stack::Mode::FindingBinding), the Identify Query, `Simple_Desc_req` and `IEEE_addr_req` it sends and their answers; with `groups` also `Mode::FindingBindingGroup` and the Add Group to each respondent. In no profile: in a network whose coordinator binds (zigbee2mqtt, ZHA) a sensor does not need it, a remote or a switch that controls lights directly does. Without it the core holds nothing of it; the binding table and the Identify server are there either way |
| `extra-default-reports` | | default reports past the three with entries of their own ([`Application::default_reports`](crate::stack::Application::default_reports)): each takes an entry of the configured reports from the start, and a stored `Reports` record replaces those entries at a start. In no profile: the battery devices of `zigbee-examples` turn it on. Without it an application gives three at most (a fourth panics at construction) and the core has none of the code; the `Tables` record is the same either way |

Features only add code. A stack with no feature is meant to become an end
device with its receiver always on; there is no `end-device` feature. `router`
enables `green-power-proxy` because a Zigbee 3.0 router has to be a Green
Power proxy (BDB 3.0.1 clause 6.10), not because the code needs it.

## Without `router`

The stack is an end device and nothing else: `Role` has only
`EndDevice`, so every question the core asks about the role
([`Role::routes`], [`Role::listens`]) is answered when it is compiled and
the branches of a router are not in the image. What routes is not
compiled; in its place `routing_off.rs` keeps the calls `net.rs` makes:

- a unicast goes to the parent (R22 3.6.3.3; the next hop is always
  `nwkParentInformation`'s parent), a broadcast too (3.6.5), and nothing
  waits for a route or a retry above the MAC;
- a frame for another address is dropped, a Route Request, Route Reply and
  Link Status are not taken, a broadcast is delivered and not passed on,
  and no Link Status is sent and no neighbour aged (3.6.3.4);
- `Mgmt_Rtg_req` is answered `NOT_SUPPORTED` (BDB 3.0.1 clause 6.6 does not
  ask for it);
- the routing table, the discoveries, the held frames and the broadcast
  queue are not in RAM, nor the record of each neighbour's Link Status; the
  neighbour table has 4 entries, the APS duplicate table 4 and the address
  map 2 ([`limits`](crate::stack::limits)).

The diagnostics keep their counters of routing (they stay 0) and their four
pages of neighbours (the pages past the table are empty). Without `router`
the Green Power proxy is there only when the build names
`green-power-proxy` itself, and then takes no device frame off the air (see
the role above).

## Without `green-power-proxy`

BDB 3.0.1 clause 6.10 asks the Green Power proxy basic of a coordinator and
a router, so `router` enables the feature and only an end device can be
built without it. What the proxy does is not compiled; in its place
`gp_off.rs` keeps the calls of the core:

- a Green Power device frame is not taken off the air, as by an end device
  with the feature (only a router hands it to the proxy): it goes on to the
  NWK layer, which refuses its protocol version, so nothing is tunnelled to
  a sink, no device is answered and nothing is sent at a set time
  (`transmit_at`);
- endpoint 242 is not described: `Active_EP_rsp` lists the application's
  endpoints only, `Simple_Desc_req` for 242 is answered `NOT_ACTIVE` and
  `Match_Desc_req` for the Green Power cluster finds nothing; a frame of a
  sink to endpoint 242 (commissioning mode, pairing, response, Proxy Table
  Request) is dropped unanswered, as a frame to an endpoint the device does
  not have;
- so nothing can set a deadline of the proxy, and it has no timers;
- a `Device_annce` with the IEEE address `0xFFFFFFFFFFFFFFFF` (a proxy
  announcing a Green Power alias) at the device's own address is still an
  address conflict, and the device takes another address, since a proxy
  elsewhere in the network may give a device that alias;
- the proxy table, the frames seen, the queue for devices and the
  notifications waiting are not in RAM (920 octets), and the constant
  `PROXIES` of [`limits`](crate::stack::limits) is 0;
- the records `NvItem::Proxy0` to `Proxy4` and `GpKeys` keep their numbers
  but are neither read nor written.

A device that ran an image with the feature and gets one without it leaves
its pairings in NV until it leaves the network (`nv_erase`); going back, the
image with the feature reads them again with the frame counters of the
devices. A counter only grows, so a stale entry can at most refuse frames
whose counter is not above the one it kept, and a pairing that no longer
holds is removed by its sink with a GP Pairing.

## Without `diagnostics`

ZCL rev. 8 clause 3.15 makes the Diagnostics cluster optional and BDB 3.0.1
does not ask for it. Without the feature `diag_off.rs` takes the place of
`diag.rs`:

- no counter is kept and no event logged: the calls of the core
  (`self.diag.add`, `log_event`, the hooks of the start, of each NV write
  and of the timers) do nothing. The firmware log of the feature `fwlog`
  still gets every event;
- nothing is copied to RAM for a restart (`RETAIN_MAX` is 0), and the
  records `NvItem::Diagnostics` and `NvItem::Boot` keep their numbers but
  are neither read nor written: a start writes the frame counters alone, a
  device that listens writes no hourly snapshot, and a sleepy end device
  (PWR-08) writes its counters without the snapshot. A device that goes
  back to an image with the feature reads the old snapshot as an older
  state of its counters;
- the application of the lamp does not list cluster 0x0B05; an application
  that lists it anyway gets an empty cluster from the core (only
  `ClusterRevision`, and its own manufacturer-specific attributes);
- `Core::resets`, `reset_cause`, `mac_counters`, `event`, `event_seq`,
  `last_signal`, `diag_counters`, `log_identify`
  and `keep_for_restart`, and the types
  `LoggedEvent`, `MacCounters`, `DIAG_COUNTERS_MAX` and
  `DIAG_EVENTS_LEN`, exist only with the feature. The firmware's BLE
  diagnostics read them, so its feature `ble` enables `zigbee/diagnostics`;
  `Cx::event`, `count`, `relays_lost` and `mac_retries_x100` stay and do
  nothing or answer 0, `Cx::uptime_s` still counts, and
  `Core::neighbor_counts` (the live neighbours, an end device's parent and
  the routers it heard among them) is in every build;
- what is not diagnostics stays in every image: the way to the radio
  (`Core::mac_transmit`) with the delivery samples the cost of a link is
  computed from (R22 3.6.3.1), the attempts of the last transmission, the
  nine counters of `Core::stats` (two of them answer `Mgmt_NWK_Update_req`)
  and the frame counters' writes (R22 4.3.4).

The seam of the NV writes of the diagnostics is `Core::store_counters_at_boot`
(the counters of a start, with the `Boot` record), `store_with_diagnostics`
(the counters of a sleepy end device, with the snapshot), `store_diagnostics`
and `diag_keep`, in `diag.rs` and `diag_off.rs`.

On the sleepy sensor (`cargo xtask build --profile sensor`): flash
91 004 -> 82 380 B, static RAM 5 788 -> 4 676 B, the stack's static
2 800 -> 2 176 B and the firmware's buffer for a restart
(`bulb_tc32::zb::RETAINED`) 484 -> 12 B. The bulb keeps the feature.

## Without `fragmentation`

BDB 3.0.1 clause 6.6 does not ask for fragmentation, and R22 2.2.4.1.1
allows it only when the other side is known to take it; the profiles of a
router have the feature, those of an end device do not. Without it
`frag_off.rs` takes the place of `frag.rs`:

- the largest ASDU the stack takes and sends is one APS frame,
  `SINGLE_MAX` of 80 octets, and the node descriptor says
  so in its Maximum Incoming and Outgoing Transfer Size (R22 2.3.2.3);
- a block of a fragmented transmission is neither delivered nor
  acknowledged, so its sender gives up after its retries (2.2.8.4.5 applies
  only where fragmentation is in use);
- a ZCL response, a report and an attribute value are built in a buffer
  of 80 octets ([`Long`](crate::util::Long)), so a response is cut to what
  one frame holds while it is built: Read Attributes takes whole records
  as long as they fit (a record that would overflow is taken back), and
  Discover Attributes and Discover Commands stop at the room left and say
  the discovery is not complete. A payload that still does not fit one
  frame (an APS-secured answer to the Trust Center longer than 63 octets)
  is dropped and counted as a failed APS unicast;
- the three buffers of 250 octets (the transfer coming in, the one going
  out and the next one) are not in RAM: `Frag` has no size (820 octets on
  the chip with the feature, the router's; without the feature `router`
  the next transfer has no buffer and a second long answer while one goes
  out is dropped and counted, 548 octets).

With the feature the largest transfer is `MAX_TRANSFER`, 250 octets,
settable by `ZIGBEE_MAX_TRANSFER` (its three buffers and the node
descriptor follow it). The polls of a sleeping end device during a transfer
are fast, and the core asserts at compile time that the default short
period and the first poll after a block (500 + 100 ms) come before
apscAckWaitDuration (1.6 s), after which the sender sends the block again.
A node sends fragments to any unicast destination without reading its node
descriptor first, as before.

On the sleepy sensor (`cargo xtask build --profile sensor`): flash
93 004 -> 89 892 B, static RAM 6 596 -> 5 780 B, the stack's static
3 608 -> 2 792 B. The bulb keeps the feature and its image is the same.

A coordinator that read the node descriptor of an image with the feature
and then meets one without it may still send fragments that are never
answered; changing the feature in a product needs a new interview, as a
new model does.

## Without `ota-client`

ZCL rev. 8 chapter 11 makes the OTA Upgrade cluster optional and BDB 3.0.1
asks it of no role; a device without it cannot be updated over Zigbee, which
is the product's choice, so no profile of a sensor has the feature and
`profile-router-light` has it. `ota_off.rs` takes the place of `ota.rs`:

- the lamp's endpoint lists no output cluster, so its `Simple_Desc_rsp`
  announces no client of 0x0019 (R22 2.3.2.5); an application that lists
  0x0019 among its output clusters itself gets no client of the core either;
- an Image Notify and every other cluster-specific frame of a server of
  the OTA cluster is dropped without an answer, a Default Response
  included, as with the feature outside a transaction; its global frames
  are answered as those to any client side (the `Application` page,
  "Commands"): a Read Attributes of the client too is `UNSUP_COMMAND`
  where an application lists 0x0019 among its output clusters and
  `UNSUPPORTED_CLUSTER` where none does; a `Match_Desc_rsp` finds no
  server;
- nothing is queried, downloaded or activated: `Hal::ota_begin` and
  `ota_activate` are never called, the state is always `Idle` (so the
  firmware's staging area is always free and `sense` never waits for a
  download), there is no deadline of the client, and the time of its next
  query is 0 in a hibernation record, which has none of the client's 61
  octets either;
- the client's state is not in RAM (72 octets, and 28 more with `sleepy`
  for a policy the product chose) and the record
  `NvItem::OtaProgress` keeps its number but is neither read nor written. A
  record left by an image with the feature stays until `nv_erase`; an
  image with it uses the progress again only for the same file (version
  and size), so going back is safe.

On the sleepy sensor (`cargo xtask build --profile sensor`): flash
78 076 -> 74 292 B, static RAM 4 564 -> 4 500 B, the stack's static
2 064 -> 2 000 B (measured with the other two features of this page gone too).

## The OTA client of a sleepy end device

With `ota-client` and `sleepy` together (ZCL-10) a sleeping end device
downloads through its parent at the pace of an
[`OtaPolicy`](crate::stack::OtaPolicy): [`OtaPolicy::SLEEPY`](crate::stack::OtaPolicy::SLEEPY)
unless [`Stack::set_ota_policy`](crate::stack::Stack::set_ota_policy)
chose another. The lamp keeps [`OtaPolicy::MAINS`](crate::stack::OtaPolicy::MAINS),
its download as it always was: blocks of 48 octets, the next asked for as
the answer comes, Image Block Requests with field control 0x00.

- Each request is a deadline: the next block is due the policy's gap or the
  server's MinimumBlockPeriod after the request before it, whichever is
  longer (ZCL8 11.13.6.2.8), and the device sleeps until then. It polls
  fast only while a request waits for its answer, with the first poll
  100 ms after the request; with a parent that holds the answer at once a
  block costs one request and one poll (`tests/ota_sleepy.rs`).
- A WAIT_FOR_DATA is waited for at least to its RequestTime (11.13.8.2.8);
  its MinimumBlockPeriod field is the attribute's value for the rest of
  the download, its absence 0 (11.13.8.2.9). Equal times and no period
  ask again at once (11.13.8.4); the 1 s the client used to wait at least
  is gone, for the lamp too.
- After `burst_blocks` blocks the device rests `burst_rest_ms`, storing
  its place in the file first if the rest is 10 s or longer. The
  application is asked (`Application::ota_allowed`) before the download
  and before each burst; refused on the way, the client stores its place,
  sends no Upgrade End Request and asks the server again an hour later.
- No block is asked for, and no block that comes is written, while
  `Nv::nv_ready` is false (PWR-08: the sensor's `FlashSupply`); the
  client asks again a minute later. The checkpoints of `NvItem::OtaProgress`
  go through the same gate as every record (`nv_fits`, `nv_ready`).
- A deep sleep that loses the memory of the stack keeps the download in the
  hibernation record (61 octets of [`HIBERNATE_MAX`](crate::stack::HIBERNATE_MAX)), so it goes on at the block
  it was at without a write to NV; a power cut resumes from the last
  checkpoint, as before.
- The client answers Read Attributes of the server for UpgradeServerID,
  FileOffset, CurrentFileVersion, ImageUpgradeStatus, ManufacturerID and
  ImageTypeID (the node's manufacturer code and OTA image type, those of
  its Query Next Image Request), ClusterRevision (4),
  and MinimumBlockPeriod with a policy that has the attribute (Table 11-10;
  audit OT-O2), with the lamp too.

Not done: the first query is not moved to a wake that happens anyway, the
policy has no fast-poll limit of its own beyond the core's, and Image Page
Request (11.13.7) is not used.

The sensor of this repository (`crates/bulb-tc32`, profile `sensor`) is
built without the client: the firmware's feature `sensor-ota` adds it (the
output cluster 0x0019 and `zigbee/ota-client`), but the LILYGO T-Zigbee's
flash layout has no staging area yet (`BARE_512K`), so such an image finds
no room for a download until the board has a second image bank.

## Without `touchlink-target`

BDB 3.0.1 clause 6.5 makes touchlink optional (a node that has it is an
initiator, a target or both); `profile-router-light` has the target, no
other profile has it. `touchlink_off.rs` takes the place of
`touchlink.rs`:

- a frame of the inter-PAN kind is still told apart in `net.rs` and then
  dropped: no Scan Response, Device Information, Identify, Reset to Factory
  New, Network Start or Join is answered, in any state, so nothing can give
  the device a network through touchlink and the scan of a join never waits
  for a transaction (`Transaction` is uninhabited, `Option<Transaction>`
  has no size: 32 octets of RAM less);
- the lamp's endpoint lists no Touchlink Commissioning cluster (0x1000), so
  neither its ClusterRevision nor the utility commands 0x41 and 0x42 are
  served, and bit 3 of `NODE_COMMISSIONING_CAPABILITY` (BDB 3.0.1 Table 5)
  is 0;
- `NodeInfo::touchlink_master_key` stays, so that firmware builds either
  way, and is not read; the key index 4 of the build
  (`TOUCHLINK_MASTER_KEY`) does nothing without the feature.

On the sleepy sensor: flash 78 444 -> 74 292 B, static RAM 4 532 -> 4 500 B
(the network-key decryption and the frames of the target).

## Without `groups`

BDB 3.0.1 clause 6.6 asks group addressing of every node that can be the
target of an application transaction and is not a sleepy end device, so
every profile but `profile-sleepy-sensor` has the feature. Without it the
group table has no entry in RAM (`limits::GROUP_TABLE` is 0, `GROUPS` stays
8):

- a frame addressed to a group is not delivered to any endpoint (R22
  2.2.8.3: only members of the group get it);
- the lamp's endpoint lists no Groups cluster (0x0004), so Add Group and
  the other commands are answered `UNSUPPORTED_CLUSTER`; scenes are kept for
  group 0 only;
- [`Cx`](crate::stack::Cx)'s group methods see an empty table: no group,
  none free, `group_add` answers `INSUFFICIENT_SPACE`;
- the record `Tables` keeps its layout of 135 octets: 8 empty groups are
  written, and the groups read are skipped. A record of an image with the
  feature read by one without it loses its groups at the next write of
  the tables; an image with the feature reads a record written without it
  as one without groups.

On the sleepy sensor the gain is small: flash 74 380 -> 74 292 B, static
RAM 4 516 -> 4 500 B.

## Without `blackbox`

The black box records into memory the HAL lends, so a device has two ways
to go without it:

- **built with the feature, the HAL has no box**: its
  `BlackBoxStore` part is `Absent` or `black_box` returns `None`. The
  recorder's code is in the image, the stack asks for the box at each frame
  sent, each unicast's outcome, each row and each page read, finds none and
  records nothing; a frame is classified only once a box is there, so the
  cost per frame is one call to the HAL. The pages read as empty octet
  strings;
- **built without the feature**: `blackbox_off.rs` takes the place of
  `blackbox.rs`. [`BlackBox`](crate::BlackBox) is a type of no size with
  its constant `EMPTY`, so a HAL that keeps a box compiles in both builds
  and its `static` takes no RAM; the core's seven calls do nothing, there
  is no deadline for a row, and the Diagnostics cluster has no attribute
  `0x6000` and on: a read is answered `UNSUPPORTED_ATTRIBUTE`. The other
  diagnostics stay (the feature `diagnostics` is separate; `blackbox`
  enables it because a row is made of its counters).

Measured on the sleepy sensor (`cargo xtask build --profile sensor`, the
firmware's HAL as it is): with the feature and the HAL's box 96 396 B of
flash and 12 148 B of static RAM (the box a `static` of 5 548 B); with the
feature and the HAL without a box (`Absent`) 93 052 B of flash, the RAM the
same while the firmware keeps its `static`; without the feature 93 004 B of
flash and 6 596 B of static RAM. Of the 3 392 B the recorder took, 3 344 B
go with the HAL's box alone; the feature takes the last 48 B and the RAM
whatever the firmware declares. The bulb (`profile-router-light`) keeps
the feature and its box.

## Without `parent`

The core has no children (R22 3.5.2, Table 3-58: `nwkMaxChildren` may be
0): no child table, no frames kept for children, no list of them for the
radio, and the constants `CHILDREN` and `INDIRECT` of
[`limits`](crate::stack::limits) are 0, so a radio driver that sizes its
tables by them has none either. What a parent does is not compiled; in its
place `parent_off.rs` answers every question about a child with none, so:

- the beacon of a router says it has room for neither routers nor end
  devices (R22 3.6.7) and `Mgmt_Permit_Joining_req` opens nothing, though a
  router still passes the broadcast on;
- an Association Request, a Data Request, an Orphan Notification, a Rejoin
  Request and an End Device Timeout Request of another device are not
  answered (3.6.1.4.1, 3.6.1.4.2 and 3.6.10 are duties of a device with
  room), and a frame from an end device that takes the device for its
  parent is dropped without telling it to rejoin;
- a Tunnel, an Update Device and a Remove Device of a child do not occur;
  a Remove Device naming the device itself still makes it leave;
- `Parent_annce` is neither sent nor answered, `Mgmt_Lqi` lists the
  neighbours only and the address requests answer for the device itself;
- the records `NvItem::Children`, `Children1` and `Children2` keep their
  numbers but are neither read nor written; the byte "allow end devices" of
  `NvItem::Tables` is written as 1, its default, and not read, so the record
  keeps its 135 octets ([`Core::allows_children`](crate::stack::Core::allows_children)
  is `true`, [`Core::child_count`](crate::stack::Core::child_count) 0).

A device that ran an image with `parent` and gets one without it orphans its
children, which find another parent when it no longer answers; going back,
the image with the feature reads the old records and the children age out
after their timeouts.

## Profiles

A profile is a feature that only enables others.

| Profile | Expands to | Meant for |
|---|---|---|
| `profile-end-device` | `groups`, `zcl-client` | a mains-powered end device, receiver always on |
| `profile-sleepy-sensor` | `sleepy`, `power-config`, `poll-control`, `zcl-client` | a battery sensor or switch |
| `profile-router` | `router`, `parent`, `green-power-proxy`, `groups`, `fragmentation` | a mains-powered router |
| `profile-router-light` | `profile-router`, `touchlink-target`, `ota-client`, `diagnostics`, `blackbox` | the Outglow bulb as it is today |

The firmware in this repository builds the crate with `profile-router-light`
and so do the crate's tests.

The motion sensing of the Outglow bulb is not a feature of this crate: it
is an application around the lamp in the crate `zigbee-sense`, which the
firmware adds with its own `sense` feature. It reaches the radio through
[`Application::raw_frame`](crate::stack::Application::raw_frame),
[`Cx::transmit_raw`](crate::stack::Cx::transmit_raw) and
[`ExtraPanRadio`](crate::hal::ExtraPanRadio), which are in every build.
