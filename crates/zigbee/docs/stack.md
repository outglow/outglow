The stack itself: construction, the main loop, joining, persistence, diagnostics and OTA.

A device owns one [`Stack<H, A>`](Stack), generic over its HAL
([`Hal`](crate::hal::Hal)) and its application
([`Application`](stack::Application), by default the lamp
[`LightApp`](stack::LightApp)). The stack is a plain value with no threads,
no interrupts and no callbacks the device registers: it does something only
inside a call, and almost everything happens inside [`Stack::step`] (for
the lamp, [`Stack::poll`]). The application is called by the core from
inside those calls; how, and what the core does for it, is on the page of
the [`Application`](stack::Application) trait.

# Construction

```text
Stack::with(hal, node, |now| app)                    -> Stack<H, A>
Stack::with_in(&mut slot, hal, node, |now| app)      -> &mut Stack<H, A>
Stack::new(hal, identity)                            -> Stack<H, LightApp>
Stack::new_in(&mut slot, hal, identity)              -> &mut Stack<H, LightApp>
```

All take the HAL by value and the constant description of the device:
[`Stack::with`] and [`Stack::with_in`] a [`NodeInfo`](stack::NodeInfo), the
part the core reads, and the application as a closure, called once with the
clock reading at construction; `new` and `new_in` an
[`Identity`](stack::Identity), the node's fields with the lamp's, from which
they build the lamp. All read the persistent records through the HAL and, if a
network is stored, resume it; the stack that comes back is already in
[`State::Up`](stack::State::Up) in that case, except for an end device that
started cold: it is in [`State::Rejoin`](stack::State::Rejoin) and rejoins
its network first (BDB 3.0.1 clause 7.1, the [`bdb`](stack::bdb) module).

[`Stack::with_in`] and [`Stack::new_in`] exist because of size. The state of the stack — neighbour,
routing, broadcast and child tables, the queues of held frames, the Green
Power proxy — is about 14 kB (measured on a 64-bit host; the layout on a
32-bit chip differs somewhat). A chip with a call
stack of a few kilobytes cannot build that as a temporary and move it into
place. `with_in` takes the `Option<Stack<H, A>>` the stack is going to live
in, normally a field of a `static`, and builds the value there; `new_in`
does the same for the lamp (`Option<LightStack<H>>`). If the slot already
holds a stack, both keep it and only read the persistent records again.

[`Stack::new`] returns the stack by value and is meant for hosts and tests.

The stack keeps the HAL: it is the public field `hal` of [`Core`](stack::Core), reachable
as `stack.hal`, so the device can still use its own driver.

Construction has a cost that matters for battery devices: it writes NV once
and moves the stored outgoing frame counters forward by 1024 (see
[`NvItem`](crate::hal::NvItem)). It is meant to run once per power-up, not
once per wake-up.

# The main loop

```text
loop {
    stack.step();
    // the device's own work, through stack.app() and stack.app_mut();
    // wait for a frame or the next millisecond
}
```

One call of [`Stack::step`]:

1. sends a Default Response the application held back, if the application
   has [`settled`](stack::Application::settled);
2. takes up to four received frames from the HAL, while the application is
   [`ready`](stack::Application::ready), and handles each completely:
   decryption, routing, relaying, answering, calling the application for
   the ZCL frames to its endpoints. Frames to transmit are sent from inside
   the call, and `step` blocks while the HAL transmits;
3. reads the clock, runs every timer that is due and calls the
   application's [`tick`](stack::Application::tick).
4. tells the application, through [`event`](stack::Application::event),
   if its [`Link`](stack::Link) is not what it was at the start of the
   call.

The lamp is driven by [`Stack::poll`] instead, which is a `step` that then
returns the oldest queued lamp command, or `None`:

```text
loop {
    while let Some(command) = stack.poll() {
        apply(command);                 // the device's own code
        stack.set_light(&state());      // tell the stack what is true now
    }
    // the device's own work; wait for a frame or the next millisecond
}
```

What follows from that:

- **Call it often.** The firmware calls it again as soon as a frame is
  waiting or one millisecond has passed. The code states no maximum
  interval; what suffers first when the loop is slow is the timing of
  answers to other devices: a sleepy child waits only a short time for the
  frame its parent announced, a Green Power device expects its reply 20 ms
  after its frame, a device scanning for a network listens on each channel
  only briefly. The HAL's receive queue must hold whatever arrives between
  two calls.
