# emulator/rs — TLSR8258 emulator and scenario tests

An emulator of the Telink TLSR8258 (TC32 core) with its 802.15.4 and BLE
radios, and on top of it the scenario tests of Outglow: whole bulbs, running
their real firmware image, on a simulated air with a coordinator, other
routers, end devices and a BLE central. The same tests run on the original
firmware of the bulbs, which makes it the reference for behaviour.

Own cargo workspace (`Cargo.toml` here), not a member of the repository-root
one. No external dependencies.

| Crate | What |
|---|---|
| `tc32emu/` | the chip: TC32 CPU, memory map, registers, timers, interrupts, flash, AES, ADC, PWM, sleep and CPU stall. A port of tc32-devtools `go/tc32emu` (Apache-2.0, see NOTICE) |
| `ble/` | the BLE radio model, the air between nodes and a scripted BLE central (link layer, L2CAP, ATT client, SMP legacy and Secure Connections). A port of tc32-devtools `go/ble` (Apache-2.0) |
| `zbnode/` | one emulated bulb: an image on the chip with the 802.15.4 radio model, as a library (`zbnode::Node`) and a binary speaking a line protocol on stdin/stdout |
| `steptrace/` | prints a digest of the machine state every N instructions, to find where two emulator builds diverge |
| `scenarios/` | the tests: conformance suites (Zigbee, BLE) and integration scenarios |
| `power/` | `currents.toml`, the currents of the TLSR8258's states and the LILYGO T-Zigbee's parts with their sources, and the charge of times spent in them (below) |

```sh
cargo test                       # the emulator's own tests (tc32emu, ble)
cargo build --release            # target/release/{zbnode,steptrace}
```

## Running the tests

From the repository root (aliases in `.cargo/config.toml`):

```sh
cargo spec                       # Zigbee conformance suite on the Rust image
cargo ble-spec                   # BLE conformance suite on the Rust image
cargo sims                       # integration scenarios, every bulb on the Rust firmware
cargo sims-quick                 # a few scenarios for every change
cargo sims-stock                 # the comparisons with the original firmware (nightly in CI)
cargo sims-weekly                # the address conflict measurements (weekly in CI)
cargo stress                     # the house mesh under loss, noise and power cuts
```

The Rust image is `target/tc32/bulb-tc32.bin` (`cargo xtask build`).
Scenarios that need another image (another board, a second OTA version, the
original firmware) are skipped when it is missing, and say how to get it. The
original firmware comes from the vendor's app on your machine:
`tools/extract-stock-images.sh` (into `stock/`, ignored by git), or from a
checkout of the private repository outglow/original-firmware named by
`OUTGLOW_STOCK_DIR` (its `firmware/<board>.bin`; `stock/stock-dimm.bin` is
`ESMLFzm_w6_Dimm-4.63.bin`, `stock/stock-tw.bin` `ESMLFzm_w6_TW-4.63.bin`,
`stock/apk/smartlightz/<model>__<rev>.bin` `<model>-<rev>.bin`).
`SCENARIOS_IMAGE_DIRS` (separated as `PATH`) lists more directories where
default images are looked for.

The firmware log of the trace build (`cargo xtask build --profile bulb-trace`,
also with `--board`): `SCENARIOS_TRACE=1` puts its image,
`target/<dir>-trace/`, wherever a scenario of `cargo sims` or `cargo spec`
would take the bulb of `target/<dir>/` and the trace image is there, and
`OUTGLOW_FWLOG_DIR=<dir>` writes what each emulated bulb with a ring
`ZB_TRACE` logged, in the words of the firmware's table
(`crates/zigbee/src/fwlog.rs`, as the website prints it), to
`<dir>/<scenario>/<node>.txt`: `cargo sims` names the scenario, `cargo spec`
the image and the session. Bulbs a scenario builds from flash bytes of its
own rather than an image (the power cycles of `rust_fw`) keep no log.

### The emulator against independent ground truth (`cargo test -p tc32emu`)

Unit tests in `tc32emu/src/tests/` drive the chip model directly (hand-encoded
Thumb instructions converted to TC32, register writes, peripheral calls) and
check it against values worked out another way:

| Module | What | Ground truth |
|---|---|---|
| `alu`, `cpu_corner` | every data-processing instruction over corner operands and flags; shifts by 0, 32 and more, ADC/SBC carry, MUL, signed overflow, LDMIA with the base in the list, unaligned LDR/STR, all 14 branch conditions | ARMv4T semantics written out in the test |
| `memory` | byte, halfword and word loads and stores, sign extension, PUSH/POP, SP- and PC-relative | ARMv4T semantics |
| `programs` | small hand-assembled programs: shift-subtract division, 64-bit add, sub, multiply and shifts, bitwise CRC loops, memmove, block copy, call and return | Rust arithmetic; the CRC catalogue's check values for "123456789" |
| `cycles` | flat per-instruction CPI, and the ARM7TDMI S/N/I cycle counts of the cycle-accurate mode | ARM7TDMI timing |
| `aes_peripheral`, `rbg` | the AES block (FIPS-197 C.1, the zero vector, CBC-MAC chaining in CCM mode), the default random source | FIPS-197; the glibc LCG |
| `pke` | P-256 point multiplication and verification | Bluetooth Core P-256 test keys |
| `flash_spi`, `flash_lock`, `flash_busy` | the SPI NOR flash: JEDEC ID, WEL, program can only clear bits, page wrap, sector erase scope, deep power-down, protection, busy times | SPI NOR flash behaviour |
| `irq`, `sleep`, `timers`, `stall`, `gpio`, `pwm`, `serial` | interrupt entry and return, suspend and deep-sleep wakes, timers, watchdog, system timer, pads, PWM duty and IR FIFO, UART, I2C, quadrature decoder, audio FIFO, PGA | the chip's documented behaviour, stated in our words |
| `adc` | the SAR ADC's Misc channel: the input selected in analog 0xe8 (8258) or 0xeb (8278), conversions into DFIFO2 and through 0xf7/0xf8, the noise models of VBAT, a GPIO driven high reading the supply | the SDK's `adc.h` register map and conversion `code * pre-scale * vref >> 13` |

