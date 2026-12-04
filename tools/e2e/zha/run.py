"""End-to-end test of the Outglow ZHA quirk (zha/outglow.py) against the real firmware.

    cd tools/e2e/zha && uv run run.py          # in-process ZHA (the library of HA 2026.12.0)
    cd tools/e2e/zha && uv run run.py --ha     # and Home Assistant in Docker as a smoke test

The bulb is the firmware image (target/tc32/bulb-tc32.bin) running in the
emulator behind a deCONZ serial bridge (emulator/rs/scenarios/examples/
deconz_bridge.rs) on a free TCP port. The real `zha` library, with the quirks
loaded the way Home Assistant loads them (zhaquirks.setup with
custom_quirks_path = zha/), forms the network, permits joining, interviews the
bulb and then drives every entity the quirk adds: reads each sensor from the
bulb, writes each setting and reads it back from the bulb (and checks the frames
and the effect in the bridge log), presses the buttons, and switches the light
while watching the PWM duty of the emulated chip. It ends with a pass/fail
table; the exit status is 0 only when every row passed.
"""

from __future__ import annotations

import argparse
import re
import asyncio
import logging
import sys
import time
import traceback
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from bridge import ROOT, Bridge, build_bridge, check_image

HERE = Path(__file__).resolve().parent
QUIRKS = ROOT / "zha"
MFR_HEX = "4111"  # 0x1141 little endian, as in a ZCL header


# --- the table --------------------------------------------------------------------------------------

@dataclass
class Results:
    rows: list[tuple[str, str, str, str]] = field(default_factory=list)

    def add(self, section: str, check: str, ok: bool | None, detail: Any = "") -> bool:
        result = "SKIP" if ok is None else ("PASS" if ok else "FAIL")
        self.rows.append((section, check, result, str(detail)))
        print(f"  {result}  {section}: {check}  {detail}", flush=True)
        return bool(ok)

    @property
    def failed(self) -> int:
        return sum(r[2] == "FAIL" for r in self.rows)

    def table(self) -> str:
        w = [max(len(r[i]) for r in self.rows + [("section", "check", "result", "")]) for i in range(3)]
        w[1] = min(w[1], 52)
        lines = [f"{'section':<{w[0]}}  {'check':<{w[1]}}  {'result':<6}  detail", "-" * (w[0] + w[1] + 60)]
        for s, c, r, d in self.rows:
            d = d if len(d) <= 90 else d[:87] + "..."
            lines.append(f"{s:<{w[0]}}  {c:<{w[1]}}  {r:<6}  {d}")
        passed = sum(r[2] == "PASS" for r in self.rows)
        skipped = sum(r[2] == "SKIP" for r in self.rows)
        lines.append("-" * (w[0] + w[1] + 60))
        lines.append(f"{passed} passed, {self.failed} failed, {skipped} skipped -> {'PASS' if not self.failed else 'FAIL'}")
        return "\n".join(lines)


# --- what the quirk must add: unique id suffix, platform, entity category, unit, enabled by default -----

D, C, S = "diagnostic", "config", None
EXPECTED: list[tuple[str, str, str | None, str | None, bool]] = []


def _expect(platform: str, category: str | None, names: str, unit: str | None = None, enabled: bool = False) -> None:
    for name in names.split():
        EXPECTED.append((name, platform, category, unit, enabled))


# Diagnostics 0x0B05, standard
_expect("sensor", D, "number_of_resets mac_tx_ucast mac_tx_ucast_retry mac_tx_ucast_fail", enabled=True)
_expect("sensor", D, """persistent_memory_writes mac_rx_bcast mac_tx_bcast mac_rx_ucast aps_rx_bcast aps_tx_bcast
    aps_rx_ucast aps_tx_ucast_success aps_tx_ucast_retry aps_tx_ucast_fail route_disc_initiated neighbor_added
    neighbor_removed neighbor_stale join_indication child_moved nwk_fc_failure aps_fc_failure aps_unauthorized_key
    nwk_decrypt_failures aps_decrypt_failures packet_buffer_allocate_failures relayed_ucast
    phy_to_mac_queue_limit_reached packet_validate_drop_count last_message_lqi""")
_expect("sensor", D, "last_message_rssi", "dBm")
# Diagnostics 0x0B05, manufacturer-specific
_expect("sensor", D, "outglow_uptime", "s", True)
_expect("sensor", D, "outglow_reset_cause outglow_watchdog_resets outglow_coordinator_next_hop outglow_coordinator_link_cost",
        enabled=True)
