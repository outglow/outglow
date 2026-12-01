The hardware abstraction: what a device must provide for the stack to run.

This is the porting guide. The stack owns no hardware. Everything it needs
from the chip — a clock, a radio, non-volatile storage — it asks of one value
that implements the traits of this module. The stack calls the HAL; the HAL
never calls the stack.

The contracts below are what the stack code relies on. Where the one real
implementation in the repository (the TLSR8258 driver in `crates/bulb-tc32`)
is quoted, it is quoted as an example of numbers that are known to work, not
as a requirement.

# The parts

| Trait | What it is | Needed by |
|---|---|---|
| [`Clock`](hal::Clock) | milliseconds since some start | every device |
| [`Entropy`](hal::Entropy) | random numbers | every device |
| [`Radio`](hal::Radio) | the 802.15.4 transceiver with its lower MAC | every device |
| [`ParentRadio`](hal::ParentRadio) | the frame-pending bit of the ACKs sent to children | a router that accepts end-device children |
| [`TimedRadio`](hal::TimedRadio) | a transmission at a given microsecond | a Green Power proxy |
| [`NoiseRadio`](hal::NoiseRadio) | the noise floor | diagnostics |
| [`SleepyRadio`](hal::SleepyRadio) | the receiver switched on and off | a sleepy end device |
| [`ExtraPanRadio`](hal::ExtraPanRadio) | broadcasts of one more PAN past the receive filter | an application that listens to another network ([`Application::raw_frame`](crate::stack::Application::raw_frame)) |
| [`Nv`](hal::Nv) | non-volatile records | every device |
| [`OtaStorage`](hal::OtaStorage) | where a downloaded image goes | the OTA client |
| [`Platform`](hal::Platform) | reset cause, counters, an optional AES engine, tracing | every device |
| [`Retain`](hal::Retain) | memory that survives a warm reset, and a deep sleep | diagnostics, a sleepy end device whose deep sleep loses memory |
| [`BlackBoxStore`](hal::BlackBoxStore) | the memory of the frame recorder | the black box |
| [`ZclObserver`](hal::ZclObserver) | a tap on received ZCL frames | optional observer |

[`Hal`](hal::Hal) is the sum of the parts. A device implements the five that
every device needs (`Clock`, `Entropy`, `Radio`, `Nv`, `Platform`) and says of
each of the others, in its `impl Hal`, whether it has it:
[`Present`](hal::Present) when it implements the part's trait,
[`Absent`](hal::Absent) when it does not. A part it lacks is then visible in its
type and needs no empty bodies; what the stack does without it is in
[`part`](hal::part). An end device has none of the router's parts
(`ParentRadio`, `TimedRadio`); the minimal example at the end has none of the
optional parts at all.

All methods take `&mut self` and are called from the context that calls
[`Stack::step`](crate::Stack::step) or `zigbee_light::LightStackExt::poll` (or the constructor). The stack is not
re-entrant and has no interrupt entry points: whatever the radio does in an
interrupt handler (receiving, acknowledging) is the HAL's own business, and
the HAL hands the results over when the stack asks.

# Clock

[`Clock::now_ms`](hal::Clock::now_ms) returns a millisecond count. The contract:

- **Monotonic, free-running, wrapping, through sleep.** The count advances at
  the real rate also while the chip sleeps, never jumps backwards and wraps
  from `u32::MAX` to 0 naturally (after 49.7 days). It must not saturate and
  must not be reset while the stack lives. After a wake-up from a sleep of
  any length below 2³¹ ms it may jump forward by that length at once.
- **Resolution and error.** One millisecond. The error relative to real time
  is the platform's (a crystal: tens of ppm; an RC oscillator: up to percents
  until calibrated); the stack makes no allowance for it, so a device that
  sleeps on a slow clock and must poll its parent in time keeps its own
  margin (see the risks of PWR-03).