### Conformance suites (`cargo spec`, `cargo ble-spec`)

Tests with the clause and requirement of the specification they check (R22,
ZCL 8, BDB 3.0.1, Green Power, Bluetooth Core). A test drives the bulb as a
black box: radio frames, the PWM registers of the light, the BLE central.
Any image works.

The end device tests (`ED-*`, `scenarios/src/spec/end_device_role.rs`) run
the sensor image (`cargo xtask build --profile sensor`,
`target/tc32-lilygo_t_zigbee-1.00-sensor/bulb-tc32.bin`) instead of the bulb
of the run, under the scripted coordinator as its parent (frames held for
the poll, End Device Timeout Response, Rejoin Response, a Leave of either
form, an unsolicited Rejoin Response); a sensor image given with `--image`
is taken as it is. On the original firmware and the C firmware they are N/A:
neither has an end device image here.

```sh
cargo spec -- 'ZCL-ONOFF-01|NWK-RREQ' -v         # some tests (substring of the ID, | = or), observations too
cargo spec -- --skip ZCL-COLOR --cpi 24 --jobs 3 # skip some; faster model; parallel sessions
cargo spec -- --image my=path/to/x.bin@0x6a000   # another image (link offset optional)
cargo spec -- --matrix                           # the original firmware and the Rust image side by side (a report, not a gate)
cargo spec -- --json out.json
cargo spec -- --list
```

The run reports as `cargo test` does: `test rust::ID ... ok`, `... FAILED`
(the failures section gives the clause and what was observed) or
`... ignored, VERDICT: reason` (INCONCLUSIVE, N/A, NOTE: the clause could not
be judged on this image). `--matrix` gives verdicts per image; the original
firmware fails some clauses by design (certified against older revisions).
`-v -v` logs the coordinator's events.

On the default image the run is checked against the committed verdicts in
`scenarios/expect/zigbee-dimm.txt` (`ble-dimm.txt` for `cargo ble-spec`): one
line per test that does not pass, `TEST-ID  VERDICT  reason`; every test not
listed must pass. Any other verdict fails the run, a test that newly passes
too, and so does a run in which a session could not start or nothing passed.
Another image names its file: `--expect zigbee-tw` (`scenarios/expect/NAME.txt`
or a path); `--no-expect` turns the check off. After an intended change
`--write-expect` rewrites the file from the run and leaves `TODO` where a
reason has to be written; the check refuses a file with `TODO` in it.

```sh
cargo spec -- --write-expect                     # the dimmable image's baseline from this run
cargo spec -- --image rust=target/tc32-tw/bulb-tc32.bin --expect zigbee-tw   # the tunable white image
```

Adding a test: a `fn(&mut Session) -> R<String>` in a module under
`scenarios/src/spec/`, registered in its `tests()` with ID, document, clause
and requirement; `expect(cond, msg)?` and `Stop::{Fail, Inconclusive,
NotApplicable}` are the verdicts.

### Integration scenarios (`cargo sims`)

```sh
cargo sims -- --list
cargo sims -- rust_diag rust_staging             # some (substring of the name)
cargo sims -- --skip stress --skip addr_conflict # all but the long ones
cargo sims -- zigbee --image bin=path/to/x.bin   # another image for a role
cargo sims -- rust_fw -v                         # every line as it happens
cargo sims -- --exact rust_fw ota_rust           # these, by their whole name
cargo sims -- --weekly                           # only the weekly ones
cargo sims -- addr_conflict_house                # a weekly one, by its whole name
cargo sims -- --with-stock                       # only those with the original firmware
cargo sims -- --firmware stock mixed_            # the original firmware where the scenario has it
```

Every bulb runs the Rust firmware by default, also where a scenario was
written for the original firmware (the mixed networks, the address conflict
measurements): a role whose default image is `stock/…` takes the Rust image
of the same board (`target/tc32/`, `target/tc32-tw/`, `target/tc32-<board>/`).
`--firmware stock` (or `SIMS_FIRMWARE=stock`) puts the original firmware
there, `--firmware c` the C firmware of the laboratory (`firmware/build/`,
`firmware/build-tw/`; `SCENARIOS_IMAGE_DIRS=<lab>`); roles of the Rust
firmware stay Rust, and `--image ROLE=path` still sets one role. Each
scenario prints which firmware each role ran (`firmware: …`).

The scenarios that compare with the original firmware or act on it
(`WITH_STOCK` in `scenarios/src/sims/mod.rs`: `rust_radio`, `rust_gp`,
`rust_touchlink`, `interop`, `app_colour`, `migrate`, `back_to_stock_ota`,
`back_to_stock_ble`, `mixed_parent_stock`, `mixed_ota_relay`) run only with
`--with-stock` (only them), `--firmware stock` (them and the rest) or by their
whole name, and then always with the original firmware.

The weekly ones (`WEEKLY` in `scenarios/src/sims/mod.rs`: `addr_conflict`,
`_child`, `_victim`, `_channel`, `_echo`, `_multihop`, `_house`,
`enddev_wallswitch`, `_edinit`, and `sensor_day_full`, the energy budget's
whole day) measured the original firmware for the
address conflict study, so CI runs them once a week, not every night: on the
Rust firmware, and with `--firmware stock` as measured. What Outglow does in
child, victim and channel the host tests of `crates/zigbee/tests/conflicts.rs`
check too.

