The register of non-volatile records.

Everything the stack keeps across a reset is in these records. The stack
reads and writes them through [`Nv`]; where and how they are stored is the
HAL's business (see the [`hal`](crate::hal) guide for what the storage must
guarantee).

# The identifiers are a contract

The number of a variant (`NvItem::Network as u8` is 1) is the identifier the
HAL stores the record under. Devices in the field are updated over the air
and must find their network again afterwards, so:

- an identifier is never reused for another record and never renumbered;
  that is why the numbers of the proxy and child records are not contiguous
  — they were added at different times;
- the format of a record changes only in ways an older or newer firmware
  survives (see [Compatibility](#compatibility)).

`NvItem::MAX_ID` is the highest identifier of the core, 25 (`Bindings1`).
The identifiers the core does not use ([`NvItem::of`] is `None`) belong to
the application, as [`AppItem`] records; a store that sizes a table by the
identifiers has to cover the application's too, and on an end device the
core's 22, which a router never writes (the bulb's log is sized by the
core's 25, above the lamp's 24, `LightApp::TRANSITIONS`, and the product's
records 18 and 19; the sensor's by 25, a record an end device never writes). No record is longer than 160 octets.

# The records

All multi-octet values are little-endian.

| Id | Record | Version octet | Holds | Written |
|---|---|---|---|---|
| 1 | `Network` | 1 | channel, PAN id, short address, extended PAN id, update id, depth, parent; the network key with its sequence number, the alternate network key; the Trust Center's address, the Trust Center link key, a link key being verified and the state of that exchange | on joining; when the channel, PAN id, address or a key changes |
| 2 | `Counters` | none | two `u32`: the bounds of the outgoing NWK and APS frame counters | at every start; every 1024 secured frames, 4096 on a sleepy end device ([`counter_step`](crate::stack::counter_step)) |
| 3 | `Tables` | 2 | 8 group addresses; the first 8 bindings; the intervals and the reportable change (two octets each) of the first three default reports of the application (`Application::default_reports`; for the lamp On/Off, Level and colour temperature on endpoint 1), zeros for those it does not have; three octets of the application (`Application::tables_bytes`; the lamp's two option attributes and its on level); whether end devices may join | when one of them changes |
| 4, 13, 14 | `Children`, `Children1`, `Children2` | 1 | the end-device children that completed joining, 13 per record: EUI-64, short address, capability information, timeout | when a child joins, leaves or changes |
| 5 | *the lamp's* `LightApp::SCENES` | 3 | up to 8 scenes of the lamp | when a scene changes |
| 6, 8–11 | `Proxy0` … `Proxy4` | 2 | one Green Power proxy table entry each: the device's identifier, key, frame counter and sinks | when the entry changes |
| 7 | `OtaProgress` | 1 | the checkpoint of an OTA download: file version and size, position, parser state, running CRC. A single zero octet means "none" | every 4 KiB of image; when a download ends |
| 12 | `GpKeys` | 1 | the Green Power shared key, its type, and the link key | when a sink sets them |
| 15 | `Diagnostics` | 1 | a snapshot of the diagnostics counters | 30 min after start, then hourly, but on a sleepy end device with every `Counters` ([`snapshot_every_ms`](crate::stack::snapshot_every_ms)); at a start that was not a power-on; on leaving the network; before an OTA image is activated, on a sleepy end device |
| 16 | `Boot` | 1 | the number of starts and of watchdog resets | at every start |
| 17 | `Reports` | 1 | the first 11 reporting configurations made by Configure Reporting (endpoint, manufacturer flag, cluster, attribute, intervals, change) | when one is configured |
| 18 | *the product's* `zigbee_bulb::RECORD` | 1 | the BLE settings of the Outglow bulb (its BLE mode and window) | when written over ZCL |
| 19 | *the product's* `zigbee_sense::RECORD` | 3 | configuration and calibration of motion sensing; written only by a firmware with it | when calibration changes |
| 22 | `EndDevice` | 1 | an end device's parent: its short address (the key that ties the record to the parent of `Network`), its EUI-64, `nwkParentInformation`, the End Device Timeout asked for and the one agreed (`0xFF` none) | by an end device only, after a Timeout Response that changes one of them; never by a router |
| 23 | `Reports1` | 1 | the 12th to 22nd reporting configurations, in the format of `Reports`; written together with `Reports` (one atomic pair) only while there are more than 11, or to empty it once they are 11 or fewer again, so a node that never had more than 11 has no such record and an older firmware, which ignores it, reads the first 11 | when one is configured |
| 24 | *the lamp's* `LightApp::TRANSITIONS` | 1 | the transition attributes of Level Control: OnOffTransitionTime, OnTransitionTime, OffTransitionTime (`u16` each) and DefaultMoveRate (`u8`); none until one is written | when one is written over ZCL |
| 25 | `Bindings1` | 1 | the 9th to 16th bindings of a router, in the format of `Tables`; written together with `Tables` (one atomic pair) only while one of them is used, or to empty it once none is, so a node that never had more than 8 bindings has no such record and an older firmware, which ignores it, reads the first 8 | when a binding changes |

`NvItem::proxy(i)` and `NvItem::children(k)` map an index to the record of
that proxy entry or that third of the child table.

The records 5, 18 and 19 are the lamp's and the product's, not the core's:
they were in this register before the lamp became an [`Application`](crate::stack::Application), and keep their numbers
as [`AppItem`] records so that a bulb updated over the air keeps its scenes
and settings. 24 is the lamp's too, the first number above the core's when
it was added. They are not variants of `NvItem`, and the register does not
depend on the crate's features. Three octets of `Tables` are still the
application's ([`Application::tables_bytes`](crate::stack::Application::tables_bytes)).

An application reads and writes its records through `Cx::nv_load` and
`Cx::nv_store` with an [`AppItem`]; neither reaches a record of the core.

# Keys are stored in the clear

`Network`, `GpKeys` and the proxy records contain key material as it is used.
The stack does not encrypt its records. Protecting the storage (read-out
protection of the flash, a secure element) is up to the device.

# The frame counters

A device must never send a secured frame with a frame counter it has used
before with the same key; receivers drop such frames as replays. Storing the
counter after every frame would wear out flash, so the stack stores a
**bound**: it may use counters below the stored value without writing, and
when it reaches the bound it stores a new one
[`counter_step`](crate::stack::counter_step) higher (1024, 4096 on a sleepy
end device) first.

At every start the stack cannot know how far below the bound it got, so it
continues from the stored bound — skipping the rest of the block — and
stores the next bound at once. That is the NV write every construction
makes, and why the counters jump by up to a step at each reset. When the
HAL refuses that write ([`Nv::nv_ready`], [`Nv::nv_fits`]) no secured frame
goes out until it is made
([`Core::counters_held`](crate::stack::Core::counters_held)).

`Counters` is the one record that should survive
[`Nv::nv_erase`](Nv::nv_erase): the stack rewrites it immediately after
erasing, but a HAL that keeps it leaves no moment in which a power cut loses
the counters.

# On a battery

A sleepy end device writes its flash only when something changes that it
could not make again, never when its supply is too low for the flash, and
erases only in the housekeeping before a deep sleep (see the methods of
[`Nv`] in the [`hal`](crate::hal) guide). In its steady state, on a network
and polling its parent, that leaves two writers:

- `Counters`, with the `Diagnostics` snapshot in the same write: once per
  4096 secured frames. A MAC Data Request is not secured and takes no frame
  counter, so the polls cost nothing however often they come; a report every
  5 minutes is 288 secured frames a day, and with the end-device keep-alive
  and the occasional answer about 300: one write in 13 to 14 days.
- Writes on events: a binding, a reporting configuration, a group or a
  record of the application written over ZCL, a new key, address or channel,
  an OTA checkpoint every 4 KiB. None comes from the clock.

The test `nv_battery` of the crate has such a sensor (a report every 5
minutes, a poll every 7.5 s, 11 520 polls a day) spend a day of wakes on the
host simulator: 288 secured frames and no write but the bounds of the
counters it crosses (none in that day), with no erase inside a store.

Each `Counters` and `Diagnostics` pair takes 125 octets of the log (two
records of three octets of overhead, 8 and 111 octets of data). On the
firmware's log of two 4 KiB sectors, with about 400 octets of live records
after a compaction (`Network` 97 with its overhead, `Tables` about 140,
`Diagnostics` 114, `Counters` 11, `Boot` 8, the application's), the active
sector is three quarters full after about 21 pairs: some 10 months of a
sensor reporting every 5 minutes, after which the housekeeping before a
sleep compacts it (one sector erase). Before this policy the same sensor
wrote its snapshot every hour, 24 writes and 2 736 octets a day, and needed
a compaction about every day.

# Compatibility

What the code does today when it meets a record it did not write itself:

- Every record except `Counters` starts with a version octet. A record whose
  version the firmware does not know, or which is shorter than its fixed
  part, is treated as absent: the stack starts with the defaults for that
  record and overwrites it when it next stores. For `Network` "absent" means
  the device is on no network and will look for one.
- A newer firmware keeps reading the formats it replaced where a reader for
  them exists (the lamp's scenes version 2, motion sensing version 2).
- `Tables` was extended by appending: its last fields (the application's
  three octets, the permission for end devices to join) may be missing, and a
  record that ends before them loads with their defaults (the application
  is handed `None` for each missing octet), so the shorter
  record of an older firmware is still valid.

The rule for a change that follows from this: add fields at the end, or
raise the version and keep a reader for the previous one; never change the
meaning of an identifier. A firmware that cannot read the `Network` record of
its predecessor throws every updated device off its network.

There is no migration step and no version of the register as a whole.

# The end device's record

Zigbee R22 3.6.8 asks that an end device keep across a restart, besides
the network of `Network` (which already has the parent's short address and
the depth), its `nwkParentInformation`. `EndDevice` holds that, the
parent's EUI-64 and the End Device Timeout asked for and agreed (ED-12),
14 octets. It is written only when what it would hold changes (the stack
keeps the digest of what it stored), so the keep-alives of a parent that
answers alike, the polls and a restart write nothing; a write the HAL
refuses waits like `Network` does and is made at the next step that may.

At a start an end device reads it after `Network`. A record that is absent,
of another version, holds a timeout out of the enumeration or names another
parent than `Network` is not taken: the device starts with no parent
information and its parent's EUI-64 not known, which the first secured
frame of the parent tells it, and the network of `Network` stays. An older
firmware does not know the identifier and never reads it; the log of the
sensor keeps it through a compaction because the sensor's log is sized by
the core's highest identifier.

The incoming frame counter of the parent is not stored: after a cold start
it starts from 0 and is set by the first frame of the parent (R22 4.3.1.2
step 6 remembers it in RAM, a write per frame would wear the flash), which
leaves the frames the parent sent before the restart open to a replay until
the parent sends a newer one, as a router's neighbours are after its
restart. Across a deep sleep with the memory lost, the hibernation record
keeps it (`PWR-07`).
