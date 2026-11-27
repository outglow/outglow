The role a device plays in the network.

This page also holds the reference for the crate's Cargo features, because
role and features answer the same question: which parts of the stack does
this device need.

# The role today

A device states its role in [`NodeInfo::role`](crate::stack::NodeInfo):

- `Role::Router` — a router: it relays frames, takes part in route
  discovery, sends Link Status and may be the parent of end devices.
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
  traced as a parent link failure (the status 0x09 of 3.6.3.7.1). Counting
  such failures towards losing the parent is not done yet;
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
  air, so it tunnels nothing to a sink and answers no device. Its endpoint
  242 is still described and still takes the commands of a sink (entering
  commissioning mode, a response to send on), and the proxy's timers still
  run to end what those start; leaving the endpoint and the timers out of an
  end device is the `green-power-proxy` feature (CFG-13).

| Role | Mains powered | Capability information |
|---|---|---|
| `Router` | yes | `0x8E` |
| `Router` | no | `0x8A` |
| `EndDevice { rx_on_when_idle: true }` | yes | `0x8C` |
| `EndDevice { rx_on_when_idle: true }` | no | `0x88` |
| `EndDevice { rx_on_when_idle: false }` | yes | `0x84` |
| `EndDevice { rx_on_when_idle: false }` | no | `0x80` |

A stack given an end-device role still rebroadcasts the broadcasts of others,
and as a sleepy
device does not poll its parent after the association, so the network key it
is held never reaches it. Do not ship that. The rest of the end-device
behaviour (broadcasts through the parent, polling, keep-alive, parent loss,
sleep) is in progress.

# Cargo features

Declared in the crate's `Cargo.toml`. `default` is empty, on purpose: other
crates of a build may depend on this one too, and with a non-empty default
their dependency would switch code on in a device that did not ask for it.

**None of these features gates code yet.** They were declared ahead of the
code so that consumers can name what they use; a build with no feature and a
build with all of them contain the same stack. The column "will gate" is the
plan.

| Feature | Enables | Will gate |
|---|---|---|
| `router` | `green-power-proxy` | mesh routing, route discovery, Link Status, rebroadcasting |
| `parent` | `router` | end-device children, indirect (held) frames, their rejoin, `Parent_annce` |
| `green-power-proxy` | | the Green Power proxy (basic), endpoint 242 |
| `touchlink-target` | | the touchlink target (inter-PAN commissioning) |
| `touchlink-initiator` | | nothing: a reserved name, the stack has no touchlink initiator |
| `ota-client` | | the client of the OTA Upgrade cluster 0x0019 |
| `fragmentation` | | APS fragmentation, both directions |
| `groups` | | the group table, the APS group filter, the Groups cluster |
| `diagnostics` | | counters, the event log, the snapshot in NV |
| `blackbox` | `diagnostics` | the frame recorder |
| `sleepy` | | polling the parent and sleeping |
| `power-config` | | the Power Configuration cluster |
| `poll-control` | `sleepy` | the Poll Control cluster |

Features only add code. A stack with no feature is meant to become an end
device with its receiver always on; there is no `end-device` feature. `router`
enables `green-power-proxy` because a Zigbee 3.0 router has to be a Green
Power proxy (BDB 3.0.1 clause 6.10), not because the code needs it.

## Profiles

A profile is a feature that only enables others.

| Profile | Expands to | Meant for |
|---|---|---|
| `profile-end-device` | `groups` | a mains-powered end device, receiver always on |
| `profile-sleepy-sensor` | `sleepy`, `power-config`, `poll-control` | a battery sensor or switch |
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