- **The lamp: one command per call.** A single received frame can queue
  several lamp commands (a scene recall, for example). The lamp stops the
  stack taking frames from the HAL while its command queue is filling, so
  calling `poll` until it returns `None`, as above, is what keeps frames
  moving.
- **The lamp: report the state back.** The lamp answers attribute reads and
  the core sends reports from the lamp's own copy of the light's state.
  When the lamp queues a command it predicts the result;
  [`Stack::set_light`] replaces the prediction with what the device really
  did. Call it once after construction and after every change of the state,
  whatever caused the change. Another application keeps its values in its
  own fields, which the device changes through [`Stack::app_mut`], or, when
  the change needs the core (a frame to send, a binding to look at, the
  node to keep polling fast), through [`Stack::with_app`].
- **Nothing happens between calls.** No timer fires, no frame is answered.
  The HAL acknowledges frames on its own; that is all.
- **Or call it only when it is needed.** A call before
  [`Stack::next_deadline`], with no frame waiting in the HAL and
  [`Stack::wants_poll`] false, changes nothing, so a device may sleep until
  the first of those three. The tests of the crate run the whole simulated
  network both ways (`ZIGBEE_SIM_POLLING=watch` checks every millisecond
  that a call before the deadline changes nothing, `ZIGBEE_SIM_POLLING=leap`
  calls only when asked) and compare the frames, NV and state.

## The application

The [`Application`](stack::Application) trait is how the core asks the
device about its endpoints, attributes and commands; its page has a
complete application that runs, with `Stack::with` and `step`. The rest of
this section is about the lamp.

The lamp, [`LightApp`](stack::LightApp), speaks
`bulb_core::command::Command` and `bulb_core::command::StateReport`: the
vocabulary of a lamp (on, off, move to level, move to colour temperature,
identify, start-up behaviour). It parses the ZCL commands of the lamp
clusters into these and keeps the lamp's attributes, scenes and
transitions. The methods of `Stack<H, LightApp>` beyond those of every
stack (`poll`, `set_light`, `light_settings`, `set_level_options`,
`set_color_options`, `ble_mode`, `ble_window_minutes`, `set_ble_active`)
belong to the lamp and to the Outglow product. Expect them, and the
lamp-specific fields of [`Identity`](stack::Identity), to change while the
rest of the lamp moves out of the core.

A complete loop of the lamp on a host, with a HAL that receives nothing (the
HAL is the minimal one of the [`hal`](crate::hal) guide, hidden here):

