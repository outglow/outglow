# Outglow

Open firmware for Zigbee smart bulbs built on the Telink TLSR8258 chip, such
as the **EGLO Connect.Z** filament bulbs (AwoX modules). It replaces the
closed vendor firmware **over the air**, without opening the bulb: the first
time over Bluetooth LE from the original firmware, after that over Zigbee OTA.

Written from scratch in Rust, with no vendor code: the chip start-up, the
802.15.4 and BLE radio drivers, a Zigbee PRO stack and the light itself.

> **Status: experimental.** Outglow runs on a real bulb in a real home network,
> but on one bulb so far. Expect bugs. Flashing a bulb is at your own risk;
> read [Flashing](#flashing) first.

## What it does

- **Zigbee 3.0 router**: Basic, Identify, Groups, Scenes, On/Off, Level,
  Color Control (tunable white and colour lamps), OTA client, touchlink target,
  Green Power proxy, end-device parent. Network and APS security, install codes.
- **A router you can look into**: the ZCL Diagnostics cluster with all its
  counters plus manufacturer attributes (neighbour table with link quality,
  routes, event log, noise floor, stack depth, a black box of the last frames
  and attempts). A [Zigbee2MQTT converter](z2m/outglow.mjs) shows them.
- **Steadier routing**: link cost from measured delivery with smoothing and
  hysteresis, so routes do not flap.
- **Bluetooth LE kept**: the bulb still speaks the vendor app's profile, so the
  vendor app and the BLE update path keep working; BLE can be switched off or
  limited to a window after power-on from Zigbee.
- **Motion sensing (experimental, off until switched on)**: the bulbs can
  notice people moving from how the radio signal between them changes, and
  report it as occupancy. Switch it on in at least two bulbs in a room (the
  converter's `motion_sensing`), then let it calibrate itself for a day, or
  calibrate it by hand with the room empty. In the emulator only so far, not
  yet run on a real bulb.
- **Behaves like the original** where it matters: the same brightness and
  colour curves, the same power-on behaviour and factory-reset sequence
  (checked against the original firmware in the emulator).
- **21 boards** (white, tunable white and colour lamps):
  [`crates/bulb-tc32/boards.tsv`](crates/bulb-tc32/boards.tsv).

## Repository

| Path | What |
|---|---|
| `crates/zigbee` | Zigbee PRO stack, `no_std`, no allocation, no `unsafe`; generic over its HAL and its application, with no light in it |
| `crates/zigbee-light` | the lamp on the stack, a pure light: On/Off, Level, Color Control, Scenes, the light side of Identify and Groups, the lamp's attribute tables |
| `crates/zigbee-sense` | the bulb's motion sensing on the stack, an application around the lamp |
| `crates/zigbee-bulb` | the Outglow bulb's application around the lamp: the standard objects on endpoints 2 to 10 (diagnostics and the BLE settings), the BLE counters of Diagnostics |
| `crates/zigbee-sensors` | measurement and sensing clusters for an application on the stack: Temperature, Relative Humidity, Illuminance, Occupancy, one feature each |
| `crates/zigbee-sim` | the simulated network the tests of the stack and its applications run on (not published) |
| `crates/zigbee-examples` | devices other than the lamp on the core alone, the proof that it is generic: a mains-powered plug (not published) |
| `crates/ble` | BLE link layer, ATT and the vendor mesh/OTA profile |
| `crates/bulb-core` | the light: curves, colour, persistence, factory reset |
| `crates/bulb-tc32` | the firmware for the chip: start-up, radio drivers, flash |
| `crates/bulb-sim` | host-side model of the bulb for tests |
| `emulator/rs` | TC32/TLSR8258 emulator and the scenario tests (whole bulbs on a simulated air) |
| `crates/outglow` | the `outglow` command: flash a bulb over BLE, read its diagnostics and black box, inspect images |
| `crates/outglow-image` | image formats: ELF to flash image, header and CRC, Zigbee OTA files, boards |
| `xtask` | `cargo xtask`: build the firmware, board tables, OTA index, mutation tests |
| `site` | the website and the web flasher |
| `ota` | the Zigbee2MQTT OTA index |
| `z2m` | Zigbee2MQTT external converter |
| `tools` | stock image extraction from the vendor app, Zigbee2MQTT converter checks |

## Building

The TC32 core of the TLSR8258 has no backend in upstream LLVM, so the build
goes through LLVM bitcode and the [llvm-tc32](https://github.com/goyamamoto/llvm-tc32)
fork. `cargo xtask toolchain` downloads a build of it from this repository's
releases; elsewhere, build it yourself and set `TC32_LLVM` to its `bin`.
Build in the Nix shell of `flake.nix` (`nix develop`), as CI does: rustc's
LLVM shapes the code, so only that pinned rustc gives the same image byte for
byte (`cargo xtask build` warns under any other). Give the flake as the
checkout's directory (`nix develop`, or `nix develop /path/to/outglow` from
elsewhere, a git worktree too), never as `path:/path/to/outglow`: a git flake
copies only the tracked files into the Nix store, a `path:` flake copies the
whole directory with `target/` (gigabytes) and keeps a new copy each time
`target/` has changed, until `nix store gc`.

```sh
nix develop                                    # the pinned rustc, cargo and std sources
cargo xtask toolchain                          # downloads llvm-tc32 (Linux x86-64, macOS arm64)
cargo xtask build                              # dimmable filament bulb
cargo xtask build --board EGLO_ZM_TW-4.62      # any board of crates/bulb-tc32/boards.tsv
cargo xtask build --all                        # every board
cargo xtask build --profile bulb-nosense       # without motion sensing (target/tc32-nosense)
```

An image is built in a profile of `xtask/src/profiles.rs` (`IMAGES`), which
names the firmware's features and the profile of the Zigbee stack it is
built on: `bulb`, the default (`ble`, `sense`, `zigbee/profile-router-light`,
in `target/tc32`, `target/tc32-tw`, ...), `bulb-noble` (no Bluetooth LE,
`-noble`), `bulb-nosense` (no motion sensing, `-nosense`) and `bulb-trace`
(the emulator's diagnostics, `-trace`; not for bulbs); another profile builds
in `target/<board>-<profile>`. The profile of a build is the product, the
stack's profile its role in the network. `--no-ble`, `--no-sense` and
`--trace` stay for one release with a warning, also combined
(`--no-ble --trace` builds `target/tc32-noble-trace` as before).

Other tasks: `cargo xtask boards` (the board table from the stock profiles),
`cargo xtask index` (the Zigbee2MQTT OTA index), `cargo xtask coverage`
and `cargo xtask mutants` (coverage and mutation tests, under Testing).

`cargo xtask clippy` runs clippy with warnings as errors (`--all-targets
--no-deps -- -D warnings`) over the workspace crate by crate (the Zigbee
stack and the lamp bare, with every feature and with each profile), over the firmware
(`crates/bulb-tc32`) with each feature set its tests run with in CI, the
sensor's for its board, over the emulator's workspace and over the
website's emulator (`emulator/rs/web`, a workspace of its own), and CI runs
it; the table is in `xtask/src/clippy.rs`. A lint is switched off only in
`[workspace.lints.clippy]` of `Cargo.toml`, `crates/bulb-tc32/Cargo.toml`
and `emulator/rs/Cargo.toml`, with its reason, never by an attribute in the
code.

The Zigbee stack has no feature on by default, so its tests take the
features the command names: `cargo test -p zigbee` tests the stack without
any, `--all-features` with every one, and `cargo test --workspace` with the
bulb's (`profile-router-light` and
`sense`, which `bulb-sim` names). The profiles are one table,
`xtask/src/profiles.rs` (`cargo xtask test-profiles --list`), held to the
features of `crates/zigbee/Cargo.toml` by xtask's tests. The lamp,
`crates/zigbee-light`, has the stack's features under the same names, only
passed on to the stack, so its tests (the lamp on the simulated network)
take them the same way. The tests of both run on `crates/zigbee-sim`: those
of the stack on a node with no device (`zigbee_sim::plain`), the lamp's with
its model of the hardware (`crates/zigbee-light/tests/sim.rs`).
`cargo xtask test-profiles [--profile <name>]` runs the host tests of the
stack and the lamp once per profile and once without features (`none`), each in a target
directory of its own under `target/profiles/` (about 400 MB each, 2 GB for
all five), and prints a table; CI runs the bulb's profile in the host job
and the others side by side in `host-profiles`. `cargo xtask check-profiles`
runs `cargo check -p zigbee -p zigbee-light` for the chip (`thumbv4t-none-eabi`, `core`
built from source as `cargo xtask build` does it, no link and no
llvm-tc32, in `target/check-profiles/`) for every profile, none, every
feature alone and all of them at once: the features are additive, so each
set must compile. cargo-mutants (`all_features` in `.cargo/mutants.toml`)
tests with every feature. Each list of `cargo xtask mutants` names its own
set: every feature, but none for the Zigbee stack's list `WITHOUT_FEATURES`
(the stubs of `stack/*_off.rs` and the code under `cfg(not(feature))`, which
a build with every feature leaves out) and `profile-end-device` for its list
`END_DEVICE` (what the feature sleepy covers in a build with every feature);
`--all-features`, `--features` and `--no-default-features` test every chosen
list with another set. A mutation of the stack's lists runs the tests of the
stack and of the lamp (`-p zigbee -p zigbee-light`), since the lamp's tests
run the stack's code too; the lamp's own list, `xtask/src/mutants/light.rs`,
runs the lamp's tests, and that of the sensor clusters,
`xtask/src/mutants/sensors.rs`, the tests of `zigbee-sensors` with every
cluster.

`cargo xtask image-hash` prints the SHA-256 of an image built with a fixed
file version and no touchlink key. `xtask/image.lock` holds it for the
dimmable and the tunable white bulb and for the emulator's `bulb-trace` image,
and CI runs `cargo xtask image-hash --check`: a change that only adds a Cargo
feature or a `#[cfg]` leaves these images byte for byte the same, and a
change meant to alter them commits the new lines of
`cargo xtask image-hash --update` and says why (`Image: changed (R), <reason>`
in the commit message, `Image: unchanged` otherwise).

Every build leaves `size.json` and `size.tsv` beside the image: its flash,
the code it copies to RAM and its static RAM, by crate and by module of the
Zigbee stack, read from the linker map. `cargo xtask size` prints the table,
`--against <another size.json>` what differs between two builds, and
`--budget` (in CI) fails when the image needs more than its lines of
`xtask/size.tsv` allow (64 octets of flash, 16 of RAM to spare);
`cargo xtask size --update` rewrites them, with the reason in the commit.
A function inlined into another counts for its caller, so a bucket is exact
only as the difference between two images.

`cargo xtask web` builds the website's emulator (`emulator/rs/web`, its own
workspace) for `wasm32-unknown-unknown` with `wasm-ld` and runs `wasm-opt -O3`
(both in `nix develop`) into `emulator/rs/web/pkg/webemu.wasm`, printing its
size linked, optimized and gzipped and its SHA-256. The paths of the checkout
are remapped and the crates' metadata named after them, so every checkout
builds the same module. It fails when the module imports anything (some part
of `std` that needs a system got onto the page's path) and when it is larger
after `wasm-opt` or gzipped than `xtask/web-size.tsv` allows;
`--write-budget` rewrites that line, with the reason in the commit.
`--no-opt` skips `wasm-opt` and the budget.

Output in `target/tc32*/`: `bulb-tc32-ota.bin` (BLE update image) and
`bulb-tc32.ota` (Zigbee OTA file). Only `bulb-tc32` reads the board, so the
crates under it (`core`, `zigbee`, `ble`, ...) compile once per set of
features into `target/tc32-cargo/`, for every board; `--all` then compiles
`bulb-tc32` for the other boards side by side, each in a copy of that
directory.

## Testing

```sh
cargo test --workspace     # the stack and the light on the host
cargo nextest run --workspace  # the same, each test in a process of its own: half the time (CI)
cargo sims                 # whole bulbs in the emulator, all on Outglow
cargo spec                 # conformance tests with expectations from the specifications
```

Several scenarios compare Outglow with the original firmware (`cargo
sims-stock`, or `cargo sims -- --firmware stock` for the mixed networks too;
by default every bulb runs Outglow). That firmware is not in this repository: `tools/extract-stock-images.sh` takes it from the
vendor's Android app on your machine (into `stock/`, which git ignores).
Scenarios whose image is missing are skipped and say where to get it.

### Coverage and mutation testing

Line and region coverage of the host tests (`cargo test --workspace`, and
with `--emulator` the emulator's unit tests) comes from
[cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov), each test in a
process of its own under [cargo-nextest](https://nexte.st) (the counters of
a process are shared by its threads, which fight over them: the power cuts
of bulb-sim took 183 s in threads, 24 s in processes), in a shell of
its own, `nix develop .#coverage`: the official Rust binaries of the same
version, whose llvm-tools read the profiles their compiler writes (nixpkgs'
rustc writes profiles its own LLVM cannot read, and its instrumented tests
crash on macOS). That shell is only for coverage; images are built in
`nix develop`.

```sh
nix develop .#coverage --command cargo xtask coverage             # table per crate, worst files, HTML
nix develop .#coverage --command cargo xtask coverage --check     # and fail below xtask/coverage.tsv
nix develop .#coverage --command cargo xtask coverage --update    # raise the baseline after adding tests
nix develop .#coverage --command cargo xtask coverage --part zigbee:1   # one run alone (--list-parts names them)
nix develop .#coverage --command cargo xtask coverage --parts target/coverage/parts --check   # their exports together
```

The stack and the lamp (`zigbee`, `zigbee-light`) are measured in a run of
their own, as the stack's mutants are judged: the tests of zigbee,
zigbee-light and zigbee-bulb with every feature (a run each), and those of zigbee and
zigbee-light without features and with `profile-end-device` (code such as
the replies cut to one frame exists only without `fragmentation`), since
`cargo test --workspace` builds the stack with the bulb's features only;
zigbee-examples likewise, by its own tests with every feature. The other
crates are measured by the rest of the workspace's tests, run in three
parts (the motion sensing's and bulb-sim's power cuts apart), together with
what the stack's and the examples' runs cover of them (bulb-core under the
lamp's tests, for one). Unit-test
modules (`src/**/tests.rs`, `*_tests.rs`, `src/tests/`) are test code and
not counted, as `tests/` is not.

The HTML report is in `target/coverage/host/html/index.html` (and
`target/coverage/zigbee/html` for the stack). CI runs each run of a
workspace (`--list-parts`) as a job of its own on every push and pull
request, the emulator's among them, and the job Coverage reports their
exports together (`--parts ... --check`): the table goes to the job
summary, each run's HTML report is the artifact `coverage-<run>`, and a crate
whose line or region coverage falls below its baseline in
`xtask/coverage.tsv` fails the job (a ratchet: the baseline only moves up,
with `--update`).

`crates/bulb-tc32` (its own workspace) is measured too: on the host its
register accesses go to a simulated chip (`src/sim.rs`: a logged register
file with the timer, analog bus, MSPI flash, AES engine, RF status and the
BLE TX fifo the drivers wait for; a test can hook every access to play the
other side, and a test that runs 10 s is stopped), and its tests
(`src/tests/`) check the drivers' register writes, their order and values
against the vendor's traced write lists, their timing to the tick, and the
whole bulb: the main loop, and a BLE central on the simulated radio that
connects, reads the device page and logs in like the app. On the chip the
same `reg.rs` primitives are volatile MMIO. What only the emulator reaches:
`boot/start.S` (the assembly start-up before `main`), the linker's memory
layout (`.ram_code` placement, `.noinit`, the stack measured by
`stack.rs`) and real time (interrupt latency, what the radio does on air).
Its mutants run as the bulb with the trace ring (`features` in its
`.cargo/mutants.toml`), so the trace code is mutated too; the code only the
sensor compiles (`src/sensor.rs`, `held_output`, the NV gating of `zb.rs`)
runs with the sensor's features, by `.cargo/mutants-sensor.toml`.

```sh
cargo test --manifest-path crates/bulb-tc32/Cargo.toml      # the drivers on the simulated chip
cargo mutants --manifest-path crates/bulb-tc32/Cargo.toml -j 2
cargo mutants --manifest-path crates/bulb-tc32/Cargo.toml --config crates/bulb-tc32/.cargo/mutants-sensor.toml -j 2
```

Mutation testing: [cargo-mutants](https://mutants.rs) (in `nix develop`;
config in `.cargo/mutants.toml`) changes the code one small step at a time
and checks that the tests of the crate notice.

```sh
cargo mutants -p sense -j 2                       # every mutant of a crate; results in mutants.out/
cargo mutants --in-diff <(git diff main) -j 2     # only the lines a change touches
cargo xtask mutants-report mutants.out            # the table per crate, the missed mutants
cargo xtask mutants                               # the hand-written mutations of xtask/src/mutants/
```

Mutation testing is a tool, not a check: no pull request, push or schedule
runs it, and a missed mutant fails nothing. `.github/mutants-diff.sh <diff>
<output dir>` runs the mutants of a change's lines locally; the workflow
`mutants.yml`, started by hand, runs every mutant of the workspace in 21
parts, with the table per crate in the summary of the job `report`. The hand-written mutations of `cargo xtask mutants` stay: they
break behaviour the specifications describe (a counter not counted, a frame
not relayed, a timeout of the wrong length) across whole statements and
constants, which cargo-mutants' operator and return-value mutants do not
reach. The test infrastructure (bulb-sim, memcap, zigbee-sim) is not mutated, nor is
the outglow command's glue to the Bluetooth adapter and the MQTT broker
(`flash/bt.rs`, `diag/mqtt.rs`, left out of the coverage too: it needs a
bulb or a broker; the logic behind it runs on fakes in the tests),
bulb-core's mutants run bulb-sim's tests too, and the stack's run the lamp's
tests too (they run the stack's code as well; the hand-written lists of the
stack do the same):

```sh
cargo mutants -p bulb-core --test-package bulb-core,bulb-sim --timeout 120 -j 2
cargo mutants -p zigbee --test-package zigbee,zigbee-light -j 2
```

Every host test binary runs on memcap's capped allocator (4 GiB,
`OUTGLOW_TEST_MEM_LIMIT_MB`): a mutant that makes a test allocate without
end stops there; bulb-tc32's tests (another workspace, which cargo-mutants
copies without memcap) stop at a million register accesses in one test, or
after 10 s.
Locally, keep `-j` at 2 on a laptop.

## Flashing

1. **First time, over BLE from the original firmware**: the web flasher on
   the website (Chrome or Edge), or from a computer:

   ```sh
   cargo run --release -p outglow -- ble scan
   cargo run --release -p outglow -- ble push <bulb> target/tc32/bulb-tc32-ota.bin --allow-outglow --confirm-write
   ```

   The image must match the bulb's board and hardware revision (the flasher
   checks). Power the bulb off and on just before, and keep it powered.
2. **Afterwards, over Zigbee OTA** from your coordinator (e.g. Zigbee2MQTT).
3. **Going back**: the original firmware can be sent back the same way.

The bootloader of the bulb is the vendor's and is never touched.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). The emulator core ported from
tc32-devtools stays under the Apache License 2.0, see [NOTICE](NOTICE).

EGLO, AwoX, Telink and Zigbee are trademarks of their respective owners.
Outglow is not affiliated with or endorsed by any of them.