Among them: joining, light and OTA of the Rust firmware (`rust_fw`,
`ota_rust`, `power_cut`), Zigbee and BLE together (`rust_ble`,
`rust_ble_switch`), the first update over BLE from the original firmware
and back (`migrate`, `back_to_stock_ble`, `back_to_stock_ota`), the vendor app's mesh and colour commands (`ble_mesh`, `mesh`,
`interop`, `app_colour`), the parent role under load (`parent_load`),
diagnostics (`rust_diag`, `stress_diag`; the device page's BLE service,
`ble_diag`, with `BLE_DIAG_DUMP=<file>` for the values it read), every board against its original
firmware (`board_check`), frames read by Wireshark (`wireshark`,
`ble_wireshark`, need `tshark`), address conflicts and sleepy end devices
behind a wall switch (`addr_conflict*`, `enddev_wallswitch*`), a node that
sleeps (`sleepy_node`: a hand-assembled program, no image needed; see Sleep
below) and the sensor image on it (`sleepy_sensor`, after `cargo xtask build
--profile sensor`), the sensor's energy budget (`sensor_day`, see Currents
below), and the sensor image as the child of a bulb (`ed_join`, `ed_poll`,
`ed_parent_lost`, `ed_forgotten`, ED-13: the Rust bulb by default, the original
with `--firmware stock`, the C firmware with `--firmware c`; each measures what
the end device needs to know of its parent: its Parent Information, how long
after the ACK with frame pending it hands a frame over, whether it takes a Rejoin
Request without the destination's IEEE address, and how it tells a poller it
does not know to rejoin).

Scenarios defined outside this crate can run next to these:
`scenarios::sims::runner::main_with_extra(argv, defs)`.

### Address conflict and wall-switch scenarios

Several bulbs on one air with the coordinator, a scripted router that detects
address conflicts as an EmberZNet router does (R22 3.6.1.9.2; broadcast table
of 9 s / 15 records, relays, Route Reply), and a checker of every
(short, IEEE) pair on the air against the ground truth. Power loss keeps the
flash as it was at that moment.

| Scenario | What |
|---|---|
| `addr_conflict` | a router joined through a bulb changes its address while the bulb is off; probes after power-up |
| `addr_conflict_btt` | the house problem in small: a Device_annce and the coordinator's permit-join 0-20 ms apart, both relayed in time and never late (Rust by default: checked; in the pull request set); `ADDR_CONFLICT_BTT_FULL=1`: how long a bulb remembers a broadcast, Route Request duplicates, Device_annce checks |
| `addr_conflict_echo` | how long one broadcast is relayed in a full mesh |
| `addr_conflict_child` | a neighbouring router changes its address while the bulb is on |
| `addr_conflict_multihop` | the router reached through two bulbs; route discovery, a power cycle |
| `addr_conflict_house` | nine bulbs, a corridor out of the coordinator's range; `ADDR_CONFLICT_ROUNDS`, `ADDR_CONFLICT_MINUTES` |
| `addr_conflict_victim` | late copies of the bulb's own broadcast: does it change its address? |
| `addr_conflict_channel` | a channel change while a bulb is off (`CH_WAIT_S`, `CH_DUMP`) |
| `enddev_wallswitch`, `_edinit` | a sleepy end device whose parent bulb is switched off and on: lost presses, rejoin, stale child entries |

Images: `--image bulb=…` (and `--image tw=…` for the tunable white bulbs);
the Rust firmware by default, the original with `--firmware stock`. The checks
of child, victim and channel hold what was measured on the original firmware
and, on an Outglow image, what Outglow does.
Original bulbs need a valid factory MAC record at 0xFF000 in the image
(BLE MAC little endian, OUI a4:c1:38 last); anything else is replaced by a
"random" one that is the same in every emulated bulb.

### The Rust and the stock firmware together

The stock firmware is AwoX's build of Telink's Zigbee stack: an
implementation of everything the Rust firmware does that owes nothing to
`crates/zigbee`. These scenarios put the two in one network, in either role,
and compare what each does with the same stimulus. Expectations come from the
specification text (R22, ZCL 8, GP Basic 1.1.2, 802.15.4, ZLL); where the
stock firmware does otherwise, the check states the measured stock behaviour
next to the specified one and holds both.

Images: `--image rust=...` (default `target/tc32/bulb-tc32.bin`) and `--image
stock=...` (default `stock/stock-dimm.bin`); for the tunable white pair
`--image rust=target/tc32-tw/bulb-tc32.bin --image stock=stock/stock-tw.bin`.
`cargo sims-stock` runs those that need the original firmware; the mixed
networks (`mixed_parent_rust`, `_mesh`, `_chain`, `_rejoin`, `_group`,
`_conflict`) run all their bulbs on the Rust firmware by default and as
described here with `--firmware stock`.

