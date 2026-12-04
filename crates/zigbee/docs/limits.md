The sizes of the stack's tables, in one place.

Every fixed-size table of the core takes its length from a constant of this
module; the modules that use them (`stack`, `gp`, `join`, `diag`,
`blackbox`, [`util`](crate::util)) re-export them under their old names.
A device chooses its sizes without editing the core.

# Where a value comes from

The tables that depend on the role have two values: one for a stack built
with the Cargo feature `router`, one without it. The router's are those the
bulb has always had, so its image, its RAM and its NV records stay byte for
byte the same.

| Constant | Table | With `router` | Without |
|---|---|---|---|
| `NEIGHBORS` | neighbour table | 16 | 0 |
| `HEARD` | routers an end device that listens keeps a frame counter for | 4 | 4 |
| `ROUTES` | routing table | 16 | 0 |
| `DISCOVERIES` | route discoveries in progress | 6 | 0 |
| `BTT` | broadcast transaction table | 80 | 9 |
| `HELD` | unicast frames held for a route | 10 | 0 |
| `BCAST` | broadcasts waiting to be relayed | 8 | 0 |
| `APS_DUPS` | APS duplicate rejection | 16 | 4 |
| `GROUPS` | group table (the entries of the record `Tables`; in RAM `GROUP_TABLE`, 0 without the feature `groups`) | 8 | 8 |
| `BINDINGS` | binding table (the first 8 in the record `Tables`, the rest in `Bindings1`) | 16 | 8 |
| `ADDR_MAP` | address map | 4 | 2 |
| `CHILDREN` | children (end devices) | 32 with `parent`, 0 without | 0 |
| `INDIRECT` | frames kept for children | 24 with `parent`, 0 without | 0 |
| `CANDIDATES` | parents found by a scan | 4 | 4 |
| `APS_ACKED` | frames of the application waiting for an APS acknowledgement | 2 with `zcl-client`, 0 without | 2 with `zcl-client`, 0 without |
| `MAX_TRANSFER` | octets of the largest fragmented transfer, the size of each fragmentation buffer (with `fragmentation`; more than one frame of 80) | 250 | 250 |

Without `router` the stack is an end device (CFG-16): it has no routing
table, no discoveries, no held frames and no broadcast queue (a build that
sets one of them above 0 stops), and the values of an end device: no
neighbour table of a router (ED-12: an end device keeps its parent in an
entry of its own, without the costs, the ages, the Link Status and the
delivery samples of a router's neighbour, and the incoming frame counters
of the last `HEARD` routers it heard directly when its receiver is on, Zigbee
R22 4.3.1.2 step 6; a sleepy end device takes secured frames from its parent
only and keeps none of them), 4 APS duplicates, 2 address map entries, and the 9 entries of the broadcast
transaction table BDB 3.0.1, 6.6 recommends for a node that is not a sleepy
end device.

Fixed, whatever the role (the features that drop the code drop the tables):
`INDIRECT_PER_CHILD` 4, `PROXIES` 5 (0 without the feature
`green-power-proxy`), `SINKS` 2, `SINK_GROUPS` 2, `GP_SEEN` 4, `GP_PENDING`
2, `EVENTS` 30, `LINK_FRAMES` 64, `RING` 64, `ROWS`
360; with the feature `zcl-client` `TRANSACTIONS` 4 (the
application's open client transactions, none without it) and
`CLIENT_ENDPOINTS` 4 (the endpoints it sends from). `PENDING_SHORTS` is derived: a short address for every child
and every frame kept, `CHILDREN + INDIRECT`.

# Setting a size for a build

The build script reads, for each of the sixteen sizes of the first table,
an environment variable `ZIGBEE_<NAME>` (`ZIGBEE_NEIGHBORS`,
`ZIGBEE_CHILDREN`, ...): a decimal number of entries from 0 to 255, the
most a ZDO management response counts in its octet. A variable that is set
replaces the role's value; one that is not leaves it. Cargo rebuilds the
stack when one of them changes. The sizes are the build's, so one image has
one stack with one set of sizes, and two sizes cannot be tested in one run
of the tests.

A consumer outside this repository sets them in its `.cargo/config.toml`:

```toml
[env]
ZIGBEE_BTT = "9"
ZIGBEE_CHILDREN = "0"
```

In this repository `cargo xtask build`, `test-profiles` and
`check-profiles` set them from the profile (`xtask/src/profiles.rs`) and
clear every other, so a variable left in the shell does not reach an image.
A profile has two lists: `limits` for every build of it, and
`image_limits`, added by `cargo xtask build` alone, for what its images
never use but its tests do. The bulb's profile sets `HEARD` to 0 in its
images only: a bulb is a router and never an end device (its HAL fixes the
role, [`Platform::ROLE`](crate::hal::Platform::ROLE)), so it never keeps a
router heard, while the tests of the end device that run in its profile
need two of them at least. `PENDING_SHORTS`, the pages of the
diagnostics and the number of child records follow from what is set.

# What holds them

Assertions at compile time, so a value that does not fit stops the build
with its reason:

- `NEIGHBORS` is at most 16 (a held frame marks the neighbours that relayed
  it in a `u16`) and a multiple of the four neighbours of a diagnostics page;
- groups, the first eight bindings and the three default reports fit the
  record `NvItem::Tables`, the bindings past them the record
  `NvItem::Bindings1`, the eight scenes the record `NvItem::Scenes`;
- `BINDINGS` is at most 16 (a report keeps the bindings it still owes in a
  `u16`);
- `PROXIES` is at most 5, the records `NvItem::proxy` hold;
- `INDIRECT` is at most 255, `CHILDREN` at most 32 (`parent`), the children
  fit three records; without the feature `parent` both are 0, and a build
  that sets either above 0 stops.

With the feature `profile-router-light` (the bulb) the sizes of its NV
records are pinned: 8 groups, 16 bindings (8 in `Tables`, 8 in
`Bindings1`), 3 default reports, 8 scenes, 32
children, 5 proxies, a `Tables` record of 135 octets. The records are read
by position, without counts, so another size would read a bulb's record
wrongly.