- **How the stack compares times.** A deadline is a `u32` and "is it due" is
  [`util::due`](crate::util::due), `now.wrapping_sub(at) as i32 >= 0`, correct as long as no
  deadline is set 2³¹ ms (24.8 days) or more ahead; the longest the stack sets
  is 20 days (an OTA server asking the client to wait). "More than X has
  passed since" is [`util::elapsed`](crate::util::elapsed), right across the whole range.
  [`next_deadline`](crate::Stack::next_deadline) is never more than
  [`MAX_SLEEP_MS`](crate::stack::MAX_SLEEP_MS) ahead, so a device that wakes for it sees every
  half of the range. The timers that run only on a network are brought back
  into their range when the stack is up again and at every retry of a join,
  so a long time off the network does not put them on the wrong side of
  the wrap (an OTA wait of up to 20 days is told from one gone by as long as
  the stack has been called within the last 29 days).
- **The starting value is free.** The stack only uses differences. The value
  at construction is remembered as the start of the up-time. A start without
  RAM (a cold start, also after a deep sleep that lost it) may continue the
  count of a timer that survived or start from anything: the stack assumes
  neither. What it restores from NV it restarts from the moment of the start:
  the first OTA query 30 s later, the periodic reports and the snapshot of
  the diagnostics counted from then, the silence of every child counted from
  then; none of these is kept across a start. The exception is a start of
  [`ResetCause::Wake`](hal::ResetCause::Wake) from a hibernation record
  ([`Retain::hibernate`](hal::Retain::hibernate)), which keeps such times:
  a platform that wakes so must keep the count going through the sleep.
- **Cheap.** `now_ms` is called many times per `step` or `poll`.
- **The microsecond times are another clock.** [`RxMeta::end_us`](hal::RxMeta::end_us) and
  [`TimedRadio::transmit_at`](hal::TimedRadio::transmit_at) count the radio's own timer (the
  TLSR8258's 16 MHz system timer, which wraps after 268 s and stands still
  in suspend); they serve only the Green Power proxy's answer 20 ms after a
  frame, a router's work, and are not to be compared with `now_ms`.

# Entropy

[`Entropy::random`](hal::Entropy::random) returns 32 random bits. The stack uses them for the
initial sequence numbers, for jitter (retries, Link Status, beacons, route
requests), for the short addresses it hands to joining children, and for the
PAN identifiers of a touchlink-started network. On this branch no key
material is drawn from it. Two devices that start with the same sequence of
values will collide on the air more often than chance, so seed it from
something that differs per device and per start.

# Radio

The stack builds and parses whole MAC frames; the HAL moves them. "MPDU"
below is the MAC frame **without the two FCS octets**: the HAL (or the
transceiver) appends the FCS on transmission, checks it on reception and
drops frames that fail.

## Addresses and filter

- [`Radio::ieee`](hal::Radio::ieee) returns the device's EUI-64 as a number; the stack writes
  it to frames least significant octet first. It is read once, when the stack
  is constructed.
- [`Radio::set_channel`](hal::Radio::set_channel) tunes to an 802.15.4 channel of the 2.4 GHz band,
  11 to 26. It is called while scanning (every 140 ms), on joining and on a
  channel change, and it must leave the receiver listening on the new channel.
- [`Radio::set_filter`](hal::Radio::set_filter) gives the PAN identifier and the short address the
  receiver answers to. Both are `0xFFFF` while the device is on no network.
  Together with the EUI-64 they decide which frames the HAL acknowledges.

## Receiving

[`Radio::receive`](hal::Radio::receive) takes the next received frame out of the HAL's queue, or
returns `None` when there is none. The stack calls it up to four times per
`step` or `poll` and stops at the first `None` (or earlier when the
application is not [`ready`](crate::stack::Application::ready)).

The HAL is expected to have done, before the frame is handed over:

1. **Reception without the stack.** Frames arrive at any time, also while the
   stack is busy; the HAL queues them (the TLSR8258 driver keeps 16 slots,
   filled from the radio interrupt). A frame that does not fit the queue is
   dropped and not acknowledged; count it in
   [`HalCounters::rx_queue_full`](hal::HalCounters::rx_queue_full).
2. **FCS check**, and the FCS removed.
3. **Address filtering.** Pass beacons, and data and command frames whose
   destination PAN is the filter's or `0xFFFF` and whose destination is the
   short address of the filter, the broadcast address `0xFFFF`, or the
   device's EUI-64. The stack checks the destination of network frames again,
   so a filter that passes too much costs time, not correctness; a filter
   that passes too little loses beacons (needed to join), broadcast
   inter-PAN frames (touchlink) and Green Power frames.
4. **The acknowledgement.** A unicast frame addressed to this device with the
   acknowledge-request bit set must be acknowledged by the HAL within the
   turnaround time of IEEE 802.15.4 (the driver starts the ACK 160 µs after
   the end of the frame and gives up if it is more than 600 µs late). The
   stack never builds or sees ACK frames.

[`RxMeta`](hal::RxMeta) describes the frame:

- `len`: the length of the MPDU in `buf` (an MPDU without FCS is at most 125
  octets). A length beyond the buffer makes the stack drop the frame.
- `lqi`: link quality 0 to 255, higher is better. The stack turns it into a
  link cost with fixed thresholds (119 and above is the best cost, below 46
  the worst) and uses it to choose a parent; touchlink requires 164. A radio
  that only measures signal strength must map it onto this scale; the driver
  maps −99 dBm … −15 dBm linearly onto 0 … 255.
- `rssi`: the signal strength in dBm, for diagnostics.
- `end_us`: the time the last octet of the frame left the air, in
  microseconds of a free-running, wrapping 32-bit counter. Its only use is
  [`TimedRadio::transmit_at`](hal::TimedRadio::transmit_at), which takes a time on the same counter. A HAL
  without a Green Power proxy can return any value.

## Transmitting

[`Radio::transmit`](hal::Radio::transmit) sends one MPDU (3 to 125 octets) and **returns when the
outcome is known**. Before it returns the HAL must have:

1. run unslotted CSMA-CA (random backoff, clear channel assessment) and
   given up after its limit of busy assessments;
2. sent the frame with the FCS appended;
3. if the frame asks for an acknowledgement (bit 5 of the first octet), waited
   for an ACK frame carrying the frame's sequence number (the third octet),
   and retransmitted with a new CSMA-CA round when none came, up to its limit
   of retries;
4. returned the receiver to listening.

The result is a [`TxStatus`](hal::TxStatus):

| Value | Meaning |
|---|---|
| `Sent` | the frame went out and asked for no acknowledgement |
| `Acked { frame_pending }` | the acknowledgement came; `frame_pending` is the pending bit of that ACK |
| `NoAck` | every attempt went out and none was acknowledged |
| `ChannelBusy` | the channel was never clear for the last attempt |

Right after `transmit` the stack calls [`Radio::tx_attempts`](hal::Radio::tx_attempts): the number of
times that frame was put on the air (0 when the channel was busy from the
start, 1 for a frame acknowledged at once). The stack feeds its link-quality
estimate and its counters from it, and treats `ChannelBusy` with a non-zero
count as "not acknowledged".

`transmit` blocks. The driver's numbers, for scale: backoff exponent 3 to 5
with a 320 µs unit, 5 clear-channel assessments per attempt at a −85 dBm
threshold, 3 retransmissions, 2 ms of waiting for each ACK; a frame nobody
acknowledges holds the caller for tens of milliseconds. Frames that arrive
meanwhile must still be received, acknowledged and queued. On top of the
HAL's retries the stack makes its own (a unicast frame that was not
acknowledged is sent again after 8 to 48 ms, up to twice), so the HAL should
not retry more than the MAC does.