| Scenario | What | Wall time |
|---|---|---|
| `mixed_parent_rust`, `mixed_parent_stock` | a bulb that hears only the other joins through it: beacon, association answered on the poll (frame pending), Update-Device, Tunnel, link key, its traffic through the parent; both ways | 15 s |
| `mixed_mesh` | the two relay for each other: unicast both ways, Route Records after many-to-one, source routes, broadcasts relayed once | 50 s |
| `mixed_chain` | coordinator - stock - Rust - stock, each hearing only its neighbours: joins hop by hop, traffic down and up, Route Record with two relays, a source route over both | 25 s |
| `mixed_rejoin` | in that chain the first stock bulb and then the last one lose power: they and the bulbs behind them resume from NV, no association | 60 s |
| `mixed_group` | Add Group, membership, Off/Level/Store/Recall Scene to the group, Remove Group | 10 s |
| `mixed_conflict` | the coordinator gives the stock bulb the address of the Rust bulb while it is off: one address each afterwards, announced, both reachable | 25 s |
| `mixed_ota_relay` | Zigbee OTA of the Rust bulb whose every frame goes through a stock router | 80 s |
| `rust_radio` | the Rust radio driver against the stock firmware's: every RF/DMA/clock register and all analog registers in 802.15.4 receive (each difference with its reason), ACK turnaround, energy scan | 2 s |
| `rust_touchlink` | a scripted initiator against both targets: scan, device information, identify, join router / start network, reset; key index 4 for the stock target (the master key: `TOUCHLINK_MASTER_KEY`, else read from the stock image), 15 or 4 for the Rust one | 40 s |
| `rust_gp` | the two Green Power proxies under the same stimuli: attributes, commissioning notifications, proxy table entries byte for byte, notifications, Commissioning Reply timing | 6 s |
| `migrate` | stock on the network, the Rust update image over the stock BLE OTA, installed, power cycle: the Rust firmware joins again; the stock firmware's NV stays | 3 min |
| `back_to_stock_ota` | the stock image as a `.ota` of the Rust image type over Zigbee OTA from the Rust firmware; installed, the stock firmware joins again | 35 s |
| `back_to_stock_ble` | the stock image over the Rust firmware's BLE OTA; installed, it joins and advertises again | 5 min |

The AwoX bootloader that installs a staged image is not in the emulator
(nobody has it): `transfer::install_staged` does what it is inferred to do
(copy the image staged at 0x6000 and marked 0x4B to 0x6A000). That one step
is not taken from a firmware.

Measured stock behaviour these scenarios hold (each one a check or a note):

- Green Power: an empty proxy table is answered SUCCESS, not NOT_FOUND; the
  shared key defaults to type 0b010 with c0..cf, the cluster revision is 1; a
  frame under an unknown key is dropped, not passed on with its MIC; frames of a
  device paired with its own key (key type 0b100) are not forwarded at all
  (with the shared key they are); the derived alias is stored with the group.
- Touchlink: the stock target offers key index 4 only and puts the ZLL
  profile (0xc05e) in its scan response; it identifies with a breathing light.
- A scene is stored with a blink of the light (new level, old level, off).
- A stock router keeps its parent, the coordinator, as next hop after the link
  to it is gone (4 minutes measured), so it cannot be moved behind another
  router; in `mixed_mesh` it never hears the coordinator.
- After a link loss to its parent of about 20 s, soon after it joined, a stock
  router sometimes gives the parent up for good (Beacon Requests on every
  channel every 22 s, no rejoin through the returned parent, also after its own
  power cycle); not a check, as it does not happen in every run.
- Its BLE events leave BLE values in some radio registers in 802.15.4 mode;
  it acknowledges after 141..144 us (the Rust driver after 161..163 us).
- A BLE update of 156 KB takes 170 s of simulation alone, 660 s while the bulb
  is on the Zigbee network.

In `mixed_chain` (the tunable white pair more than the dimmable one) a frame
of a burst is lost now and then: the Rust relay does not acknowledge a frame
that ends while it prepares a transmission of its own, and the stock sender
gives up after one MAC retry. The coordinator sends without APS
acknowledgement, so the scenario sends an unanswered command once more, as
an APS retry would.

Seen in the Rust firmware and not yet explained: with the third bulb of
`mixed_chain` powered at 24 s (`MIXED_S2_ON=24000`) it sends its Link Status and
0.4 ms later its Device_annce; the Rust bulb's radio takes both, but the Rust
bulb does not pass the announcement on (its receive queue lost nothing). The
default (20 s) does not hit it. `MIXED_DEBUG=1` prints the frames, the radio's
fate of every dropped frame and, for a `bulb-trace` image, the firmware's record.

These scenarios took over from ones that compared the Rust firmware with a C
firmware on Telink's SDK, which is not public:

| Earlier scenario | What it tested | Now |
|---|---|---|
| rust_radio | Rust radio registers against Telink's driver | `rust_radio`, against the stock driver |
| rust_gp | GP proxy next to Telink's | `rust_gp`, next to the stock one |
| rust_mesh | mixed mesh | `mixed_mesh`, `mixed_chain` |
| rust_parent | a Telink-stack bulb joins through the Rust bulb | `mixed_parent_rust`, and the other way `mixed_parent_stock` |
| rust_touchlink | Rust touchlink target next to Telink's | `rust_touchlink`, next to the stock target |
| rust_touchlink_initiator | Telink's initiator (a test build of the C firmware) takes the Rust bulb | not moved: neither stock nor Rust has an initiator; the scripted initiator of `rust_touchlink` does that part |
| migrate | stock -> C firmware by SWS, NV kept, power cycle | `migrate` (stock -> Rust over BLE OTA), `back_to_stock_ota`, `back_to_stock_ble` |
| ota_awox | Zigbee OTA of the C firmware, layout awox | covered by `ota_rust`; Rust -> stock in `back_to_stock_ota` |
| install, install_stock | the C firmware's own bootloader installs an image | not moved: the Rust firmware has no bootloader of its own (layout awox only) |
| sys, sys_ble | supervision of the C firmware (crash counter, safe mode, watchdog, power-on sequence) | covered for Rust by `rust_fw` (watchdog, power cycles, factory reset sequence) and `rust_diag` (reset cause) |
| ble_diag | GATT diagnostic service of the C firmware | `ble_diag`, on the Rust firmware (the same layout, plus the counters characteristic) |
| sense, sense_core | RF motion sensing of the C firmware | not moved here: `rust_sense` runs the Rust firmware's |
| conformance, conformance_clang | the emulator against C code of known behaviour, built with Telink's compiler | the checks are `tc32emu` unit tests on hand-assembled code (see above) |
| stallprobe | the CPU stall against Telink's own stall code | not moved: it needs Telink's driver library; `tc32emu`'s `stall` tests check the model |