_expect("sensor", D, "outglow_noise_floor", "dBm", True)
_expect("sensor", D, "outglow_loop_max", "μs", True)
_expect("sensor", D, """outglow_relay_drop_queue_full outglow_relay_drop_no_route outglow_relay_drop_mac_fail
    outglow_relay_drop_duplicate outglow_nwk_status_sent outglow_broadcast_drop_table_full outglow_broadcast_queue_full
    outglow_cca_busy outglow_channel_access_failures outglow_indirect_dropped outglow_indirect_expired outglow_ble_lends
    outglow_flash_erases outglow_rssi_below_90 outglow_rssi_90_to_80 outglow_rssi_80_to_70 outglow_rssi_70_to_60
    outglow_rssi_above_60 outglow_nwk_status_received outglow_ble_connections outglow_ble_disconnects
    outglow_ble_links_lost outglow_ble_events outglow_ble_events_skipped outglow_rx_queue_peak outglow_indirect_peak
    outglow_routes_used outglow_nwk_channel outglow_nwk_update_id outglow_nwk_key_seq outglow_nwk_depth
    outglow_last_nwk_status_received outglow_last_nwk_status_sent outglow_nwk_pan_id outglow_nwk_ext_pan_id
    outglow_nwk_parent outglow_nwk_frame_counter""")
_expect("sensor", D, "outglow_ble_ms", "ms")
_expect("sensor", D, "outglow_noise_floor_max", "dBm")
_expect("sensor", D, "outglow_ble_lend_max outglow_flash_busy_max", "μs")
_expect("sensor", D, "outglow_stack_free outglow_irq_stack_free", "B")
_expect("binary_sensor", D, "outglow_coordinator_many_to_one")
_expect("button", D, "outglow_refresh", enabled=True)
_expect("button", C, "outglow_clear_counters")
# the standard objects ZHA has no entity for: Binary Value (ep7), Analog Value (ep8), Multistate Value (ep9)
_expect("switch", C, "allow_children", enabled=True)
_expect("number", C, "ble_window", "min", True)
_expect("select", C, "ble_mode", enabled=True)
# motion sensing 0xFC5E
_expect("switch", S, "motion_sensing", enabled=True)
_expect("number", C, "motion_sensitivity", enabled=True)
_expect("switch", C, "motion_auto_calibration motion_self_tuning", enabled=True)
_expect("button", C, "motion_calibrate_start", enabled=True)
_expect("button", C, "motion_calibrate_stop")
_expect("sensor", D, "motion_calibration_left", "s", True)
_expect("number", C, "motion_probe_rate motion_activity_rate", "/s")
_expect("sensor", D, "motion_links", enabled=True)
_expect("sensor", D, "motion_links_moving")

# what ZHA makes without the quirk and must still make (platform, cluster id, endpoint)
BASELINE = [
    ("light", 0x0006, 1), ("binary_sensor", 0x0406, 1), ("number", 0x0406, 1), ("button", 0x0003, 1),
    ("sensor", 0x000C, 2), ("sensor", 0x000C, 3), ("sensor", 0x000C, 4), ("sensor", 0x000C, 5),
    ("sensor", 0x000C, 6), ("binary_sensor", 0x000F, 10),
]


def suffix_of(dev: Any, e: Any) -> str:
    """The unique id after `<ieee>-<endpoint>-`: the quirk's entities are on endpoints 1 and 7 to 9."""
    return e.unique_id[len(str(dev.ieee)) + 1:].split("-", 1)[-1]


# --- helpers --------------------------------------------------------------------------------------------

def _value(entity: Any) -> Any:
    for attr in ("native_value", "is_on", "current_option"):
        if hasattr(type(entity), attr):
            return getattr(entity, attr)
    return None


def _unit(entity: Any) -> str | None:
    for attr in ("native_unit_of_measurement", "_attr_native_unit_of_measurement"):
        unit = getattr(entity, attr, None)
        if unit is not None:
            return str(unit)
    return None


def _category(entity: Any) -> str | None:
    c = entity.entity_category
    return None if c is None else str(getattr(c, "value", c))


async def read_bulb(cluster: Any, attr: str) -> Any:
    """The attribute as the bulb answers now (never the cache)."""
    success, failure = await cluster.read_attributes([attr], allow_cache=False)
    if attr not in success:
        raise RuntimeError(f"read {cluster.name}.{attr}: {failure.get(attr)}")
    return success[attr]


async def wait_until(predicate, timeout: float, step: float = 0.5) -> bool:
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if predicate():
            return True
        await asyncio.sleep(step)
    return predicate()


# --- the test ------------------------------------------------------------------------------------------