[`Radio::energy_detect`](hal::Radio::energy_detect) measures the energy on a channel and returns it on
the LQI scale (0 quiet, 255 strongest). It may leave the radio on that
channel: the stack sets its own channel again afterwards. It is used for the
ZDO energy scan (`Mgmt_NWK_Update_req`) and when a touchlink initiator asks
this device to start a network; the driver listens for 8 ms per call.

## ParentRadio: the pending bit

A sleepy child asks its parent for held frames with a MAC Data Request and
stays awake only if the ACK has the frame-pending bit set. The ACK is sent by
the HAL, long before the stack sees the request, so the stack tells the HAL
in advance whom to say "pending" to:

- [`ParentRadio::indirect_pending`](hal::ParentRadio::indirect_pending) replaces the two lists of addresses a
  frame is held for: short addresses (at most
  [`PENDING_SHORTS`](crate::stack::PENDING_SHORTS)) and EUI-64s (at most
  [`INDIRECT`](crate::stack::INDIRECT)). Empty slices clear them.
- [`ParentRadio::poll_children`](hal::ParentRadio::poll_children) replaces the list of short addresses of the
  children that poll (at most [`CHILDREN`](crate::stack::CHILDREN)). It is
  called when the list changes.

The rule for the ACK of a Data Request, as the driver and the test simulator
implement it and the stack expects:

- source is a short address: pending if it is in the pending list, **or if it
  is not in the list of children**. An unknown poller is kept awake on
  purpose: the stack answers it with an order to rejoin.
- source is an EUI-64: pending if it is in the EUI-64 list.
- every other acknowledged frame: not pending.

A device that never accepts children declares the part
[`Absent`](hal::Absent) and always acknowledges without the pending bit.

## TimedRadio: Green Power

A Green Power device listens for a reply for a short window that opens a
fixed time after its own frame. [`TimedRadio::transmit_at`](hal::TimedRadio::transmit_at) sends the MPDU so
that it starts at `at_us`, a time on the counter of [`RxMeta::end_us`](hal::RxMeta::end_us), with
no CSMA-CA, no acknowledgement and no retry; the stack asks for 20 ms after
the end of the frame it answers. If the time has already passed the frame is
dropped silently (the method returns nothing). The stack may have tuned to
another channel first and sets its own again after the call. A device that is
not a Green Power proxy declares the part absent.

## NoiseRadio

[`NoiseRadio::noise_dbm`](hal::NoiseRadio::noise_dbm) returns the noise floor in dBm, measured now with
no frame on the air, or `None` when it cannot be measured at this moment (a
frame is being received, the radio was busy a moment ago). While joined the
stack asks once a minute and, after a `None`, again a second later.
[`NoiseRadio::measures_noise`](hal::NoiseRadio::measures_noise) says whether the radio can measure at
all (by default it can); a HAL that returns `false` is never asked and has
no deadline for it, so a device that sleeps is not woken to try.

## ExtraPanRadio: another network's broadcasts

[`ExtraPanRadio::extra_pan`](hal::ExtraPanRadio::extra_pan) lets frames to the broadcast short address
0xFFFF under one more PAN identifier through the receive filter, beside those
of the PAN set by [`Radio::set_filter`](hal::Radio::set_filter); 0xFFFF takes it away again. The
filter of [`set_filter`](hal::Radio::set_filter) is not changed by it, nor it by `set_filter`.
Such frames are not acknowledged and come out of
[`Radio::receive`](hal::Radio::receive) as any other frame. The stack never calls it on
its own: only an application does, through
[`Cx::extra_pan`](crate::stack::Cx::extra_pan), for the frames it takes in
[`Application::raw_frame`](crate::stack::Application::raw_frame) before the MAC
(the motion sensing of the Outglow bulb puts its probes on PAN 0x5E55). A
device without such an application declares the part absent.

## SleepyRadio

[`SleepyRadio::receiver`](hal::SleepyRadio::receiver) switches the receiver on and off. It exists for the
end-device role; without the part the receiver stays on.

