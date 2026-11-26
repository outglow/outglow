# zigbee

A Zigbee PRO router stack for small microcontrollers: IEEE 802.15.4 MAC
framing, the network layer with security and mesh routing, APS, ZDO and ZCL.

- `no_std`, no heap allocation, `unsafe` forbidden in the crate.
- No dependency on a chip, a radio or an operating system: the device
  provides a clock, a radio, storage and a few other services by implementing
  the traits of [`hal`], and calls [`Stack::poll`] from its main loop.
- One real port exists: the Outglow firmware for light bulbs on the Telink
  TLSR8258 (`crates/bulb-tc32` of the same repository).

## What it is not yet

The stack was written for a light bulb and is being turned into a crate any
Zigbee device can use. That work is in progress, and the state on this branch
is:

- **The light is built in.** The ZCL clusters of a lamp (On/Off, Level,
  Color Control, Scenes, Identify, Groups) and a few clusters of the Outglow
  product are part of the crate. `poll` returns the lamp's commands and
  [`Stack::set_light`] takes the lamp's state; both types come from the
  `bulb-core` crate, which this crate depends on. A device that is not a lamp
  cannot describe its own endpoints and clusters yet. A generic application
  interface is replacing this.
- **Router only.** The stack joins as a router and behaves as one. The
  end-device role, including battery-powered sleepy devices, is in progress:
  [`mac::Role`] already exists but changes only what the device says about
  itself.
- **Cargo features gate nothing yet** (except `sense`). They are declared so
  that devices can already name what they use; every build contains all of
  the code.
- **Not certified.** See the conformance section of [`stack`] for what is
  implemented, what deviates and how it was tested.

The public API will change while this is done.

## Layers

```text
            the device's own code (main loop, peripherals)
                 |  poll()              ^  commands
                 v  set_light(state)    |
  +--------------------------------------------------------------+
  | zigbee::stack::Stack                                         |
  |                                                              |
  |   application   ZCL foundation: read, write, report, discover|
  |                 the lamp clusters, OTA client, diagnostics   |
  |   ZDO           descriptors, binding, management services    |
  |   APS           endpoints, groups, bindings, fragmentation,  |
  |                 link keys and key transport                  |
  |   NWK           joining and rejoining, security, mesh routing|
  |                 broadcasts, end-device children, Green Power |
  |                 proxy, touchlink target                      |
  |   MAC framing   headers, beacons, association commands       |
  +--------------------------------------------------------------+
                 |  transmit(frame)     ^  receive() -> frame
                 v  nv_store(record)    |  now_ms()
  +--------------------------------------------------------------+
  | the device's implementation of zigbee::hal::Hal              |
  |   radio driver with CSMA-CA, retries and automatic ACKs      |
  |   flash records, clock, entropy, OTA image storage           |
  +--------------------------------------------------------------+
```

The lower MAC — channel access, acknowledgements, retransmission — belongs
to the HAL, because it has to meet timings of a few hundred microseconds
next to the radio. The stack builds and parses the frames.

| Module | Contents |
|---|---|
| [`hal`] | the traits a device implements; the porting guide |
| [`stack`] | [`Stack`], its construction, the main loop, persistence, diagnostics, OTA; conformance |
| [`mac`] | 802.15.4 frame headers and beacons, the device [`mac::Role`], Cargo features |
| [`nwk`] | network-layer headers, the security of network frames, link costs |
| [`util`] | byte readers and fixed-capacity buffers used for frames |
| [`aes`], [`crypto`] | AES-128, CCM\*, the MMO hash; re-exported from the `zb-crypto` crate |

## Using it in a device

1. **Implement the HAL.** One type that implements the part traits of
   [`hal`] ([`hal::Clock`], [`hal::Radio`], [`hal::Nv`] and the others). The
   module documentation states what the stack expects of every method and
   ends with a complete host-side example.
2. **Describe the device.** Fill in a [`stack::Identity`]: names, the
   manufacturer code, the OTA image type and version, the role.
3. **Construct the stack once.** [`Stack::new_in`] builds it in place in a
   `static` or long-lived slot (the state is about 15 kB, too large for a
   small stack frame); [`Stack::new`] returns it by value for hosts and
   tests. Construction reads the stored network, if any, and resumes it.
4. **Call [`Stack::poll`] in the main loop**, as often as the loop turns.
   Each call takes received frames from the HAL, runs the timers and returns
   at most one command for the application.
5. **Apply the commands and report the state back** with
   [`Stack::set_light`], so that attribute reads and reports show what the
   device really does.

There is no call to start joining: a stack with no stored network looks for
an open one by itself and joins it. [`stack`] describes this and the rest of
the life cycle.

## Features

`default` is empty. A device names a profile, or the features it uses.

| Profile | Expands to |
|---|---|
| `profile-router-light` | `profile-router`, `touchlink-target`, `ota-client`, `diagnostics`, `blackbox` |
| `profile-router` | `router`, `parent`, `green-power-proxy`, `groups`, `fragmentation` |
| `profile-end-device` | `groups` |
| `profile-sleepy-sensor` | `sleepy`, `power-config`, `poll-control` |

Today every combination compiles the same code; only `sense` (motion sensing
from signal strength, a function of the Outglow product) is behind a `cfg`.
The full list, and what each feature will gate, is under [`mac::Role`].

## Rust version

The crate declares no minimum supported Rust version. The repository pins
**Rust 1.99.0** (`rust-toolchain.toml` and the Nix shell) and that is the only
compiler the crate is built and tested with. Edition 2021.

## Licence

GPL-3.0-or-later, as the rest of the repository (`LICENSE` at its root).

The stack is linked statically into the firmware that uses it, so that
firmware as a whole is a work covered by the GPL: whoever distributes a
device or a firmware image built with this crate has to offer the complete
corresponding source of that firmware under the GPL, version 3 or later, to
the people who receive it. There is no linking exception. For consumer
products version 3 also asks for the information needed to install a
modified firmware on the device (section 6 of the licence). This paragraph
is a summary, not legal advice; the licence text decides.

Zigbee is a trademark of the Connectivity Standards Alliance. This crate is
not certified by, affiliated with or endorsed by it.