async def run_zha(bridge: Bridge, res: Results, out: Path, join_timeout: float) -> None:
    import zhaquirks
    from zha.application.gateway import Gateway
    from zha.application.helpers import (
        CoordinatorConfiguration, DeviceOptions, QuirksConfiguration, ZHAConfiguration, ZHAData,
    )

    config = ZHAData(
        config=ZHAConfiguration(
            coordinator_configuration=CoordinatorConfiguration(path=bridge.url, radio_type="deconz"),
            # as Home Assistant: zhaquirks.setup with `zha: custom_quirks_path:`
            quirks_configuration=QuirksConfiguration(
                enabled=True, custom_quirks_path=str(QUIRKS), setup_function=zhaquirks.setup,
            ),
            # no identify blinking at the join: the light checks read the PWM from the log
            device_options=DeviceOptions(enable_identify_on_join=False),
        ),
        zigpy_config={"database_path": str(out / "zigbee.db"), "ota": {"enabled": False}},
    )
    (out / "zigbee.db").unlink(missing_ok=True)

    sec = "setup"
    gw = await Gateway.async_from_config(config)
    import outglow  # loaded by zhaquirks.setup from custom_quirks_path

    res.add(sec, "quirk loaded from custom_quirks_path", Path(outglow.__file__).parent == QUIRKS, outglow.__file__)
    try:
        mark = bridge.mark()
        await asyncio.wait_for(gw.async_initialize(), 120)
        await gw.async_initialize_devices_and_entities()
        up = await bridge.wait(r"network up: channel (\d+), pan (0x[0-9a-f]+)", mark, 5)
        res.add(sec, "network formed by zigpy-deconz", up is not None, up.group(0) if up else bridge.since(mark)[-200:])

        mark = bridge.mark()
        t0 = time.monotonic()
        await gw.application_controller.permit(180)
        cycled = await bridge.wait(r"bulb: power cycle", mark, 10)
        res.add(sec, "permit join reaches the bulb (power cycle)", cycled is not None)

        coord = gw.coordinator_zha_device.ieee

        def bulb():
            return next((d for d in gw.devices.values() if d.ieee != coord), None)

        await wait_until(lambda: bulb() is not None, 30)
        dev = bulb()
        if not res.add(sec, "bulb joined", dev is not None, f"{time.monotonic() - t0:.1f} s" if dev else "no device"):
            return

        def interviewed() -> bool:
            return (dev.device.is_initialized and len(dev.platform_entities) > 5
                    and dev.available)

        full = asyncio.Event()
        unsub = gw.on_event("device_fully_initialized", lambda *_: full.set())
        try:
            await asyncio.wait_for(full.wait(), join_timeout)
        except TimeoutError:
            pass
        unsub()
        done = full.is_set() and interviewed()
        res.add(sec, "interview completed", done,
                f"{dev.manufacturer} / {dev.model}, {time.monotonic() - t0:.1f} s after permit" if done else
                f"is_initialized={dev.device.is_initialized} entities={len(dev.platform_entities)}")
        if not done:
            return
        await asyncio.sleep(2)  # the reads ZHA starts after the interview

        await check_quirk(dev, res)
        check_reporting(bridge, res)
        entities = check_entities(dev, res)
        await check_sensors(entities, bridge, res)
        await check_settings(dev, entities, bridge, res)
        await check_buttons(dev, entities, bridge, res)
        await check_light(dev, bridge, res)
        await check_late(dev, entities, res)
    finally:
        await gw.shutdown()


async def check_quirk(dev: Any, res: Results) -> None:
    import outglow

    sec = "quirk"
    res.add(sec, "quirk class", dev.quirk_class.startswith("outglow:"), dev.quirk_class)
    res.add(sec, "quirks v2 metadata on the device", dev.quirk_metadata is not None,
            f"{len(dev.quirk_metadata.entity_metadata)} entities" if dev.quirk_metadata else "none")
    res.add(sec, "no manufacturer cluster 0xFC5F any more", 0xFC5F not in dev.device.endpoints[1].in_clusters,
            ", ".join(f"0x{c:04X}" for c in dev.device.endpoints[1].in_clusters))
    ep = dev.device.endpoints[1]
    for cid, cls in ((0x0B05, outglow.OutglowDiagnostic), (0xFC5E, outglow.OutglowSense)):
        cluster = ep.in_clusters.get(cid)
        res.add(sec, f"ep1 0x{cid:04X} is {cls.__name__}", isinstance(cluster, cls), type(cluster).__name__)


