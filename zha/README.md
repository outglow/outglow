# ZHA quirk

`outglow.py` is an optional quirk for Home Assistant's ZHA integration and
bulbs running Outglow (manufacturer `Outglow`, models `outglow-dimm`,
`outglow-tw`, `outglow-rgbtw`, `outglow-rgbw`, `outglow-ebf`). Without it ZHA
already shows what the bulb says in standard ZCL: the light, identify,
occupancy and its timeout, the start-up behaviour and level, the router values
on endpoints 2–6 (Analog Input) and whether Bluetooth runs (endpoint 10,
Binary Input). The quirk adds the standard objects ZHA has no entity for
(Binary, Analog and Multistate Value on endpoints 7–9) and what the standard
cannot express.

Tested with Home Assistant 2026.12.0 (zha 2.5.2, zigpy 2.5.2, zha-quirks
2.5.1). It uses the quirks v2 builder (`zhaquirks.builder.QuirkBuilder`; on
older releases it falls back to `zigpy.quirks.v2`).

## Install

1. Copy `outglow.py` into a folder in the Home Assistant configuration
   directory, for example `/config/custom_zha_quirks/`:

   ```sh
   mkdir -p /config/custom_zha_quirks
   curl -fsSL -o /config/custom_zha_quirks/outglow.py \
     https://raw.githubusercontent.com/outglow/outglow/main/zha/outglow.py
   ```

2. Point ZHA at it in `configuration.yaml`:

   ```yaml
   zha:
     custom_quirks_path: /config/custom_zha_quirks/
   ```

3. Restart Home Assistant. The log says `zhaquirks: Loaded custom quirks`.
   A bulb paired before shows the quirk after the restart; if an entity is
   missing, use *Reconfigure* on the device page. The device page's
   *Zigbee info* shows the quirk as `outglow:(Outglow / outglow-dimm)`.

To remove it, delete the file (or the `custom_quirks_path` line) and restart.

## What it adds

Settings (category *configuration* unless said):

| Entity | Kind | What |
|---|---|---|
| Allow end devices to join | switch | endpoint 7, Binary Value: off, no end device joins through the bulb; those there stay |
| Bluetooth window after power-on | number 1–1440 min | endpoint 8, Analog Value: how long Bluetooth runs after a power-on in the *power on window* mode |
| Bluetooth | select | endpoint 9, Multistate Value: always on / power on window / off (its StateText). A factory reset sets it back to always on. |
| Motion sensing | switch (no category) | the experimental motion sensing from the radio between bulbs: on writes a probe rate (the last one, else 5/s), off writes 0 |
| Motion sensitivity | number 0–100 | every link at once; set by hand it turns the automatic calibration off |
| Motion automatic calibration | switch | a day after the switch-on every link takes the sensitivity of its quietest hour |
| Motion self-tuning | switch | once a day a small step after the background noise |
| Calibrate motion sensing (room empty, 60 s) | button | the bulb refuses it while motion sensing is off |
| Stop the motion calibration | button, disabled by default | |
| Motion probe rate (advanced) | number 0–10 /s, disabled by default | 0 is off |
| Motion activity reports (advanced) | number 0–5 /s, disabled by default | not stored by the bulb: back to 0 after a power-on |
| Clear diagnostics counters | button, disabled by default | every counter back to 0 |

The quirk has ZHA configure the reports of the three settings on endpoints
7–9 (their PresentValue, reportable on every generic object), so a setting
changed elsewhere, a factory reset included, shows up at once. ZHA binds 12
clusters of the bulb; its binding table takes 16 (an older firmware took 8
and refused the bindings of endpoints 7–10 with TABLE_FULL).

Diagnostics (category *diagnostic*):

- enabled: uptime, last start cause, restarts, watchdog restarts, MAC unicasts
  sent / retries / failed, noise floor (unknown during the first minute),
  next hop to the coordinator and the link cost to it, longest main loop
  round, motion calibration time left, motion links (how
  many bulbs it senses with), and a *Refresh diagnostics* button;
- disabled by default: the other standard Diagnostics counters (ZCL 3.15),
  the manufacturer-specific counters (relay drops, broadcasts, channel
  access, queues, RSSI histogram, Bluetooth connections, flash), the network
  parameters (channel, PAN id, extended PAN id, parent, depth, key sequence,
  frame counter, update id), the worst-case timings and free stack, the last
  Network Status codes, and *motion links seeing motion*.

Nothing polls these values (that costs radio time): ZHA reads them all when
the bulb joins and the enabled ones again when Home Assistant starts. Press
*Refresh diagnostics*, or call `homeassistant.update_entity` on an entity
(e.g. from an automation), to read them now.

## What it does not add

- What ZHA shows already: the light, occupancy and its timeout, start-up
  settings, the router values of endpoints 2–6 (relayed frames lost, MAC
  retries per APS message, radio time lent to BLE, router neighbours,
  end-device children), and *BLE running* (endpoint 10). So the
  manufacturer attributes `0x5003` (neighbours), `0x5004` (children) and the
  standard `0x011B` (average MAC retries, rounded) get no second entity.
- Structures that are not one value: the neighbour table (`0x5050`–`0x5053`),
  the event log (`0x5058`–`0x505D`), the black box (`0x6000`–), the per-link
  motion data (`0xFC5E` `0x0002`, `0x0005`, `0xFF47`; only their count is
  shown). Read them with the Zigbee2MQTT converter or `outglow diag`/`outglow
  box`, or from ZHA's *Manage Zigbee device* dialog.
- `0xFC5E` `0xFF43` (the same as Occupancy), the Z2M converter's computed
  values (link health, retry rates, room occupancy) and its polling options.
- Images without Bluetooth (no endpoints 4, 8–10) or built with `--no-sense`
  get the quirk without those entities; `outglow-sensor` (the end device) is not covered.

## Test

`tools/e2e/zha/` runs the quirk against the real firmware in the emulator:
`cd tools/e2e/zha && uv run run.py` (in-process ZHA, the versions above), add
`--ha` for a smoke test in Home Assistant in Docker. See `run.py`.
