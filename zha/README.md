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

It is for Outglow 1.1.0 and newer (1.0.x had other objects on endpoints
7–9); update the bulb first ([below](#updates-ota)), then remove it from ZHA
and add it again so ZHA reads its new endpoints.

Tested with Home Assistant 2026.12.0 (zha 2.5.2, zigpy 2.5.2, zha-quirks
2.5.1). It uses the quirks v2 builder (`zhaquirks.builder.QuirkBuilder`; on
older releases it falls back to `zigpy.quirks.v2`).

## Install

The quirk is one file, `outglow.py`, in a folder that ZHA is told about. The
site serves the current one at `https://outglow.github.io/zha/outglow.py`
(the same file as here).

### 1. Put the file in the configuration folder

Make a folder `custom_zha_quirks` next to `configuration.yaml` and put
`outglow.py` in it. How you reach that folder depends on the installation:

- **Home Assistant OS or Supervised.** Use an add-on that sees the
  configuration folder:
  - *File editor* or *Studio Code Server*: make the folder
    `custom_zha_quirks`, create `outglow.py` in it and paste the file's
    contents;
  - *Terminal & SSH* (or *Advanced SSH & Web Terminal*): the configuration
    folder is `/config` (`/homeassistant` in some add-ons):

    ```sh
    mkdir -p /config/custom_zha_quirks
    curl -fsSL -o /config/custom_zha_quirks/outglow.py https://outglow.github.io/zha/outglow.py
    ```

  - *Samba share*: copy the file into `config/custom_zha_quirks/` from another
    computer.
- **Home Assistant Container (Docker).** The folder on the host that is
  mounted at `/config` (`-v /path/to/config:/config`), e.g.:

  ```sh
  mkdir -p /path/to/config/custom_zha_quirks
  curl -fsSL -o /path/to/config/custom_zha_quirks/outglow.py https://outglow.github.io/zha/outglow.py
  ```

- **Home Assistant Core (a Python virtual environment).** The configuration
  folder, by default `~/.homeassistant` of the user Home Assistant runs as
  (`-c` on its command line says otherwise).

### 2. Point ZHA at the folder

In `configuration.yaml`; the path is the one Home Assistant itself sees, so
`/config/custom_zha_quirks` on Home Assistant OS, Supervised and Container,
and the full path on Core (e.g. `/home/homeassistant/.homeassistant/custom_zha_quirks`):

```yaml
zha:
  custom_quirks_path: /config/custom_zha_quirks
```

There can be only one `zha:` key in the file: if there is one already (for
the [updates](#updates-ota) below, say), add the line to it.

### 3. Restart Home Assistant

*Settings → System → Restart* (a reload of ZHA is not enough). The log has a
warning from `zhaquirks`: `Loaded custom quirks. Please contribute them to
https://github.com/zigpy/zha-device-handlers` (that is how it says the folder
was read). A bulb paired before gets the quirk with the restart, without
pairing or reconfiguring it again; if an entity is still missing, use
*Reconfigure* on the device page. The device page's *Zigbee info* shows the
quirk as `outglow:(Outglow / outglow-dimm)`.

To update the quirk, replace the file and restart. To remove it, delete the
file (or the `custom_quirks_path` line) and restart: the bulb is back to what
ZHA shows without it, and the quirk's entities stay in the entity list as
unavailable until you delete them there (*Settings → Entities*, filter by the
device).

## Updates (OTA)

ZHA updates Outglow bulbs over Zigbee once it knows where the images are:
the same list Zigbee2MQTT uses, `https://outglow.github.io/ota/index.json`
(see [`ota/`](../ota/README.md)). Add it to the `zha:` key of
`configuration.yaml` and restart Home Assistant:

```yaml
zha:
  custom_quirks_path: /config/custom_zha_quirks
  zigpy_config:
    ota:
      extra_providers:
        - type: z2m
          url: https://outglow.github.io/ota/index.json
```

This does not need the quirk: OTA is a standard cluster, and the list goes
with or without `custom_quirks_path`. ZHA keeps its own lists too, so other
devices go on getting their makers' updates.

After the restart each bulb's *Firmware* entity shows the newest image of
the list as an update. ZHA never installs it by itself (the entity's
automatic update is off, and the bulb's own daily query is answered with
no image): press *Install* on the entity, or call the `update.install`
action. The bulb then fetches the image block by block while the light
keeps working, and restarts into it at the end. A build reporting an older
file version than the list's newest is offered the update too.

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