def check_entities(dev: Any, res: Results) -> dict[str, Any]:
    sec = "entities"
    base = f"{dev.ieee}-1-"
    ours = {suffix_of(dev, e): e for e in dev.platform_entities.values()
            if suffix_of(dev, e) in {x[0] for x in EXPECTED}}
    for suffix, platform, category, unit, enabled in EXPECTED:
        e = ours.get(suffix)
        if e is None:
            res.add(sec, suffix, False, f"missing ({platform})")
            continue
        got = (str(e.PLATFORM.value), _category(e), _unit(e), e.entity_registry_enabled_default)
        want = (platform, category, unit, enabled)
        res.add(sec, suffix, got == want,
                f"{got[0]}, {got[1] or 'no category'}, unit {got[2]}, {'enabled' if got[3] else 'disabled'} by default"
                + ("" if got == want else f" (want {want})"))

    # nothing extra, and no entity of the quirk doubles one ZHA makes from a standard cluster
    from outglow import OutglowDiagnostic, OutglowSense

    custom = (OutglowDiagnostic, OutglowSense)
    quirk_entities = [e for e in dev.platform_entities.values() if isinstance(getattr(e, "cluster", None), custom)]
    extra = sorted(e.unique_id[len(base):] for e in quirk_entities if e.unique_id[len(base):] not in ours)
    res.add(sec, "no unexpected quirk entities", not extra, ", ".join(extra) or f"{len(quirk_entities)} quirk entities")
    def key(e: Any) -> tuple:
        return (e.endpoint.id, e.cluster.cluster_id, getattr(e, "_attribute_name", None))

    zha_own = {key(e): e.unique_id for e in dev.platform_entities.values()
               if e not in quirk_entities and getattr(e, "cluster", None) is not None
               and getattr(e, "_attribute_name", None)}
    dup = [f"{e.unique_id[len(base):]} = {zha_own[key(e)]}" for e in quirk_entities if key(e) in zha_own]
    res.add(sec, "no duplicate of a ZHA entity (same attribute)", not dup,
            ", ".join(dup) or f"none of {len(quirk_entities)} reads an attribute ZHA shows")
    for platform, cid, ep in BASELINE:
        found = [e for e in dev.platform_entities.values()
                 if str(e.PLATFORM.value) == platform and getattr(e, "cluster", None) is not None
                 and e.cluster.cluster_id == cid and e.endpoint.id == ep]
        res.add("zha-baseline", f"{platform} on ep{ep} 0x{cid:04X} still there", bool(found),
                ", ".join(e.unique_id.split("-", 1)[1] for e in found))
    return ours


async def check_sensors(entities: dict[str, Any], bridge: Bridge, res: Results) -> None:
    sec = "read"
    mark = bridge.mark()
    for suffix, e in entities.items():
        if str(e.PLATFORM.value) not in ("sensor", "binary_sensor"):
            continue
        try:
            await e.async_update()  # a fresh read from the bulb
            value = _value(e)
            raw = e.cluster.get(e._attribute_name)
            if value is None and suffix in MEASURED_EACH_MINUTE and raw == -128:
                # the int8 non-value (ZCL8 Table 2-11): not measured yet; checked again after a minute
                res.add(sec, suffix, True, "unknown (0x80) until the first measurement, see 'late'")
            else:
                res.add(sec, suffix, value is not None, value)
        except Exception as ex:  # noqa: BLE001
            res.add(sec, suffix, False, repr(ex))
    log = bridge.since(mark)
    for cluster, mfr in (("0x0b05", False), ("0x0b05", True), ("0xfc5e", True)):
        # Read Attributes (0x00) and its response (0x01); a manufacturer-specific frame has bit 2 and the code
        req = rf"zigpy -> \S+ ep1 profile 0x0104 cluster {cluster}: " + (rf"[01][4c]{MFR_HEX}[0-9a-f]{{2}}00" if mfr else r"[01]0[0-9a-f]{2}00")
        rsp = rf"bulb \S+ ep1 -> coordinator profile 0x0104 cluster {cluster}: " + (rf"[01][8c]{MFR_HEX}[0-9a-f]{{2}}01" if mfr else r"[01]8[0-9a-f]{2}01")
        n_req, n_rsp = len(re.findall(req, log)), len(re.findall(rsp, log))
        res.add("frames", f"reads of {cluster}{' (code 0x1141)' if mfr else ''} answered", n_req > 0 and n_rsp >= n_req,
                f"{n_req} requests, {n_rsp} responses")


MEASURED_EACH_MINUTE = ("outglow_noise_floor", "outglow_noise_floor_max")


