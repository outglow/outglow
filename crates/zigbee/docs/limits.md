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
| `NEIGHBORS` | neighbour table | 16 | 16 |
| `ROUTES` | routing table | 16 | 16 |
| `DISCOVERIES` | route discoveries in progress | 6 | 6 |
| `BTT` | broadcast transaction table | 80 | 9 |
| `HELD` | unicast frames held for a route | 10 | 10 |
| `BCAST` | broadcasts waiting to be relayed | 8 | 8 |
| `APS_DUPS` | APS duplicate rejection | 16 | 16 |
| `GROUPS` | group table | 8 | 8 |
| `BINDINGS` | binding table | 8 | 8 |
| `ADDR_MAP` | address map | 4 | 4 |
| `CHILDREN` | children (end devices) | 32 with `parent`, 0 without | 0 |
| `INDIRECT` | frames kept for children | 24 with `parent`, 0 without | 0 |
| `CANDIDATES` | parents found by a scan | 4 | 4 |

Without `router` the stack is still the router of today: the feature gates
no code yet. So only the broadcast transaction table is smaller, to the 9
entries BDB 3.0.1, 6.6 recommends for a node that is not a sleepy end
device. The others keep the router's values until the end-device role has
code of its own: the diagnostics list exactly four pages of four
neighbours and the black box keeps a row per neighbour, and the tests of
the code shared by every role fill the address map and the APS duplicate
table. The values proposed for an end device (4 neighbours, 4 APS
duplicates, 2 address map entries) are to be set with that code.

Fixed, whatever the role (the features that drop the code drop the tables):
`INDIRECT_PER_CHILD` 4, `PROXIES` 5, `SINKS` 2, `SINK_GROUPS` 2, `GP_SEEN`
4, `GP_PENDING` 2, `MAX_TRANSFER` 250, `EVENTS` 30, `LINK_FRAMES` 64, `RING`
64, `ROWS` 360. `PENDING_SHORTS` is derived: a short address for every child
and every frame kept, `CHILDREN + INDIRECT`.

# Setting a size for a build

The build script reads, for each of the thirteen tables of the first table,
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
clear every other, so a variable left in the shell does not reach an image;
the bulb's profile sets none. `PENDING_SHORTS`, the pages of the
diagnostics and the number of child records follow from what is set.

# What holds them

Assertions at compile time, so a value that does not fit stops the build
with its reason:

- `NEIGHBORS` is at most 16 (a held frame marks the neighbours that relayed
  it in a `u16`) and a multiple of the four neighbours of a diagnostics page;
- groups, bindings and the three default reports fit the record
  `NvItem::Tables`, the eight scenes the record `NvItem::Scenes`;
- `PROXIES` is at most 5, the records `NvItem::proxy` hold;
- `INDIRECT` is at most 255, `CHILDREN` at most 32 (`parent`), the children
  fit three records; without the feature `parent` both are 0, and a build
  that sets either above 0 stops.

With the feature `profile-router-light` (the bulb) the sizes of its NV
records are pinned: 8 groups, 8 bindings, 3 default reports, 8 scenes, 32
children, 5 proxies, a `Tables` record of 135 octets. The records are read
by position, without counts, so another size would read a bulb's record
wrongly.
