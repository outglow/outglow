# Zigbee2MQTT end to end

The live counterpart of `tools/z2m-converter-check.mjs`: the real bulb image
in the emulator, a real Zigbee2MQTT and a real MQTT broker. It checks what
Zigbee2MQTT makes of the bulb on its own and that `z2m/outglow.mjs` works.

```sh
tools/e2e/z2m/run.sh                 # both runs
tools/e2e/z2m/run.sh converter       # one of them: plain | converter
tools/e2e/z2m/run.sh plain --keep    # leave the broker, Zigbee2MQTT and the bridge up
```

Needs Docker, the Rust toolchain (it builds the bridge and the device model
dump) and the image `target/tc32/bulb-tc32.bin` (`cargo xtask build`). A run
takes about a minute (plain) or two (converter); exit status 0 when every
check passed.

## What runs

- `emulator/rs/scenarios/examples/deconz_bridge.rs`: a ConBee II (deCONZ
  serial protocol) over TCP, on the scenarios' scripted coordinator, with one
  emulated bulb running the image in real time. Every run starts a fresh one:
  a factory-new bulb, switched on when the network opens.
- `koenkk/zigbee2mqtt:2.14.4` (pinned by digest in `run.sh`; zigbee-herdsman
  11.3.0, zigbee-herdsman-converters 26.139.0) with adapter `deconz`, port
  `tcp://127.0.0.1:20010`, a fixed network (channel 11, PAN 0x1A62, extended
  PAN `dd…dd`, a fixed key), `enable_external_js: true`, frontend on
  127.0.0.1:8090, base topic `z2m-e2e`.
- `eclipse-mosquitto:2` (2.1.4, pinned by digest) on 127.0.0.1:1890.
- `check.mjs`, run with the Zigbee2MQTT image's node (its `mqtt` and its
  zigbee-herdsman-converters): pairs the bulb (`bridge/request/permit_join`),
  then checks every expose, in the MQTT messages and in the ZCL frames of the
  bridge log (what went to the bulb, what it answered).
- `examples/device_model.rs`: the bulb's own device model (`model.json`), the
  oracle for the names (Description attributes) and the model identifier.

Containers are named `outglow-z2m-e2e-*`, all on the host network. Ports and
places: `BRIDGE_PORT`, `MQTT_PORT`, `FRONTEND_PORT`, `WORK` (default
`$TMPDIR/outglow-z2m-e2e`), `IMAGE`; `NO_BUILD=1` skips the cargo build.

## The two runs

**plain**: no converter. The definition must be the generated one; the
inputs of endpoints 2–6 and 10 must be there, each named (label) after its
Description attribute (the Value objects of endpoints 7–9 have no generated
expose, which is noted, not failed); the light (on, off, brightness: the PWM in the bridge
log); then every expose, as below. The exposes are written to
`plain/exposes-plain.json` and printed.

**converter**: `z2m/outglow.mjs` installed the way `z2m/README.md` says
(`bridge/request/converter/save`), then the bulb paired. Checks: the
definition is the converter's (`source: external`, model and vendor); every
expose the converter has (evaluated from the file, as Zigbee2MQTT loads it)
is in `bridge/devices`, at the default `diagnostics: summary` and at
`full`; the light; every expose at `full`; the device options that write to
the bulb (`bluetooth`, `bluetooth_window`, `motion_activity_rate`); the
black box page (`black_box_read`).

Every expose, in both runs:

- readable (`/get`): a Read Attributes goes to the bulb, it answers every
  attribute with SUCCESS, the state gets a value (every field of a
  composite). UNSUPPORTED_ATTRIBUTE for an attribute read along with the
  expose's own is a note, not a failure;
- writable and readable: `/set` to another value (its frames answered with
  SUCCESS), then `/get`: the value in the state, and each attribute written
  read back with the same bytes;
- actions: the frames they must send (`identify`, `effect`,
  `diagnostics_refresh`, `diagnostics_clear`, `motion_calibrate` start/stop,
  `motion_sensing`);
- state only (computed): a value after the reads and refreshes;
- no error in Zigbee2MQTT's log (`bridge/logging`).

Per run, in `$WORK/<run>/`: `report.txt` (the table), `results-<run>.json`,
`exposes-*.json`, `bridge.log` (every APS frame both ways, `LIGHT` lines),
`data/` (Zigbee2MQTT's configuration, database, `log/`).