async def check_late(dev: Any, entities: dict[str, Any], res: Results) -> None:
    """The noise floor, measured once a minute: real values once the bulb has run past one."""
    diag = dev.device.endpoints[1].in_clusters[0x0B05]
    end = time.monotonic() + 90
    uptime = await read_bulb(diag, "outglow_uptime")
    while uptime < 65 and time.monotonic() < end:
        await asyncio.sleep(min(65 - uptime, 10))
        uptime = await read_bulb(diag, "outglow_uptime")
    for suffix in MEASURED_EACH_MINUTE:
        e = entities[suffix]
        await e.async_update()
        v = e.native_value
        res.add("late", f"{suffix} after {uptime} s", isinstance(v, (int, float)) and -127 <= v <= 0, f"{v} dBm")


async def written(bridge: Bridge, mark: int, cluster: str, attr: int) -> str:
    """The Write Attributes frame and its response in the bridge log, as a check detail ('' if missing)."""
    a = f"{attr & 0xFF:02x}{attr >> 8:02x}"
    req = await bridge.wait(rf"zigpy -> \S+ ep1 profile 0x0104 cluster {cluster}: [01]4{MFR_HEX}[0-9a-f]{{2}}02{a}\w*", mark, 5)
    rsp = await bridge.wait(rf"bulb \S+ ep1 -> coordinator profile 0x0104 cluster {cluster}: [01]c{MFR_HEX}[0-9a-f]{{2}}04(\w*)", mark, 5)
    if not req or not rsp:
        return ""
    return f"write {req.group(0).rsplit(': ', 1)[1]} -> rsp {rsp.group(0).rsplit(': ', 1)[1]}"


async def written_std(bridge: Bridge, mark: int, ep: int, cluster: str, attr: int) -> str:
    """A standard Write Attributes to an endpoint and the bulb's response, as a check detail ('' if missing)."""
    a = f"{attr & 0xFF:02x}{attr >> 8:02x}"
    req = await bridge.wait(rf"zigpy -> \S+ ep{ep} profile 0x0104 cluster {cluster}: [01]0[0-9a-f]{{2}}02{a}\w*", mark, 5)
    rsp = await bridge.wait(rf"bulb \S+ ep{ep} -> coordinator profile 0x0104 cluster {cluster}: [01]8[0-9a-f]{{2}}04(\w*)", mark, 5)
    if not req or not rsp:
        return ""
    return f"write {req.group(0).rsplit(': ', 1)[1]} -> rsp {rsp.group(0).rsplit(': ', 1)[1]}"


def check_reporting(bridge: Bridge, res: Results) -> None:
    """ZHA configured the reports of the settings (the quirk's reporting_config) and the bulb took them."""
    for ep, cluster in ((7, "0x0011"), (8, "0x000e"), (9, "0x0014")):
        cfg = bridge.find(rf"zigpy -> \S+ ep{ep} profile 0x0104 cluster {cluster}: [01]0[0-9a-f]{{2}}06005500\w*")
        ok = bridge.find(rf"bulb \S+ ep{ep} -> coordinator profile 0x0104 cluster {cluster}: [01]8[0-9a-f]{{2}}0700$")
        res.add("reporting", f"ep{ep} {cluster} PresentValue reporting configured", bool(cfg and ok),
                f"{len(cfg)} Configure Reporting, {len(ok)} answered SUCCESS")