### Stress scenarios (`cargo stress`)

A router-heavy house mesh: emulated bulbs of any images plus scripted
routers ("plugs"), the coordinator as a concentrator (many-to-one every 30 s,
source routes, discover-route on its data frames), traffic to and through the
bulbs, a lossy and noisy channel, rooms switched off at the wall, broadcast
storms.

```sh
cargo stress                                                     # 4 scenarios x stock, rust, rust+stock
cargo stress -- --full --out stress-results.md                   # 9 bulbs
cargo stress -- --sets rust stress_churn --dump /tmp/a.txt
cargo sims -- stress_diag --cpi 24 --image dut=path [--image mix=path]      # one image set (stress_traffic's phases, the Diagnostics counters)
```

Options: `--cpi` (24 by default here), `--jobs` (4), `--seed` (channel model
and traffic; `STRESS_SEED` for `cargo sims`), `--sets` (`stock,rust,rust+stock`;
`a+b`: every second bulb runs `b`), `--stock/--rust PATH` (frozen copies of
the images), `--dump` (every number but wall time, to compare two runs). `STRESS=full`
selects the full house for `cargo sims`. Debugging: `STRESS_DEBUG=n` (failed
messages with their frames, lost relays), `STRESS_TRACE=t0-t1` (every decoded
frame in that span), `STRESS_LIGHT=1`.

`STRESS_ACCOUNT=1` (`=2`: with every frame) accounts, per phase, for each
relayed frame a bulb acknowledged and never passed on, and for each MAC
retransmission: why the attempt before it got no acknowledgement. Sources:
every bulb radio's fate log (each frame that reached the radio and what became
of it: "collision", "off at start: transmitting", "BLE mode", ...) and, for a
Rust image built with `cargo xtask build --profile bulb-trace` (`target/tc32-trace`,
not for real bulbs), the firmware's own record of every frame, flash write and
BLE event.

Fault hooks, off unless a scenario installs them:

- `air::Channel`: per receiver at frame start a `Fate` (`Ok(rssi)`, `Lost`,
  `Corrupt(rssi)`); `chan::ChanModel` implements it from one seeded stream:
  per-link RSSI and loss, a base loss, interference bursts.
- `Node::inject_rx_bad_fcs`: the frame occupies the air and the receiver and
  arrives with a bad FCS.
- `World::power_off` / `power_on`: a bulb without power does not run, send or
  receive; power-on is a reboot at the current air time.
- `Coord::nwk_discover`: the discover-route field of its data frames.

`stress_diag` reads every bulb's Diagnostics counters over ZCL before and after
the traffic phases and holds them against the air (MacTxUcast, retries,
broadcasts against the bulb's own frames; RelayedUcast plus lost relays against
the frames it acknowledged for relaying).

### Tools in `scenarios/examples`

- `device_model -- rust=image.bin`: what a coordinator learns in an interview
  (node descriptor, Basic, endpoints, every attribute) as JSON, the input of
  `tools/z2m-generated-definition.mjs` and `tools/z2m-converter-check.mjs`.
- `stack_depth -- image.bin`: how deep the main and interrupt stacks go while
  a bulb joins. `SIM_STACK=1` makes `rust_ble`, `ble_mesh`, `ota_rust`,
  `rust_staging` and `parent_load` print it too.
- `stock_profile`, `stock_color`: the profile of a board (pins, PWM, curves,
  colour sweeps) taken from an image, as in `analysis/profiles/`.

## Speed and `--cpi`

Nearly all the time goes to the instruction loop: the firmware runs its main
loop flat out, so there is no idle time to skip. One bulb alone runs about
seven times faster than real time on a laptop (10 s simulated in about 1.4 s,
release build); a scenario with nine bulbs is correspondingly slower. The
emulator crates are built optimised even in the dev profile, so
`cargo test` needs no `--release`.

`--cpi` is the number of clock cycles charged per instruction. 3 (the
default) is the chip's; a higher value makes the emulated CPU slower in
simulated time, so fewer instructions are emulated per simulated second and a
run takes less wall time. Firmware with hard deadlines then misses them: at
`--cpi 24` Zigbee logic still behaves the same (the conformance suite gives
the same verdicts), but BLE connection events need `--cpi 3`. Above 24 tests
start to fail for the emulator's sake, not the firmware's.

`cargo run --release -p zbnode --example bench -- image.bin [shift] [ms] [cpi]`
runs one bulb alone and prints the wall time and a digest of the final state
(cycles, registers, SRAM, frames sent): equal digests before and after an
emulator change are a quick check that nothing changed.

## The emulator

### API

`Machine` is a plain struct with public fields (`r`, `regs`, `sram`,
`analog`, `cycles`, `cpu_hz`, `boot_slot`, `asleep`, the flags, `mode`, ...).

- `Flash::new(size)` / `Flash::new_jedec(size, jedec)`; `Machine::new(flash,
  boot_slot, cpi)` owns the flash (`m.flash.mem`, `m.flash.uid`, ...).
  `Machine::with_config(flash, slot, cpi, Config)` takes the settings
  explicitly; `new` reads them from the `TC32EMU_*` environment variables once
  per process.