```
# use zigbee::hal::*;
# use zigbee::{BlackBox, RxMeta, TxStatus};
# #[derive(Default)]
# struct Host { now: u32, sent: usize }
# impl Clock for Host { fn now_ms(&mut self) -> u32 { self.now } }
# impl Entropy for Host { fn random(&mut self) -> u32 { 7 } }
# impl Radio for Host {
#     fn ieee(&mut self) -> u64 { 0x0011_2233_4455_6677 }
#     fn set_channel(&mut self, _: u8) {}
#     fn set_filter(&mut self, _: u16, _: u16) {}
#     fn transmit(&mut self, _: &[u8]) -> TxStatus { self.sent += 1; TxStatus::Sent }
#     fn receive(&mut self, _: &mut [u8; 127]) -> Option<RxMeta> { None }
#     fn tx_attempts(&mut self) -> u8 { 1 }
#     fn energy_detect(&mut self, _: u8) -> u8 { 0 }
# }
# impl zigbee::hal::Hal for Host {
#     type ParentRadio = zigbee::hal::Absent;
#     type TimedRadio = zigbee::hal::Absent;
#     type NoiseRadio = zigbee::hal::Absent;
#     type SleepyRadio = zigbee::hal::Absent;
#     type ExtraPanRadio = zigbee::hal::Absent;
#     type OtaStorage = zigbee::hal::Absent;
#     type Retain = zigbee::hal::Absent;
#     type BlackBoxStore = zigbee::hal::Absent;
#     type ZclObserver = zigbee::hal::Absent;
# }
# impl Nv for Host {
#     fn nv_load(&mut self, _: NvId, _: &mut [u8]) -> Option<usize> { None }
#     fn nv_store(&mut self, _: NvId, _: &[u8]) {}
#     fn nv_store_pair(&mut self, _: NvId, _: &[u8], _: NvId, _: &[u8]) {}
#     fn nv_erase(&mut self) {}
# }
# impl Platform for Host {
#     fn reset_cause(&mut self) -> ResetCause { ResetCause::PowerOn }
#     fn counters(&mut self) -> HalCounters { HalCounters::default() }
# }
use bulb_core::colour::ColorMode;
use bulb_core::command::{Command, PowerOnBehavior, Shown, StateReport};
use zigbee::mac::Role;
use zigbee::stack::{Identity, OtaState, State};
use zigbee::{LightStack, Stack};

# #[cfg(feature = "router")]
const IDENTITY: Identity = Identity {
    manufacturer: "Example",
    model: "host-lamp",
    sw_build: "0.1.0",
    manufacturer_code: 0xFFFF,
    app_version: 1,
    hw_version: 1,
    color_temperature: false,
    ct_min: 153,
    ct_max: 370,
    color: false,
    image_type: 0x0001,
    file_version: 0x0000_0001,
    touchlink_master_key: None,
    install_code: None,
    role: Role::Router,
    mains_powered: true,
    ble: false,
};

struct Lamp {
    on: bool,
    level: u8,
}

impl Lamp {
    fn apply(&mut self, command: Command) {
        match command {
            Command::On => self.on = true,
            Command::Off => self.on = false,
            Command::Toggle => self.on = !self.on,
            Command::MoveToLevel { level, .. } => self.level = level,
            _ => {}
        }
    }

    fn state(&self) -> StateReport {
        StateReport {
            on: self.on,
            level: self.level,
            power_on_behavior: PowerOnBehavior::Previous,
            startup_level: 0xFF,
            color_temp: 370,
            startup_color_temp: 0xFFFF,
            color_mode: ColorMode::Temperature,
            hue: 0,
            sat: 0,
            x: 0,
            y: 0,
            hue_moving: false,
            level_fade: None,
            ct_fade_ms: None,
            colour_fading: false,
            candle: false,
            shown: Shown { level: self.level, mireds: 370, hue: 0, sat: 0 },
        }
    }
}

# #[cfg(not(feature = "router"))]
# fn main() {}
# #[cfg(feature = "router")]
# fn main() {
let mut slot: Option<LightStack<Host>> = None;
let stack = Stack::new_in(&mut slot, Host::default(), IDENTITY);
let mut lamp = Lamp { on: true, level: 254 };
stack.set_light(&lamp.state());

for _ in 0..1000 {
    while let Some(command) = stack.poll() {
        lamp.apply(command);
        stack.set_light(&lamp.state());
    }
    stack.hal.now += 1;
}

assert!(!stack.is_joined());
assert_eq!(stack.state(), State::Scan);
assert_eq!(stack.short_address(), 0xFFFF);
assert_eq!(stack.ota_state(), OtaState::Idle);
assert_eq!(stack.hal.sent, 8);
# }
```

In that second of simulated time the stack sent eight beacon requests, one
per channel every 140 ms, and nobody answered.

# Joining