# Nv: non-volatile records

The stack keeps its persistent state in numbered records, [`NvItem`](hal::NvItem), and
the application keeps its own beside them ([`AppItem`](hal::AppItem)). The
identifiers and formats are described under [`NvItem`](hal::NvItem); the HAL gets the
identifier of either as an [`NvId`](hal::NvId), a number from 1 to 254, and stores the
record under that number. Here is what the storage must do.

- [`Nv::nv_load`](hal::Nv::nv_load) copies the record into `buf` and returns its length, or
  `None` when the record does not exist or does not fit `buf`.
- [`Nv::nv_store`](hal::Nv::nv_store) replaces the whole record. Records are at most 160 octets.
- [`Nv::nv_store_pair`](hal::Nv::nv_store_pair) stores two records in one operation. The stack uses
  it once per start, for the frame counters and the start counter, so that a
  start costs one write and not two. Storing them one after the other is a
  valid implementation.
- [`Nv::nv_erase`](hal::Nv::nv_erase) forgets every record. It is called when the device leaves
  its network. An implementation may keep [`NvItem::Counters`](hal::NvItem::Counters): the stack
  writes that record again at once, and keeping it closes the window in
  which a power cut would lose the outgoing frame counters (the firmware does
  so).

What the stack assumes:

- **A record is either the old one or the new one.** After a power cut
  during `nv_store`, `nv_load` must return the previous contents or the new
  ones, never a mixture and never a truncated record. The stack checks a
  version octet and the length of what it reads, but carries no checksum of
  its own.
- **Stores are synchronous.** When `nv_store` returns, a reset must not lose
  the record. The stack sends frames numbered up to a stored bound right
  after storing it.
- **Stores are rare but not negligible.** One at every start; one per
  [`counter_step`](crate::stack::counter_step) secured frames sent (1024 or,
  for a sleepy end device, 4096); one when a table changes (binding, group,
  child, Green Power pairing, reporting configuration, scene); one per hour
  for the diagnostics snapshot of a device that listens
  ([`snapshot_every_ms`](crate::stack::snapshot_every_ms)); one per 4 KiB of
  a downloading image. Flash storage needs wear levelling sized for this.
  The budget of a sleepy end device is under [`NvItem`](hal::NvItem).
- **Time.** `nv_store` runs inside `step` or `poll`. A store that erases a flash sector
  stops the stack for the duration; the bulb's firmware erases its spare
  sector ahead of time, in idle moments, for this reason.

Three methods with defaults let a battery device plan its writes around its
supply and its sleep; a device on mains implements none of them.

- [`Nv::nv_ready`](hal::Nv::nv_ready): whether the supply allows a write
  now. On `false` a record that changed on an event waits for a later step,
  and secured frames wait for a new bound of the frame counters.
- [`Nv::nv_fits`](hal::Nv::nv_fits): whether a write fits without erasing.
  On `false` the write waits as it does for the supply.
- [`Nv::nv_housekeep`](hal::Nv::nv_housekeep): the erase, done by the sleep
  loop just before a deep sleep, outside every radio window.

# OtaStorage

The OTA client writes a downloaded image through these four methods.

- [`OtaStorage::ota_begin`](hal::OtaStorage::ota_begin): a new download of an OTA file of `size` octets
  is about to start. Return `false` to refuse (no room, the storage is in
  use); the client then gives up until its next query, sending the server
  nothing (ZCL 11.13.5.4 leaves the download to the client).
- [`OtaStorage::ota_busy`](hal::OtaStorage::ota_busy): whether a transfer of another kind holds the
  storage. It is asked only for the firmware log once `ota_begin` refused,
  which then says that rather than that the image does not fit. The default
  is `false`.
- [`OtaStorage::ota_write`](hal::OtaStorage::ota_write): `data` (at most 64 octets) belongs at `offset`
  of the image. Offsets are those of the image carried inside the OTA file,
  not of the file, and arrive in increasing order without gaps.