- `m.reset(boot_slot, cause_wd)`, `m.step()`, `m.run(max_cycles, &[Range],
  check_every)`, `m.run_ms(target_ms, &[Range])`, `m.ms()`, `m.stimer_now()`,
  `m.read/write`, `m.reg_read/reg_write`, `m.take_irq`, `m.irq_pending`,
  `m.pad_levels`, `m.symbolize`, `m.set_symbols`.
- `Error` = `WatchdogReset | SoftwareReset | Emu | Stop | Other`.

### Hooks: `Rc<dyn Fn(&mut Machine, ...)>`

Peripheral models (the radios, the node) are hooks on register and memory
access, time updates, interrupts and resets. Every hook receives the machine;
the machine clones the `Rc` out of its slot and calls it, never emptying the
slot, because models call back into the machine through the same hook chain
(a register write from inside a register write hook goes through the whole
chain again). Chaining:

```rust
let prev = m.reg_write_hook.clone();
m.reg_write_hook = Some(Rc::new(move |m: &mut Machine, o, size, val| {
    if o == 0x602 && size == 1 && val == 0x88 { return Err(stop_err("sram boot")); }
    match &prev { Some(p) => p(m, o, size, val), None => Ok(false) }
}));
```

A hook with state keeps it in `Cell`/`RefCell`; don't hold a borrow across a
call back into the machine. Read hooks return `Result<Option<u32>>`
(`Some(v)`: handled), write hooks `Result<bool>`.

For speed, `mem_read_hook_below` / `mem_write_hook_below` say from which
address on a memory hook does nothing, and `reg_hook_mask` lists the register
bytes the hook chain acts on; any other access skips the chain. **A hook that
starts acting on another register must add it to the mask.**
`ZBNODE_REG_MASK=0` turns the mask off for a comparison run.

### Fidelity

- Integer widths, wrap-around and order of operations follow the reference
  implementation the port came from, so a run is cycle for cycle the same.
  Rust never fuses `x*y + z` on its own; the two places where the reference
  does are written with `mul_add`.
- The radio register writes and their order, the timings of the
  acknowledgement (161–163 µs after a frame) and of BLE events are modelled
  after the chip's vendor driver (its register values and order were compared
  with it).
- CPU stall (Idle mode: 0x80 written to 0x6f): the CPU clock stops, timers,
  watchdog, PWM and the radio go on; an interrupt source in the wake mask at
  `0x78` wakes it. Time jumps to the next event that may wake it (at most
  1 ms per jump).