async def check_settings(dev: Any, entities: dict[str, Any], bridge: Bridge, res: Results) -> None:
    sec = "write"
    sense = dev.device.endpoints[1].in_clusters[0xFC5E]
    eps = dev.device.endpoints
    allow, window, mode, running = (eps[7].in_clusters[0x0011], eps[8].in_clusters[0x000E],
                                    eps[9].in_clusters[0x0014], eps[10].in_clusters[0x000F])

    async def step(check: str, action, verify) -> None:
        mark = bridge.mark()
        try:
            await action()
            ok, detail = await verify(mark)
        except Exception as ex:  # noqa: BLE001
            ok, detail = False, f"{ex!r}"
            traceback.print_exc()
        res.add(sec, check, ok, detail)

    # allow end devices to join (switch): ep7 Binary Value
    sw7 = entities["allow_children"]
    for on in (False, True):
        async def allow_verify(mark, on=on):
            got = await read_bulb(allow, "present_value")
            frames = await written_std(bridge, mark, 7, "0x0011", 0x0055)
            return (bool(got) is on and sw7.is_on is on and frames.endswith("0400")), f"bulb {got}; {frames or 'no frames'}"
        await step(f"allow_children -> {'on' if on else 'off'}", sw7.async_turn_on if on else sw7.async_turn_off, allow_verify)

    # the Bluetooth window (number): ep8 Analog Value, minutes; the mode is its own object
    num = entities["ble_window"]

    async def window_verify(mark):
        got = await read_bulb(window, "present_value")
        frames = await written_std(bridge, mark, 8, "0x000e", 0x0055)
        return (got == 30.0 and num.native_value == 30 and frames.endswith("0400")), f"bulb {got} min; {frames or 'no frames'}"

    await step("ble_window -> 30 min", lambda: num.async_set_native_value(30), window_verify)

    # the Bluetooth mode (select): ep9 Multistate Value, states from 1; ep10 (Binary Input) says whether it runs
    sel = entities["ble_mode"]
    reports: list[bool] = []
    for option, state, runs in (("off", 3, False), ("power on window", 2, True), ("always on", 1, True)):
        async def verify(mark, option=option, state=state, runs=runs):
            got = await read_bulb(mode, "present_value")
            frames = await written_std(bridge, mark, 9, "0x0014", 0x0055)
            report = await bridge.wait(rf"bulb \S+ ep9 -> coordinator profile 0x0104 cluster 0x0014: [01]8[0-9a-f]{{2}}0a5500210{state}00", mark, 5)
            run = None
            for _ in range(10):
                run = await read_bulb(running, "present_value")
                if bool(run) is runs:
                    break
                await asyncio.sleep(0.5)
            reports.append(report is not None)
            ok = got == state and sel.current_option == option and frames.endswith("0400") and bool(run) is runs
            return ok, f"bulb state {got}, select {sel.current_option!r}, BLE running {bool(run)}; {frames or 'no frames'}"
        await step(f"ble_mode -> {option}", lambda option=option: sel.async_select_option(option), verify)
    # the bulb reports the new mode through ZHA's binding of ep9's Multistate Value; ZHA binds 12 clusters,
    # all of which the bulb's binding table (16 entries) takes
    binds = bridge.find(r"bulb \S+ ep0 -> coordinator profile 0x0000 cluster 0x8021: [0-9a-f]{4}")
    full = [b for b in binds if b.group(0).endswith("8c")]
    res.add("reporting", "every Bind_req of ZHA answered SUCCESS", bool(binds) and not full,
            f"{len(binds)} Bind_req, {len(full)} answered TABLE_FULL")
    res.add("reporting", "a change of the mode reported to ZHA", all(reports), f"{sum(reports)} of {len(reports)} reports")

    # motion sensing switch: a probe rate on the bulb
    sw, rate_n = entities["motion_sensing"], entities["motion_probe_rate"]

    async def rate_is(want: int, mark: int, on: bool):
        got = await read_bulb(sense, "motion_probe_rate")
        frames = await written(bridge, mark, "0xfc5e", 0x0001)
        ok = got == want and sw.is_on is on and rate_n.native_value == want and frames.endswith("0400")
        return ok, f"bulb probe rate {got}, switch {'on' if sw.is_on else 'off'}, number {rate_n.native_value}; {frames or 'no frames'}"

    await step("motion_sensing on -> probe rate 5", sw.async_turn_on, lambda m: rate_is(5, m, True))
    await step("motion_probe_rate -> 3 (switch stays on)", lambda: rate_n.async_set_native_value(3),
               lambda m: rate_is(3, m, True))
    await step("motion_sensing off -> probe rate 0", sw.async_turn_off, lambda m: rate_is(0, m, False))
    await step("motion_sensing on again -> the last rate, 3", sw.async_turn_on, lambda m: rate_is(3, m, True))

    # sensitivity: written by hand it switches the automatic calibration off (crates/zigbee-sense write_value)
    sens, auto, tune = entities["motion_sensitivity"], entities["motion_auto_calibration"], entities["motion_self_tuning"]

    async def sens_verify(mark):
        got = await read_bulb(sense, "motion_sensitivity")
        auto_bulb = await read_bulb(sense, "motion_auto_calibration")
        frames = await written(bridge, mark, "0xfc5e", 0x0000)
        ok = got == 55 and sens.native_value == 55 and auto_bulb == 0 and not auto.is_on and frames.endswith("0400")
        return ok, f"bulb sensitivity {got}, automatic calibration now {auto_bulb} (switch {auto.is_on}); {frames}"

    await step("motion_sensitivity -> 55 (auto calibration goes off)", lambda: sens.async_set_native_value(55), sens_verify)

    async def bool_verify(mark, entity, attr, attr_id, want):
        got = await read_bulb(sense, attr)
        frames = await written(bridge, mark, "0xfc5e", attr_id)
        return (got == want and entity.is_on is bool(want) and frames.endswith("0400")), f"bulb {attr} {got}; {frames}"

    await step("motion_auto_calibration on", auto.async_turn_on,
               lambda m: bool_verify(m, auto, "motion_auto_calibration", 0x0006, 1))
    await step("motion_self_tuning off", tune.async_turn_off, lambda m: bool_verify(m, tune, "motion_self_tuning", 0x0004, 0))
    await step("motion_self_tuning on", tune.async_turn_on, lambda m: bool_verify(m, tune, "motion_self_tuning", 0x0004, 1))

    act = entities["motion_activity_rate"]
    for v in (2, 0):
        async def act_verify(mark, v=v):
            got = await read_bulb(sense, "motion_activity_rate")
            frames = await written(bridge, mark, "0xfc5e", 0x0007)
            return (got == v and act.native_value == v and frames.endswith("0400")), f"bulb activity rate {got}; {frames}"
        await step(f"motion_activity_rate -> {v}", lambda v=v: act.async_set_native_value(v), act_verify)

    # calibration buttons: start (60 s) and stop; the time left is a sensor
    start, stop, left = entities["motion_calibrate_start"], entities["motion_calibrate_stop"], entities["motion_calibration_left"]

    async def cal_verify(mark, running: bool):
        await left.async_update()
        got = await read_bulb(sense, "motion_calibrate")
        frames = await written(bridge, mark, "0xfc5e", 0x0003)
        ok = (0 < got <= 60 and 0 < left.native_value <= 60) if running else (got == 0 and left.native_value == 0)
        return ok and frames.endswith("0400"), f"bulb calibration left {got} s, sensor {left.native_value} s; {frames}"

    await step("button calibrate start -> 60 s left", start.async_press, lambda m: cal_verify(m, True))
    await step("button calibrate stop -> 0 s left", stop.async_press, lambda m: cal_verify(m, False))

    # with the sensing off the bulb refuses a calibration (INVALID_VALUE): the button must not pretend
    await sw.async_turn_off()

    async def refused(mark):
        rsp = await bridge.wait(rf"bulb \S+ ep1 -> coordinator profile 0x0104 cluster 0xfc5e: [01]c{MFR_HEX}[0-9a-f]{{2}}04(87)0300", mark, 5)
        got = await read_bulb(sense, "motion_calibrate")
        return rsp is not None and got == 0, f"bulb answered {'INVALID_VALUE (0x87)' if rsp else 'no refusal'}, calibration left {got}"

    async def press_refused():
        try:
            await start.async_press()
        except Exception as ex:  # noqa: BLE001 - ZHA raises on a failed write; that is the point
            print(f"    (press raised {ex!r}, as it should)")

    await step("calibrate with sensing off is refused by the bulb", press_refused, refused)