- [`OtaStorage::ota_resume`](hal::OtaStorage::ota_resume): after a reset the client found a checkpoint
  saying that `image_len` octets were already written (it checkpoints every
  4096 octets). Return `true` if the storage still holds them and can take
  the rest; writing continues at `image_len`, so everything from there on
  must be writable (the firmware treats the area from `image_len` rounded up
  to 4 KiB as not yet erased). Octets written after the checkpoint and
  before the reset are written a second time with the same values. Return
  `false` to start over with `ota_begin`.
- [`OtaStorage::ota_activate`](hal::OtaStorage::ota_activate): the image is complete and verified, and the
  server's activation time has come. Make it the image that boots and reset
  the device. The stack does not reset the device itself; it hands its
  diagnostics to [`Retain::retain`](hal::Retain::retain) just before this call.

The verification the client does before `ota_activate` is that of a Telink
image: the marker `KNLT` at offset 8, the length at offset 0x18 and the
CRC-32 in the last four octets. The first octet of the marker is withheld —
`ota_write` receives `0xFF` in its place — so that an interrupted download
is never bootable, and `ota_activate` is expected to write it. This check is
not configurable on this branch; see the OTA section of
[`stack`](crate::stack).

# Platform

- [`Platform::AES`](hal::Platform::AES): an optional hardware AES-128 block encryption,
  `fn(&key, &mut block) -> bool`. Returning `false` makes the stack compute
  that block in software. The default is `None`.
- [`Platform::reset_cause`](hal::Platform::reset_cause): why the device started ([`ResetCause`](hal::ResetCause)). Read
  once per construction (twice for `Wake`). After `PowerOn` the retained memory is not read; `Wake` is
  only for a restart out of a deep sleep, never for a reset in the meantime,
  as only then is the hibernation record current.
- [`Platform::counters`](hal::Platform::counters): the HAL's own counters, [`HalCounters`](hal::HalCounters), as
  **running totals since start** (the stack takes differences). It is called
  for every copy of the diagnostics (once a second on the bulb), every row of
  the black box and every read of a counter, so it must be cheap. Fields a
  HAL does not have stay 0. They are the radio's and the platform's (flash,
  main loop, call stacks); the BLE counters of the bulb are handed to the
  lamp by the product, not by the HAL.
- [`Platform::trace`](hal::Platform::trace): an optional tap that receives a [`Trace`](hal::Trace) for every
  network frame sent, relayed, held or dropped (kinds in [`trace`](hal::trace)). The
  default does nothing.

# Retain

Memory that keeps its contents over a reset that is not a power cut (a
`.noinit` section, a retention register bank).

- [`Retain::retain`](hal::Retain::retain) stores `data`, at most
  [`RETAIN_MAX`](crate::stack::RETAIN_MAX) octets. The stack calls it before
  a restart it knows of (from `keep_for_restart` and
  before [`OtaStorage::ota_activate`](hal::OtaStorage::ota_activate)) and, while joined, every
  [`Retain::retain_every_ms`](hal::Retain::retain_every_ms) milliseconds when the HAL gives a period,
  so that the counters and the event log survive a reset nobody announces (a
  watchdog). The default is no period; the bulb asks for a copy every second.
  It must be a plain memory copy, not a flash write.
- [`Retain::retained`](hal::Retain::retained) returns what was stored before the reset, or `None`
  when nothing valid is there. It is the HAL's job to tell valid contents
  from the garbage of a cold start (the firmware keeps a magic word, the
  length and a checksum next to the data).

The second area is for a deep sleep that loses the memory of the stack
(the TLSR8258's deep sleep without retention, or with a retention block too
small for the stack):

