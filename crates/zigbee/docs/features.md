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

**Only the router is implemented.** On this branch the role changes what the
device *says* and nothing of what it *does*:

- the capability information sent when associating and rejoining
  ([`capability`]), and
- the logical type in the node descriptor.

| Role | Mains powered | Capability information |
|---|---|---|
| `Router` | yes | `0x8E` |
| `Router` | no | `0x8A` |
| `EndDevice { rx_on_when_idle: true }` | yes | `0x8C` |
| `EndDevice { rx_on_when_idle: true }` | no | `0x88` |
| `EndDevice { rx_on_when_idle: false }` | yes | `0x84` |
| `EndDevice { rx_on_when_idle: false }` | no | `0x80` |

A stack given an end-device role still routes, rebroadcasts, sends Link
Status and accepts children, while telling the network it is an end device.
Do not ship that. The end-device behaviour (all traffic through one parent,
polling, keep-alive, parent loss, sleep) is in progress.

# Cargo features

Declared in the crate's `Cargo.toml`. `default` is empty, on purpose: other
crates of a build may depend on this one too, and with a non-empty default
their dependency would switch code on in a device that did not ask for it.

**None of these features gates code yet.** They were declared ahead of the
code so that consumers can name what they use; a build with no feature and a
build with all of them contain the same stack. The column "will gate" is the
plan. The one exception is `sense`, at the end.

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
(plus `sense` when the firmware's own `sense` feature is on), and so do the
crate's tests.

## `sense`

`sense` is the one feature with code behind it. It is a function of the
Outglow product (motion sensing from the signal strength of frames between
bulbs) that still lives in this crate. With it:

- the crate depends on the `sense` crate;
- [`Hal`](crate::hal::Hal) additionally requires `hal::SenseRadio`;
- [`NodeInfo`](crate::stack::NodeInfo) and [`Identity`](crate::stack::Identity)
  have one more field, `sense`, which switches the function on for a device;
- the lamp has one more record of its own, 19
  (`SENSE_RECORD`), and
  [`LightApp::NV_LAST`](crate::stack::LightApp::NV_LAST) is one higher; the
  core's register [`NvItem`](crate::hal::NvItem) is the same with and
  without the feature.

Because it changes public types, a HAL, a `NodeInfo` or an `Identity` written without the
feature does not compile with it, and the other way round. It is due to move
out of the stack.