async def check_buttons(dev: Any, entities: dict[str, Any], bridge: Bridge, res: Results) -> None:
    sec = "buttons"
    diag = dev.device.endpoints[1].in_clusters[0x0B05]

    # refresh: reads every value again, standard and manufacturer-specific
    mark = bridge.mark()
    before = diag.get("outglow_uptime")
    await entities["outglow_refresh"].async_press()
    log = bridge.since(mark)
    std = len(re.findall(r"zigpy -> \S+ ep1 profile 0x0104 cluster 0x0b05: [01]0[0-9a-f]{2}00", log))
    mfr = len(re.findall(rf"zigpy -> \S+ ep1 profile 0x0104 cluster 0x0b05: [01]4{MFR_HEX}[0-9a-f]{{2}}00", log))
    after = diag.get("outglow_uptime")
    res.add(sec, "refresh diagnostics reads all again", std >= 1 and mfr >= 1 and after is not None and after >= (before or 0),
            f"{std} standard + {mfr} manufacturer-specific read frames; uptime {before} -> {after} s")

    # clear: the manufacturer-specific command 0x00 of 0x0B05; the counters start again from 0
    sent_before = await read_bulb(diag, "mac_tx_ucast")
    mark = bridge.mark()
    await entities["outglow_clear_counters"].async_press()
    cmd = await bridge.wait(rf"zigpy -> \S+ ep1 profile 0x0104 cluster 0x0b05: 0[15]{MFR_HEX}[0-9a-f]{{2}}00$", mark, 5)
    rsp = await bridge.wait(rf"bulb \S+ ep1 -> coordinator profile 0x0104 cluster 0x0b05: [01][8c]{MFR_HEX}[0-9a-f]{{2}}0b0000", mark, 5)
    sent_after = await read_bulb(diag, "mac_tx_ucast")
    res.add(sec, "clear diagnostics counters", cmd is not None and rsp is not None and sent_after < sent_before,
            f"MAC unicasts sent {sent_before} -> {sent_after}; command {'sent' if cmd else 'not seen'}, "
            f"default response {'SUCCESS' if rsp else 'not seen'}")