- [`Retain::hibernate`](hal::Retain::hibernate) stores `data`, at most
  [`HIBERNATE_MAX`](crate::stack::HIBERNATE_MAX) octets, in memory that
  survives that sleep. The loop of a battery device
  ([`run_once`](crate::stack::run_once)) calls it just before every
  [`Depth::Deep`](hal::Depth::Deep) sleep; the stack calls it with an empty
  slice once it has taken a record back, so that a later reset does not take
  it again. Like `retain`, a plain memory copy.
- [`Retain::hibernated`](hal::Retain::hibernated) returns the last record,
  or `None` (or an empty one) when there is none. The record has its own
  checksum, and the stack reads it only after a start of
  [`ResetCause::Wake`](hal::ResetCause::Wake).

A HAL whose deep sleep keeps the stack, or that never sleeps deep, keeps the
default methods of this area, which keep nothing; on a platform without any
memory that survives the sleep the record would have to go to NV, which a
battery pays for (`PWR-08`).

A HAL without such memory declares the part absent; the diagnostics counters
then restart from the hourly snapshot in NV, and a wake from a sleep that
loses memory is a reset.

# BlackBoxStore and ZclObserver

[`BlackBoxStore::black_box`](hal::BlackBoxStore::black_box) lends the stack a
[`BlackBox`](crate::BlackBox): about 6 kB in which the stack records recent
frames and link statistics. The HAL owns it so that it can be placed where
the device has room. Returning `None` switches the recorder off, and so does
a HAL that declares the part absent.
[`BlackBoxStore::black_box_ref`](hal::BlackBoxStore::black_box_ref) hands out
the same box for reading: the stack asks it when the next row is due, so it
can tell when it next needs a poll without a mutable HAL.
It returns `Some` exactly when `black_box` does.

[`ZclObserver::zcl_received`](hal::ZclObserver::zcl_received) is called for every ZCL frame received for
the application's first endpoint (the lamp's endpoint 1), before the stack
handles it; frames to other endpoints do not reach it. The firmware feeds its BLE
diagnostics from it. A HAL without an observer declares the part absent.

# A minimal HAL

A complete HAL for a host, of a sleepy end device without any of the optional
parts: the radio drops what is sent and receives nothing, the records live in a
map. With an application that has nothing of
its own (`Nothing`, one endpoint with Basic alone) it is enough to construct
the stack and watch it look for a network, and it is compiled and run by `cargo test --doc`.