- The ADC's Misc channel takes its input from the high nibble of analog
  0xe8 on the 8258 and of 0xeb on the 8278 (`Chip::adc_misc_input`; the SDK's
  `adc.h` of each chip). VBAT (input 0xf) gives the codes of `TC32EMU_ADC`,
  the noise models of the random seed. A GPIO input (1..8 PB0..PB7, 9 PC4,
  10 PC5) gives the code set for it at 0xffe4 if there is one; otherwise, when
  the pin is a GPIO output driven high, the supply `Machine::vdd_mv` (3300 mV,
  the LILYGO T-Zigbee's regulator, by default) through the reference of analog
  0xe7 (0.6, 0.9 or 1.2 V, the last taken as 1175 mV, the vendor's typical
  value) and the pre-scaling of 0xfa, rounded to the nearest code, as the
  vendor's way of measuring the supply wants it (handbook 5.2.1.1); any other
  pin reads `Machine::adc_code`.
- Not modelled: analog front-end details beyond what the firmware reads,
  the USB block, the ADC's settling after power-up and its noise on a GPIO
  input.

### Sleep

What a sleeping chip does comes from public sources (the datasheet, the SDK
headers, a disassembly of the vendor's power management library); none of
it is measured on a board. Of the Outglow images only the sensor's sleeps
(`cargo xtask build --profile sensor`, a sleepy end device on the LILYGO
T-Zigbee: `crates/bulb-tc32/src/sleep.rs`).

The chip is a setting: `Config::chip`, `Chip::Tlsr8258` by default,
`Chip::Tlsr8278` for the register block the model was first written after
(`TC32EMU_CHIP=8258|8278`, `Config::with_chip`, `Node::with_config`). Every
image here is an 8258 image; the bulbs' Rust image and the original
firmware read none of the registers that differ, so they run the same on
either; the sensor image sleeps as an 8258 does and needs the default.

| | 8258 | 8278 |
|---|---|---|
| wake enables in analog 0x26 | pins 0x10, core 0x20 (suspend only), 32 k alarm 0x40, comparator 0x80; 0x08 is the pin filter and wakes nothing | pins 0x08, core 0x10, alarm 0x20, comparator 0x80 |
| 32 k alarm | the word at 0x754, latched by bit 3 of 0x74f (reads back clear) while the tick mode at 0x74c has bits 3 and 2 set (the library writes 0x2c) | the word at 0x74c, set by bit 3 of 0x74b |
| 32 k counter | analog 0x40..0x43 | the word at 0x750; bit 5 of 0x74b follows the clock |
| calibration | 0x750 (16 bits): system timer ticks in 16 cycles of 32 k, 7812; a new result 16 cycles after the reset or a write to it, while bit 7 of 0x74c is set (0x74c resets to 0x90) | the word at 0x754 |
| analog 0x44 | the wake status, cleared by writing ones; a wake source that is enabled and due shows there before the sleep too | the wake status, set by a wake only |
| deep sleep keeps of the SRAM | `Config::retention`: analog 0x7e = 0x61 8 KB, 0x43 16 KB, 0x07 32 KB, 0x80 and any other value nothing | 32 KB for every value |
| deep sleep wake | a reset; with retention (0x7e & 0x7f != 0) the image is not loaded from flash again | a reset, the image loaded again |
| analog registers kept through a deep sleep | `Config::analog_kept`: 0x0e..0x15, 0x1f..0x20, 0x21..0x24, 0x26..0x2a, 0x35..0x39, and through retention also 0x0c, 0x33, 0x7e..0x7f, 0x87 | none |
| suspend | with bit 0 of analog 0x34 set (the library writes 0x87) the registers of `Config::suspend_lost` read 0 after the wake: 0x400..0x4ff, 0xf00..0xfff, 0x1200..0x12ff | all registers kept |

Analog 0x3a..0x3c outlive every reset on both. Settings that stand for what
the sources only let one infer, or do not say: the SRAM the 8 KB and 16 KB
modes keep (the lowest blocks), the rows 0x21..0x24, 0x26..0x2a, 0x7e..0x7f,
0x0c, 0x33 and 0x87 of `analog_kept`, the extent of the register blocks in
`suspend_lost`, and `Config::alarm_reads_back` (what a read of 0x754 gives:
the word written, or 0).

On both chips:

- Suspend (0x81 written to 0x6f with analog 0x7e = 0) and deep sleep (analog
  0x7e != 0): the CPU, the system timer, the timers and the watchdog stand,
  the 32 k counter goes on. The firmware sets the system timer again from the
  32 k difference. Pins wake by the masks in analog 0x27..0x2a and the
  polarity in 0x21..0x24; the status is left in analog 0x44 and in `m.wakes`.
- The machine's clock (`m.ms()`) and the 32 k counter run through the reset
  of a deep sleep wake, so a scenario world follows a node through a deep
  sleep; any other reset starts both at 0. A run to a time ends there when
  the machine wakes from a deep sleep on the way.
- The 802.15.4 model: a frame that starts or ends while the node sleeps is
  lost (`rx_log` fate and `dropped` reason `node asleep`), so no
  acknowledgement can follow; a transmission from a sleeping node is an
  assertion failure. The BLE model does not know about sleep.
- `m.sleep_hook` is called on every step of a sleep (at most 1 ms each) and
  may shorten it; the radio and the pressed pins hang on it. A sleeping
  machine run to a time stops at the first cycle at or after it, so a sleeping
  node never holds a lockstep up and its state at a step does not depend on
  how the steps were cut (`ZB_PARALLEL=1` gives the same totals and capture).
- Totals since the start or the last `reset_activity`: `m.activity()` (awake
  cycles and time, that is everything but sleep and stall, time in suspend,
  deep sleep and stall, `slept`: the time in each kind of sleep, `Sleep`
  (suspend, deep sleep keeping nothing, at most 8, 16 or 32 KB of SRAM, by
  what the mode keeps in `Config`), split by whether the 32 k clock runs
  (`k32_ms`: a timer or comparator wake is enabled in analog 0x26, the
  library's rule for keeping the 32 k RC on, power management reference 4.1)
  or not (`pad_ms`: pads alone), wakes per source, flash programs and erases
  with the busy time of `TC32EMU_FLASH_T*_US`), `radio.activity(&m)` (`rx_on_ms`: the
  receiver on and the node awake; `tx_ms`: air time of its own frames;
  `tx_mode_ms`: time in TX mode by the registers), both in
  `Node::activity()` and `World::activity(id)`. Times, not charge: the
  currents are in `power/currents.toml` (next section).
- `Node::press(pin, level, at_ms, for_ms)` / `World::press(id, …)` hold a pin
  at a level for a while; a sleeping node wakes on the first cycle of the
  press. `World::wakes(id)` lists the wakes in world time.

`sleepy_node` runs the vendor library's suspend sequence for the 8258 in a
hand-assembled program (calibration wait, counter read, the analog and timer
writes in the library's order, the system timer set again after the wake, the
radio set up again), and a node that wakes from a deep sleep with retention
into its reset vector.
`sleepy_sensor` runs the sensor image, our firmware, through the same: it
joins the scenario's coordinator, which holds every frame for it until it
polls (`Coord::holds_for_sleepy`: a MAC Data Request from its short address
takes one, with the frame pending bit in the acknowledgement and in the frame
while more wait, for 7.5 s), then sleeps deep with 32 KB of retention
between the deadlines of its stack and suspends through the 20 ms of each
conversion, polls its parent every 5 s once the three minutes of fast polling
after the join are over (`ED-08`), wakes on PD7 and reports in that wake, and
goes on from its reset vector after every deep sleep with its stack in SRAM
(no new association or Device_annce, one NWK frame counter after another).
Its reports are the stack's, made from the changes its application
announces and sent to its bindings: on the Device_annce of an end device the
coordinator of this scenario (and of the website's emulator) binds what
`Coord::binds` names to its own endpoint 1, Temperature Measurement, Power
Configuration and Poll Control of endpoint 1 here, once per device, as a coordinator binds
what it configures when it interviews a device; every other scenario's
coordinator binds nothing. Read Attributes, held until the sensor polls,
gives its battery and Basic's power source, battery. The battery is the
chip's supply as its ADC reads it from PB6 driven high (`Machine::vdd_mv`,
the T-Zigbee's regulated 3.3 V: 3.3 V and 100 % of one cell behind the
regulator); the scenario times each reading (`adc::millivolts` from its entry
to its return, 0.29 ms, one per sample), then lowers the supply to 3.1 V and
reads 3.1 V and 66 % after the next sample. Poll Control (ZCL8 3.16): the
coordinator writes a Check-inInterval of a minute and answers the Check-in
it gets a minute later with a Check-in Response that starts fast polling for
10 s (`Coord::check_in_rsp`); the sensor polls every 0.5 s while it waits and
for those 10 s, then every 5 s again, checks in again one interval after the
first, and a Fast Poll Stop of the coordinator (`Coord::fast_poll_stop`) is
answered SUCCESS and ends its fast polling at once; the interval is written
back to an hour.
Asleep 0.9984 of the time with its polls. Then the
scenario puts the coordinator out of its reach (`Air::block`): the third
frame in a row that is not acknowledged (two polls and a report in the run)
makes the sensor take its parent for lost and scan the channels (`ED-09`); with the coordinator back, which answers the
secured Rejoin Request of a device it knows only in this scenario
(`Coord::answers_rejoin`, held for the sleepy child like any frame), its
next session after the 30 s back-off rejoins it, polls for the Rejoin
Response, announces itself and goes on polling every 5 s. Last, an hour of
its steady state, past the half hour after the start at which a device that
listens stores its first diagnostics snapshot, programs and erases nothing in
its flash (`PWR-08`: a sleepy end device writes NV on events and for the
bounds of its frame counters only, the flash tally of `Machine::activity`).

Not modelled: the time a wake takes (the delays of analog 0x1f and 0x20, the
crystal start), what a suspend does to the DFIFO and PWM registers, the flash
in power-down, the reset values the radio registers return to (they read 0),
the need for bit 2 of 0x6e beside the core wake enable, the pin filter, the
8278's own comparator bit (0x40 in its header; the model keeps 0x80 for it).
The system timer's start bit and interrupt mask keep their 8278 places (0x74a,
0x748) inside the machine on both chips; `zbnode` maps the 8258's 0x74f and
0x74c onto them.

### Currents (`power/`)

`currents.toml` is the one file of currents for the emulator page's estimate
(`site/src/emulator/power/`, generated into `currents.gen.ts` by the crate's
test, `POWER_WRITE_TS=1` rewrites it) and for an energy budget in Rust. Each
entry is a state with any of min, typ and max, its unit, the condition the
figure holds for and the source that prints it: the datasheet (DS-TLSR8258-E18
1.0.1, Tables 15-3 and 15-7), the SDK handbook (AN-21112300-E2 1.0.1, 4.1.1,
4.2.8.1) or the board's schematic. A state no source gives stays with its
numbers empty (TX at +10.46 dBm, the stall, every sleep with the 32 k RC
running, the board beside the chip) and `parse` refuses a number without a
source. `charge(&[(entry, ms)])` sums time by current as an interval in mA·ms
(the lowest figure given to the highest) and names, apart from the sum, every
state that took time and has no current.

`power::budget` turns the emulator's times (`budget::Times`: awake, stall,
each sleep with pads alone and with the 32 k clock, RX on, TX mode and air
time, the TX level, flash program and erase) into the rows the page's
estimate has, plus the board's two regulators and the rest of the board, each
with its interval and its charge (`Budget::of`, `table`, `summary`). A sleep
with the 32 k clock that has no figure gets the same sleep's pad-wake figure as
a floor, marked as an inference and kept out of the sourced sum. `life(mAh,
floor)` gives the longest life the sourced figures allow, and a shortest one
only when no state is missing. `sensor_day` runs the sensor image for an hour
in each of three settings: as built (poll 5 s, report 30 s), and the ticket's
two, a report every 5 minutes with a poll every 7.5 s or every hour, which the
coordinator configures by Configure Reporting and Set Long Poll Interval. It
prints the budget per day and holds the times, wakes, frame counts, flash
writes and the chip's sourced mean current per hour to limits, the hourly poll
to a tenth of the 7.5 s poll's receiver time or less. `sensor_day_full`
(weekly) runs a day of each, in about a minute. The results, the battery life
per mAh and the unknowns are in `power/energy.md`.

### zbnode

One emulated bulb: the image on the chip, the 802.15.4 radio model
(`radio154.rs`), the BLE radio, the scripted BLE commands (`blespec.rs`) and an
optional register trace (`ZBNODE_REG_TRACE=<file>[,<t0 ms>,<t1 ms>]`). As a
library (`Node::new`, `step_run`, `inject_rx`, `reboot`, `soft_reset`) the
scenarios use it in-process; the binary speaks a line protocol on stdin and
stdout. Opt-in diagnostics on stderr: `ZBNODE_FLASH_LOG`, `_RF_LOG`,
`_ANA_LOG`, `_BLE_LOG`, `_FLASHW_LOG`, `_TRACE`, `_MEMW`, `_PCTRACE_AT`.

### Scenario internals

| Module | What |
|---|---|
| `image.rs` | an image and its link offset (from the ELF next to it, else a prologue heuristic) |
| `air.rs` | the shared 802.15.4 air: conservative lockstep of all nodes, collisions, peers |
| `station.rs` | a scripted node: MAC queue, carrier sense, retries; frame builders where every field can be forced (`Tx`) |
| `coord.rs` | the coordinator and Trust Center (key update and switch, per-key APS counters, permit joining, many-to-one) |
| `peer.rs` | scripted routers with link status, end devices joining through the bulb |
| `frames.rs`, `crypto.rs` | frame parsing and building; AES-CCM*, MMO, HMAC-MMO, SHA-256 |
| `session.rs` | one joined bulb: join, run/wait/collect, ZCL/ZDO requests, the light, a sniffer that learns keys and addresses |
| `runner.rs` | the conformance runner: one joined bulb per (image, session), baseline and alive check between tests |
| `spec/`, `ble/spec/` | the Zigbee and BLE tests |
| `sims/` | the integration scenarios |

The coordinator is deliberately independent of the stack under test: its
crypto is the emulator's AES, its frames are built and parsed here, not by
`crates/zigbee`. A mutation of the firmware's crypto changes only the bulb,
which the scenario then sees.