async def check_light(dev: Any, bridge: Bridge, res: Results) -> None:
    sec = "light"
    light = next(e for e in dev.platform_entities.values() if str(e.PLATFORM.value) == "light")

    def duty(line: str | None) -> float | None:
        m = re.search(r"LIGHT ON, duty ([\d.]+)%", line or "")
        return float(m.group(1)) if m else (0.0 if line and line.startswith("LIGHT OFF") else None)

    steps = (
        ("off", lambda: light.async_turn_off(), lambda d: d == 0.0),
        ("on at brightness 255", lambda: light.async_turn_on(brightness=255), lambda d: d is not None and d > 99),
        ("brightness 64", lambda: light.async_turn_on(brightness=64), lambda d: d is not None and 0 < d < 50),
        ("brightness 192", lambda: light.async_turn_on(brightness=192), lambda d: d is not None and 50 < d < 100),
        ("off again", lambda: light.async_turn_off(), lambda d: d == 0.0),
    )
    last = None
    for name, action, ok in steps:
        mark = bridge.mark()
        await action()
        line = await bridge.light(mark, timeout=8)
        if line is None and last is not None:
            line = last  # already in that state: no new PWM line
        d = duty(line)
        res.add(sec, name, ok(d), f"{line or 'no LIGHT line'}; ZHA is_on={light.is_on} brightness={light.brightness}")
        last = line


# --- main ------------------------------------------------------------------------------------------------

def main() -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--ha", action="store_true", help="also run the Home Assistant smoke test in Docker")
    p.add_argument("--ha-only", action="store_true", help="only the Home Assistant smoke test")
    p.add_argument("--no-build", action="store_true", help="do not rebuild the bridge")
    p.add_argument("--port", type=int, help="bridge port (default: the first free one from 20001)")
    p.add_argument("--ha-port", type=int, default=8124, help="Home Assistant HTTP port (default 8124)")
    p.add_argument("--work", type=Path, default=HERE / "out", help="logs, databases, the HA config (default ./out)")
    p.add_argument("--keep", action="store_true", help="leave the HA container and its bridge running at the end")
    p.add_argument("--ha-name", default="outglow-ha-e2e", help="the name of the HA container (default outglow-ha-e2e)")
    p.add_argument("--ha-no-quirks", action="store_true", help="Home Assistant without the quirk: ZHA as it shows the bulb by itself")
    p.add_argument("--join-timeout", type=float, default=120)
    p.add_argument("-v", "--verbose", action="store_true", help="zigpy/zha debug log to the console")
    args = p.parse_args()

    logging.basicConfig(level=logging.DEBUG if args.verbose else logging.WARNING,
                        format="%(asctime)s %(levelname)s %(name)s: %(message)s")
    out = args.work.resolve()
    out.mkdir(parents=True, exist_ok=True)
    res = Results()
    res.add("setup", "firmware image", True, check_image())
    if not args.no_build:
        build_bridge()
    res.add("setup", "bridge built", True, "emulator/rs/target/release/examples/deconz_bridge")

    if not args.ha_only:
        bridge = Bridge(out / "bridge-zha.log", args.port)
        bridge.start()
        print(f"bridge on {bridge.url}, log {bridge.log_path}", flush=True)
        try:
            asyncio.run(run_zha(bridge, res, out, args.join_timeout))
        except Exception as ex:  # noqa: BLE001
            traceback.print_exc()
            res.add("setup", "in-process run", False, repr(ex))
        finally:
            bridge.stop()

    if args.ha or args.ha_only:
        import ha

        bridge = Bridge(out / "bridge-ha.log", args.port + 1 if args.port else None)
        bridge.start()
        print(f"bridge on {bridge.url}, log {bridge.log_path}", flush=True)
        quirks = out / "no-quirks" if args.ha_no_quirks else QUIRKS
        quirks.mkdir(parents=True, exist_ok=True)
        try:
            asyncio.run(ha.run(bridge, res, out / "ha", args.ha_port, quirks, args.join_timeout, args.keep, args.ha_name))
        except Exception as ex:  # noqa: BLE001
            traceback.print_exc()
            res.add("ha", "Home Assistant run", False, repr(ex))
        finally:
            if args.keep and bridge.proc:
                print(f"bridge left running: pid {bridge.proc.pid}, {bridge.url}", flush=True)
            else:
                bridge.stop()

    print()
    print(res.table())
    (out / "results.txt").write_text(res.table() + "\n")
    return 1 if res.failed else 0


if __name__ == "__main__":
    sys.exit(main())