Joining is network steering of BDB 3.0.1 clause 8.2; the
[`bdb`](stack::bdb) module describes the procedure, its status and the
settings of [`Application::commissioning`](stack::Application::commissioning).
By default ([`Commissioning::AUTO`](stack::Commissioning::AUTO), the bulb's)
it starts by itself: a stack without a stored network is in
[`State::Down`](stack::State::Down) and starts to scan at the first `step` or `poll`. Under
[`Start::OnRequest`](stack::Start::OnRequest) it waits in `Down`, silent, for
[`Core::commission`](stack::Core::commission).

1. **Scan.** A beacon request on each channel, 140 ms of listening per
   channel, the primary channels (by default 11, 15, 20, 25) first and then
   the secondary ones (the other twelve). Beacons of Zigbee PRO networks that permit joining and have
   room for the node's role (a router or an end device) are kept, the four best by link quality.
   A network whose joins failed
   [`Commissioning::same_network_attempts`](stack::Commissioning::same_network_attempts)
   times in this procedure is passed over (BDB 3.0.1 clause 8.2 steps 8 and 10).
2. **Associate.** The stack associates with the best candidate; if that
   fails, with the next. Candidates found on the primary channels are tried
   before the other channels are scanned at all.
3. **Wait for the network key** ([`State::WaitKey`](stack::State::WaitKey)), up to 5 s
   (`apsSecurityTimeOutPeriod`); a key that does not come is a failed join. The key is
   accepted under the default Trust Center link key, under the link key of
   distributed-security networks, and — if [`NodeInfo::install_code`](stack::NodeInfo::install_code) is set
   — under the key derived from the install code. Setting an install code
   does not make the stack refuse the default key (BDB 3.0.1 clause 6.4);
   [`Commissioning::install_code_only`](stack::Commissioning::install_code_only)
   does. The key that worked is
   [`Core::join_link_key_type`](stack::Core::join_link_key_type).
4. **Up.** The stack announces itself (`Device_annce`), starts routing, and
   exchanges the default link key for a unique one with the Trust Center
   (BDB 3.0.1 clause 10.2.5). If that exchange fails on a first join, the
   stack leaves the network and the procedure ends with `TclkExFailure`
   (clause 8.2 step 12); under `Auto` it then starts over. After a first
   join it also opens the network for 180 s, as a joining router does
   (steps 14 to 16), and the procedure ends with `Success`.

When every candidate has failed the round is over: the stack goes back to
`Down` and scans again 3 to 5 s later, indefinitely by default, or until
[`Commissioning::scan_rounds`](stack::Commissioning::scan_rounds) rounds
ended with `NoNetwork`. It joins **any** network that is open and gives it a
key it can decrypt; there is no filter on PAN. The application hears how a
procedure ended through
[`Application::commissioned`](stack::Application::commissioned).

A touchlink initiator held close to the device can also give it a network
(the device is a touchlink target, ZCL8 chapter 13): the stack answers scan
requests whose signal is strong enough and accepts the initiator's network
parameters. This is active while the stack is down, scanning or joined, and
cannot be switched off on this branch. With
[`NodeInfo::touchlink_master_key`](stack::NodeInfo::touchlink_master_key) unset the stack offers only the
development and certification keys of the touchlink key table.

Once joined, the stack looks after its membership by itself: it follows a
channel or PAN identifier change announced in the network, takes a new
network key, resolves a conflict of short addresses, and when a router has
heard nothing of its network for 180 s it scans the channels for it and
rejoins if the network has moved. An end device, which may hear nothing for
much longer, does not: it keeps its place at its parent by the keep-alive
instead, takes its parent for lost after three parent link failures in a
row and then rejoins through a parent a scan of its network finds, and
rejoins its parent when its local timeout has run out and it has a frame
to send (the procedure, the back-off and what is dropped meanwhile:
[`bdb`](stack::bdb), "Losing the parent").

[`Core::state`](stack::Core::state), [`Core::is_joined`](stack::Core::is_joined), [`Core::short_address`](stack::Core::short_address),
[`Core::pan_id`](stack::Core::pan_id) and [`Core::channel`](stack::Core::channel) say where the stack is.

# Leaving and factory reset

[`Core::leave`](stack::Core::leave) makes a joined stack leave: it sends a network Leave, then
forgets the network. On a stack that is not in [`State::Up`](stack::State::Up) the call does
nothing.

The network can make the device leave as well: a ZDO `Mgmt_Leave_req`, a
network Leave command addressed to it, an APS Remove Device from the Trust
Center, a touchlink reset-to-factory-new request. (A leave request with the
rejoin flag makes the stack rejoin instead and forgets nothing.)

Leaving, whoever asked for it, does this:

- calls [`Nv::nv_erase`](crate::hal::Nv::nv_erase), then writes the frame
  counters, the start counters and the diagnostics snapshot again. The
  outgoing frame counters are never reset, so the device can rejoin the same
  network without its frames being rejected as replays;
- clears the network parameters and keys, the neighbour, routing, child,
  group, binding and Green Power tables, and the reporting configuration
  goes back to its defaults;
- calls the application's
  [`factory_reset`](stack::Application::factory_reset) (the lamp forgets
  its scenes and its BLE settings);
- goes to `Down` and, 3 to 5 s later, scans for a network to join.

So leaving *is* the factory reset of the stack's own data. A device that has
its own reset gesture (the bulbs count quick power cycles) can either call
`leave` on a running, joined stack, or erase the stack's records before it
constructs the stack, keeping
[`NvItem::Counters`](crate::hal::NvItem::Counters); the firmware does the
latter, in which case no Leave is sent. Data the device keeps outside the
stack's records is the device's to erase.

The ZCL Basic command "Reset to Factory Defaults" is something else, and
the node keeps its network: on an endpoint with Basic the core puts back
the default reports and calls
[`reset_to_defaults`](stack::Application::reset_to_defaults), where the
lamp resets its own attributes (see the [`basic`](stack::basic) module).

# Persistence

Everything that must survive a reset is in the records of
[`NvItem`](crate::hal::NvItem), written through
[`Nv`](crate::hal::Nv) when it changes. At construction the stack loads them
and continues where it was:

- kept: the network (channel, PAN, addresses, keys), the outgoing frame
  counters, groups, bindings, reporting configuration, end-device children,
  Green Power pairings, the progress of an OTA download, diagnostics
  counters, three octets of the application in `Tables`
  ([`tables_bytes`](stack::Application::tables_bytes)), and whatever the
  application stores itself (the lamp: its settings and scenes), which it
  reads back in [`restore`](stack::Application::restore);
- not kept: the neighbour table and the routes (rebuilt from Link Status and
  route discovery within seconds), incoming frame counters of neighbours,
  frames in flight.

A resumed router is `Up` at once, announces itself after 200 to 500 ms and
sends its first Link Status 3 to 4 s after start. An end device rejoins
first and announces itself 50 ms after the Rejoin Response.

# Diagnostics

The stack counts what it does and can show it three ways.

- **To the device.** [`Core::stats`](stack::Core) (a [`Stats`](stack::Stats) of plain counters),
  [`Core::mac_counters`](stack::Core::mac_counters), [`Core::neighbor_counts`](stack::Core::neighbor_counts), [`Core::last_signal`](stack::Core::last_signal),
  [`Core::uptime_s`](stack::Core::uptime_s), [`Core::reset_cause`](stack::Core::reset_cause), [`Core::resets`](stack::Core::resets), and the event
  log: [`Core::event`](stack::Core::event) returns the `i`-th newest of the last 30 events (kinds
  in [`ev`](stack::ev)). [`Core::diag_counters`](stack::Core::diag_counters) serialises all counters into a buffer
  of at least [`DIAG_COUNTERS_MAX`](stack::DIAG_COUNTERS_MAX) octets.
- **To the network.** The ZCL Diagnostics cluster (0x0B05) with its standard
  counters, and manufacturer-specific attributes for the neighbour table,
  the event log, the noise floor and the black box.
- **Across resets.** Counters and the event log are handed to
  [`Retain`](crate::hal::Retain) every second and read back after a reset
  that was not a power-on; a snapshot of the counters goes to NV after 30
  minutes and then hourly. [`Core::keep_for_restart`](stack::Core::keep_for_restart) hands them over at
  once, for a device about to reset itself.

The **black box** ([`BlackBox`](crate::BlackBox)) is a recorder in memory the
HAL lends: the outcome of the last 64 transmissions per neighbour, the last
64 network frames sent, and one row of totals every two minutes for twelve
hours. It is read over ZCL as manufacturer-specific attributes of the
Diagnostics cluster, 64 octets per attribute, starting at
[`blackbox::BOX_FIRST`](stack::blackbox::BOX_FIRST); reading the first page freezes the picture for a
minute so that the pages belong together. The `outglow` tool of the
repository decodes it.

[`Platform::trace`](crate::hal::Platform::trace) is a finer tap for
development: one call per network frame sent, relayed, held or dropped.

# OTA

The stack is a client of the OTA Upgrade cluster (ZCL8 chapter 11), on the
first endpoint of the application whose output clusters list it (the lamp's
endpoint 1; without one there is no client). It needs
no call from the device: once joined, 30 s after start and then once a day, it looks for
an OTA server (the coordinator first, then a broadcast `Match_Desc_req`) and
asks for a newer image for [`NodeInfo::manufacturer_code`](stack::NodeInfo::manufacturer_code),
[`NodeInfo::image_type`](stack::NodeInfo::image_type) and [`NodeInfo::file_version`](stack::NodeInfo::file_version). An Image Notify from
a server triggers the same query.

A download asks for 48 octets at a time, repeats a block that got no answer
after 2.5 s (eight times before it gives up), honours the server's "wait for
data", and checkpoints its progress to NV every 4 KiB so that a reset
continues the download instead of starting over. The image goes to the
device through [`OtaStorage`](crate::hal::OtaStorage). When the file is
complete and the image checks out, the client sends Upgrade End, waits for
the time the server names and calls
[`ota_activate`](crate::hal::OtaStorage::ota_activate).

[`Core::ota_state`](stack::Core::ota_state) reports the phase as an [`OtaState`](stack::OtaState).

Two things are specific to the current product and not configurable yet:

- The image inside the OTA file must be a Telink firmware image (marker,
  length field and CRC-32 at fixed places); anything else is reported to the
  server as an invalid image. A port to another chip has to change
  `stack/ota.rs`.
- Only the first sub-element with tag 0x0000 of the OTA file is taken; other
  elements are skipped.