```
use std::collections::HashMap;
use zigbee::hal::{Absent, Clock, Entropy, Hal, HalCounters, Nv, NvId, NvItem, Platform, Radio, ResetCause};
use zigbee::mac::{self, Role};
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, NodeInfo, State, Status, ZclCommand};
use zigbee::util::Long;
use zigbee::{RxMeta, Stack, TxStatus};

#[derive(Default)]
struct Host {
    now: u32,
    seed: u32,
    channel: u8,
    filter: (u16, u16),
    sent: Vec<Vec<u8>>,
    records: HashMap<u8, Vec<u8>>,
    stores: u32,
}

impl Clock for Host {
    fn now_ms(&mut self) -> u32 {
        self.now
    }
}

impl Entropy for Host {
    fn random(&mut self) -> u32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.seed
    }
}

impl Radio for Host {
    fn ieee(&mut self) -> u64 {
        0x0011_2233_4455_6677
    }
    fn set_channel(&mut self, channel: u8) {
        self.channel = channel;
    }
    fn set_filter(&mut self, pan: u16, short: u16) {
        self.filter = (pan, short);
    }
    fn transmit(&mut self, mpdu: &[u8]) -> TxStatus {
        self.sent.push(mpdu.to_vec());
        let wants_ack = mpdu[0] & 0x20 != 0;
        if wants_ack { TxStatus::NoAck } else { TxStatus::Sent }
    }
    fn receive(&mut self, _buf: &mut [u8; 127]) -> Option<RxMeta> {
        None
    }
    fn tx_attempts(&mut self) -> u8 {
        1
    }
    fn energy_detect(&mut self, _channel: u8) -> u8 {
        0
    }
}

impl Nv for Host {
    fn nv_load(&mut self, item: NvId, buf: &mut [u8]) -> Option<usize> {
        let data = self.records.get(&item.get())?;
        buf.get_mut(..data.len())?.copy_from_slice(data);
        Some(data.len())
    }
    fn nv_store(&mut self, item: NvId, data: &[u8]) {
        self.records.insert(item.get(), data.to_vec());
        self.stores += 1;
    }
    fn nv_store_pair(&mut self, a: NvId, a_data: &[u8], b: NvId, b_data: &[u8]) {
        self.records.insert(a.get(), a_data.to_vec());
        self.records.insert(b.get(), b_data.to_vec());
        self.stores += 1;
    }
    fn nv_erase(&mut self) {
        self.records.clear();
    }
}

impl Platform for Host {
    fn reset_cause(&mut self) -> ResetCause {
        ResetCause::PowerOn
    }
    fn counters(&mut self) -> HalCounters {
        HalCounters::default()
    }
}

impl Hal for Host {
    type ParentRadio = Absent;
    type TimedRadio = Absent;
    type NoiseRadio = Absent;
    type SleepyRadio = Absent;
    type ExtraPanRadio = Absent;
    type OtaStorage = Absent;
    type Retain = Absent;
    type BlackBoxStore = Absent;
    type ZclObserver = Absent;
}

struct Nothing;

impl Application for Nothing {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        (index == 0).then_some(Endpoint { id: 1, profile: 0x0104, device_id: 0x0000, device_version: 1, in_clusters: &[0x0000], out_clusters: &[] })
    }
    fn attributes(&self, _ep: u8, _cluster: u16, _mfr: Option<u16>, _each: &mut dyn FnMut(u16, AttrInfo)) {}
    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _out: &mut Long) {}
    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, _value: &[u8]) {}
    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        Some(Status::UNSUP_COMMAND)
    }
}

const NODE: NodeInfo = NodeInfo {
    manufacturer: "Example",
    model: "host-node",
    sw_build: "0.1.0",
    manufacturer_code: 0xFFFF,
    app_version: 1,
    hw_version: 1,
    image_type: 0x0001,
    file_version: 0x0000_0001,
    touchlink_master_key: None,
    install_code: None,
    role: Role::EndDevice { rx_on_when_idle: false },
    mains_powered: false,
};

let mut stack = Stack::with(Host::default(), NODE, |_| Nothing);

assert_eq!(stack.state(), State::Down);
assert_eq!(stack.hal.filter, (0xFFFF, 0xFFFF));
assert_eq!(stack.hal.stores, 1);
let counters = &stack.hal.records[&(NvItem::Counters as u8)];
assert_eq!(counters[..4], 4096u32.to_le_bytes());

stack.step();
assert_eq!(stack.state(), State::Scan);
assert_eq!(stack.hal.channel, 11);
let beacon_request = stack.hal.sent.last().unwrap();
assert_eq!(beacon_request.last(), Some(&mac::CMD_BEACON_REQ));

for _ in 0..3 {
    stack.hal.now += 140;
    stack.step();
}
assert_eq!(stack.hal.channel, 25);
assert_eq!(stack.hal.sent.len(), 4);

let hal = core::mem::take(&mut stack.hal);
let stack = Stack::with(hal, NODE, |_| Nothing);
let counters = &stack.hal.records[&(NvItem::Counters as u8)];
assert_eq!(counters[..4], 8192u32.to_le_bytes());
```

The last lines are a power cycle: the same records under a new stack. No
frame was secured in between, and still the stored outgoing frame counter
moved from 4096 to 8192: every start reserves a block of counter values
(4096 for a sleepy end device, 1024 for a device that listens,
[`counter_step`](crate::stack::counter_step)) and writes NV once, which is
why a battery device does not go through the constructor at every wake-up
(see [`ResetCause::Wake`](hal::ResetCause::Wake)).
