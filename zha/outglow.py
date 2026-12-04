"""ZHA quirk (quirks v2) for bulbs running the Outglow firmware.

Manufacturer "Outglow", models outglow-dimm, outglow-tw, outglow-rgbtw,
outglow-rgbw and outglow-ebf (crates/bulb-tc32/boards.tsv). The bulb follows
the ZCL standard and ZHA already makes the light, identify, occupancy, its
timeout, the start-up settings, the router values of endpoints 2-6 (Analog
Input) and whether Bluetooth runs (endpoint 10, Binary Input) on its own. This
quirk adds:

- the standard objects ZHA has no entity for (ZCL8 3.14): "allow end devices
  to join" (endpoint 7, Binary Value), the Bluetooth window after power-on
  (endpoint 8, Analog Value, minutes) and the Bluetooth mode (endpoint 9,
  Multistate Value: always on, power-on window, off);
- the motion sensing settings, manufacturer cluster 0xFC5E: the switch, the
  sensitivity, automatic calibration, self-tuning, a calibration to start, the
  probe and activity rates, and how many links there are and see motion now;
- the router diagnostics of the Diagnostics cluster 0x0B05: the standard
  counters and the manufacturer-specific attributes (code 0x1141), a button
  that reads them all and one that clears the counters.

The ids, types and meanings are those of the firmware (crates/zigbee/src/stack/
diag.rs, crates/zigbee-bulb, crates/zigbee-sense) and of the Zigbee2MQTT
converter z2m/outglow.mjs. Install: see zha/README.md (custom_quirks_path).
"""

from __future__ import annotations

from typing import Any, Final

from zigpy import types as t
from zigpy.typing import UNDEFINED
from zigpy.zcl import foundation
from zigpy.zcl.clusters.general import AnalogValue, BinaryValue, MultistateValue
from zigpy.zcl.clusters.homeautomation import Diagnostic
from zigpy.zcl.foundation import BaseAttributeDefs, BaseCommandDefs, ZCLAttributeDef, ZCLCommandDef

try:  # zha-quirks >= 2.x (Home Assistant 2026.x): the builder lives in zhaquirks
    from zhaquirks.builder import (
        BinarySensorDeviceClass,
        EntityPlatform,
        EntityType,
        QuirkBuilder,
        ReportingConfig,
        SensorDeviceClass,
        SensorStateClass,
    )
    from zhaquirks.clusters import CustomCluster
except ImportError:  # older releases: zigpy.quirks.v2
    from zigpy.quirks import CustomCluster
    from zigpy.quirks.v2 import (
        BinarySensorDeviceClass,
        EntityPlatform,
        EntityType,
        QuirkBuilder,
        ReportingConfig,
        SensorDeviceClass,
        SensorStateClass,
    )

MANUFACTURER: Final = "Outglow"
MODELS: Final = ("outglow-dimm", "outglow-tw", "outglow-rgbtw", "outglow-rgbw", "outglow-ebf")
MFR: Final = 0x1141

# HA unit strings (zha.units), spelled out so the file has no other import
SECONDS: Final = "s"
MILLISECONDS: Final = "ms"
MICROSECONDS: Final = "μs"  # U+03BC, as Home Assistant's UnitOfTime.MICROSECONDS
MINUTES: Final = "min"
DBM: Final = "dBm"
BYTES: Final = "B"

# the probe rate the motion sensing switch turns on with (crates/zigbee-sense ON_RATE)
SENSE_ON_RATE: Final = 5
# a calibration: the room empty and still for this long (z2m SENSE_CALIBRATION_S)
SENSE_CALIBRATION_S: Final = 60


def _mfr(attr_id: int, attr_type: Any, access: str = "r") -> ZCLAttributeDef:
    return ZCLAttributeDef(id=attr_id, type=attr_type, access=access, manufacturer_code=MFR)


# --- values as the attributes give them, shown the way that reads best ---------------------------

class ResetCause(t.enum8):
    """Why the bulb last started (0x5001)."""

    power_on = 0x00
    watchdog = 0x01
    software = 0x02


class BleMode(t.enum16):
    """When Bluetooth runs: the states of endpoint 9's Multistate Value (1-based, its StateText)."""

    always_on = 1
    power_on_window = 2
    off = 3


# Network Status codes (Zigbee R22 Table 3-50), index = code
NWK_STATUS: Final = (
    "no route", "tree link failure", "non-tree link failure", "low battery", "no routing capacity",
    "no indirect capacity", "indirect expiry", "target unavailable", "target unallocated",
    "parent link failure", "validate route", "source route failure", "many-to-one failure",
    "address conflict", "verify addresses", "PAN id update", "address update", "bad frame counter",
    "bad key sequence", "unknown command",
)


def nwk_address(value: int) -> str:
    """A network address, 0xFFFF for none."""
    return "none" if value == 0xFFFF else f"0x{value:04x}"


def eui64(value: bytes) -> str:
    """An extended PAN id as sent (little endian), shown big endian like the coordinator's."""
    return "0x" + bytes(value)[::-1].hex()


def nwk_status(value: int) -> str:
    return NWK_STATUS[value] if value < len(NWK_STATUS) else f"0x{value:02x}"


def link_count(value: bytes) -> int:
    """Links in 0xFC5E/0x0002: 6 bytes each (sender, RSSI, noise, activity, state)."""
    return len(value) // 6


def bit_count(value: int) -> int:
    """Links seeing motion now: one bit per link slot in 0xFC5E/0xFF46."""
    return bin(int(value)).count("1")


# --- clusters --------------------------------------------------------------------------------------

class OutglowDiagnostic(CustomCluster, Diagnostic):
    """Diagnostics 0x0B05 with the manufacturer-specific attributes (code 0x1141).

    crates/zigbee/src/stack/diag.rs MANUFACTURER and crates/zigbee-bulb/src/ble_diag.rs.
    The octet-string tables (neighbour pages 0x5050-0x5053, event log pages
    0x5058-0x505D, black box 0x6000-) are left out: no entity can show them.
    """

    class AttributeDefs(Diagnostic.AttributeDefs):
        outglow_uptime: Final = _mfr(0x5000, t.uint32_t)
        outglow_reset_cause: Final = _mfr(0x5001, ResetCause)
        outglow_watchdog_resets: Final = _mfr(0x5002, t.uint16_t)
        outglow_neighbors: Final = _mfr(0x5003, t.uint8_t)
        outglow_children: Final = _mfr(0x5004, t.uint8_t)
        outglow_relay_drop_queue_full: Final = _mfr(0x5005, t.uint16_t)
        outglow_relay_drop_no_route: Final = _mfr(0x5006, t.uint16_t)
        outglow_relay_drop_mac_fail: Final = _mfr(0x5007, t.uint16_t)
        outglow_relay_drop_duplicate: Final = _mfr(0x5008, t.uint16_t)
        outglow_nwk_status_sent: Final = _mfr(0x5009, t.uint16_t)
        outglow_broadcast_drop_table_full: Final = _mfr(0x500A, t.uint16_t)
        outglow_broadcast_queue_full: Final = _mfr(0x500B, t.uint16_t)
        outglow_cca_busy: Final = _mfr(0x500C, t.uint32_t)
        outglow_channel_access_failures: Final = _mfr(0x500D, t.uint16_t)
        outglow_rx_queue_peak: Final = _mfr(0x500E, t.uint8_t)
        outglow_indirect_peak: Final = _mfr(0x500F, t.uint8_t)
        outglow_indirect_dropped: Final = _mfr(0x5010, t.uint16_t)
        outglow_indirect_expired: Final = _mfr(0x5011, t.uint16_t)
        outglow_ble_lends: Final = _mfr(0x5012, t.uint32_t)
        outglow_ble_ms: Final = _mfr(0x5013, t.uint32_t)
        outglow_flash_erases: Final = _mfr(0x5014, t.uint16_t)
        outglow_rssi_below_90: Final = _mfr(0x5015, t.uint32_t)
        outglow_rssi_90_to_80: Final = _mfr(0x5016, t.uint32_t)
        outglow_rssi_80_to_70: Final = _mfr(0x5017, t.uint32_t)
        outglow_rssi_70_to_60: Final = _mfr(0x5018, t.uint32_t)
        outglow_rssi_above_60: Final = _mfr(0x5019, t.uint32_t)
        outglow_noise_floor: Final = _mfr(0x501A, t.int8s)
        outglow_noise_floor_max: Final = _mfr(0x501B, t.int8s)
        outglow_coordinator_next_hop: Final = _mfr(0x5020, t.uint16_t)
        outglow_coordinator_link_cost: Final = _mfr(0x5021, t.uint8_t)
        outglow_coordinator_many_to_one: Final = _mfr(0x5022, t.uint8_t)
        outglow_routes_used: Final = _mfr(0x5023, t.uint8_t)
        outglow_nwk_status_received: Final = _mfr(0x5024, t.uint16_t)
        outglow_last_nwk_status_received: Final = _mfr(0x5025, t.uint8_t)
        outglow_last_nwk_status_sent: Final = _mfr(0x5026, t.uint8_t)
        outglow_nwk_channel: Final = _mfr(0x5030, t.uint8_t)
        outglow_nwk_pan_id: Final = _mfr(0x5031, t.uint16_t)
        outglow_nwk_ext_pan_id: Final = _mfr(0x5032, t.LVBytes)
        outglow_nwk_update_id: Final = _mfr(0x5033, t.uint8_t)
        outglow_nwk_key_seq: Final = _mfr(0x5034, t.uint8_t)
        outglow_nwk_frame_counter: Final = _mfr(0x5035, t.uint32_t)
        outglow_nwk_depth: Final = _mfr(0x5036, t.uint8_t)
        outglow_nwk_parent: Final = _mfr(0x5037, t.uint16_t)
        outglow_loop_max: Final = _mfr(0x5040, t.uint32_t)
        outglow_ble_lend_max: Final = _mfr(0x5041, t.uint32_t)
        outglow_flash_busy_max: Final = _mfr(0x5042, t.uint32_t)
        outglow_stack_free: Final = _mfr(0x5043, t.uint32_t)
        outglow_irq_stack_free: Final = _mfr(0x5044, t.uint16_t)
        outglow_ble_connections: Final = _mfr(0x5048, t.uint32_t)
        outglow_ble_disconnects: Final = _mfr(0x5049, t.uint32_t)
        outglow_ble_links_lost: Final = _mfr(0x504A, t.uint32_t)
        outglow_ble_events: Final = _mfr(0x504B, t.uint32_t)
        outglow_ble_events_skipped: Final = _mfr(0x504C, t.uint32_t)

    class ServerCommandDefs(BaseCommandDefs):
        # every counter back to 0 (crates/zigbee/src/stack/diag.rs CMD_CLEAR)
        outglow_clear_counters: Final = ZCLCommandDef(id=0x00, schema={}, manufacturer_code=MFR)

    async def outglow_refresh(self) -> None:
        """Read every value an entity shows (the button "Refresh diagnostics").

        Nothing polls them: ZHA reads them when the bulb joins and, for the
        enabled ones, when Home Assistant starts.
        """
        ext_pan = self.AttributeDefs.outglow_nwk_ext_pan_id
        wanted = [
            a.name
            for a in self.AttributeDefs
            if a.id < 0xF000 and (a.type is not t.LVBytes or a == ext_pan)
        ]
        await self.read_attributes(wanted, allow_cache=False)


class OutglowSense(CustomCluster):
    """Motion sensing, manufacturer cluster 0xFC5E (crates/zigbee-sense/src/lib.rs).

    `motion_sensing` is this quirk's own switch, never sent to the bulb: on is a
    probe rate (the last one it had, else 5 a second), off is 0, and any rate
    above 0 reads as on.
    """

    cluster_id: Final = 0xFC5E
    name: Final = "Outglow motion sensing"
    ep_attribute: Final = "outglow_sense"

    class AttributeDefs(BaseAttributeDefs):
        motion_sensitivity: Final = _mfr(0x0000, t.uint8_t, "rw")
        motion_probe_rate: Final = _mfr(0x0001, t.uint8_t, "rw")
        motion_links: Final = _mfr(0x0002, t.LVBytes)
        motion_calibrate: Final = _mfr(0x0003, t.uint8_t, "rw")
        motion_self_tuning: Final = _mfr(0x0004, t.uint8_t, "rw")
        motion_line_sensitivity: Final = _mfr(0x0005, t.LVBytes)
        motion_auto_calibration: Final = _mfr(0x0006, t.uint8_t, "rw")
        motion_activity_rate: Final = _mfr(0x0007, t.uint8_t, "rw")
        motion_zone: Final = _mfr(0xFF43, t.uint8_t)
        motion_line_state: Final = _mfr(0xFF46, t.bitmap16)
        motion_line_activity: Final = _mfr(0xFF47, t.LVBytes)
        # virtual (see the class): an id the bulb does not have, never on the air
        motion_sensing: Final = _mfr(0xF000, t.Bool, "rw")

    _VIRTUAL: Final = 0xF000
    _RATE: Final = 0x0001

    def __init__(self, *args: Any, **kwargs: Any) -> None:
        super().__init__(*args, **kwargs)
        self._last_rate = SENSE_ON_RATE

    def _is_virtual(self, attr: Any) -> bool:
        try:
            return self.find_attribute(attr).id == self._VIRTUAL
        except KeyError:
            return False

    def _update_attribute(self, attrid: Any, value: Any) -> None:
        super()._update_attribute(attrid, value)
        attr_id = attrid.id if isinstance(attrid, ZCLAttributeDef) else attrid
        if attr_id == self._RATE and value is not None:
            self._rate_known(int(value))

    def _rate_known(self, rate: int) -> None:
        if rate:
            self._last_rate = rate
        if self.get(self._VIRTUAL) != bool(rate):
            super()._update_attribute(self._VIRTUAL, t.Bool(bool(rate)))

    async def read_attributes(self, attributes: list, allow_cache: bool = False, only_cache: bool = False,
                              manufacturer: Any = UNDEFINED, **kwargs: Any) -> Any:
        virtual = [a for a in attributes if self._is_virtual(a)]
        if not virtual:
            return await super().read_attributes(attributes, allow_cache, only_cache, manufacturer, **kwargs)
        rest = [a for a in attributes if not self._is_virtual(a)]
        rate_name = self.AttributeDefs.motion_probe_rate.name
        asked_rate = any(self.find_attribute(a).id == self._RATE for a in rest)
        success, failure = await super().read_attributes(
            rest if asked_rate else [*rest, rate_name], allow_cache, only_cache, manufacturer, **kwargs
        )
        rate = next((v for k, v in success.items() if self.find_attribute(k).id == self._RATE), None)
        if not asked_rate:
            success.pop(rate_name, None)
            failure.pop(rate_name, None)
        for a in virtual:
            if rate is None:
                failure[a] = foundation.Status.FAILURE
            else:
                success[a] = t.Bool(bool(rate))
        return success, failure

    async def write_attributes(self, attributes: dict, manufacturer: Any = UNDEFINED, **kwargs: Any) -> Any:
        out: dict = {}
        for attr, value in attributes.items():
            if self._is_virtual(attr):
                out[self.AttributeDefs.motion_probe_rate.name] = self._last_rate if value else 0
            else:
                out[attr] = value
        result = await super().write_attributes(out, manufacturer, **kwargs)
        rate = self.get(self._RATE)
        if rate is not None:
            self._rate_known(int(rate))
        return result


# --- the quirk -------------------------------------------------------------------------------------

DIAG = Diagnostic.cluster_id
D = EntityType.DIAGNOSTIC
TOTAL = SensorStateClass.TOTAL_INCREASING
MEASURE = SensorStateClass.MEASUREMENT


def _diagnostics(b: QuirkBuilder) -> QuirkBuilder:
    """Diagnostics 0x0B05: a few enabled (the "summary" of the Z2M converter), the rest off by default."""

    def counter(name: str, label: str, *, on: bool = False, unit: str | None = None,
                device_class: SensorDeviceClass | None = None, state: SensorStateClass | None = TOTAL) -> None:
        b.sensor(
            name, DIAG, entity_type=D, state_class=state, unit=unit, device_class=device_class,
            suggested_display_precision=0, initially_disabled=not on,
            # the enabled ones are read again at each start of Home Assistant; the others once, at the join
            attribute_initialized_from_cache=not on,
            translation_key=name, fallback_name=label,
        )

    def text(name: str, label: str, converter: Any, *, on: bool = False) -> None:
        b.sensor(
            name, DIAG, entity_type=D, attribute_converter=converter, initially_disabled=not on,
            attribute_initialized_from_cache=not on, translation_key=name, fallback_name=label,
        )

    # standard (ZCL8 3.15.2.2); 0x011B (average MAC retries, rounded) is endpoint 3's value already
    counter("number_of_resets", "Restarts", on=True)
    counter("persistent_memory_writes", "Records written to flash")
    for name, label in (
        ("mac_rx_bcast", "MAC broadcasts received"),
        ("mac_tx_bcast", "MAC broadcasts sent"),
        ("mac_rx_ucast", "MAC unicasts received"),
    ):
        counter(name, label)
    counter("mac_tx_ucast", "MAC unicasts sent", on=True)
    counter("mac_tx_ucast_retry", "MAC unicast retries", on=True)
    counter("mac_tx_ucast_fail", "MAC unicasts failed", on=True)
    for name, label in (
        ("aps_rx_bcast", "APS broadcasts received"),
        ("aps_tx_bcast", "APS broadcasts sent"),
        ("aps_rx_ucast", "APS unicasts received"),
        ("aps_tx_ucast_success", "APS unicasts sent"),
        ("aps_tx_ucast_retry", "APS retries"),
        ("aps_tx_ucast_fail", "APS unicasts failed"),
        ("route_disc_initiated", "Route discoveries started"),
        ("neighbor_added", "Neighbours added"),
        ("neighbor_removed", "Neighbours removed"),
        ("neighbor_stale", "Neighbours gone silent"),
        ("join_indication", "Devices joined through this bulb"),
        ("child_moved", "Children removed"),
        ("nwk_fc_failure", "NWK frame counter failures"),
        ("aps_fc_failure", "APS frame counter failures"),
        ("aps_unauthorized_key", "APS unauthorised key"),
        ("nwk_decrypt_failures", "NWK decryption failures"),
        ("aps_decrypt_failures", "APS decryption failures"),
        ("packet_buffer_allocate_failures", "Buffer allocation failures"),
        ("relayed_ucast", "Unicasts relayed"),
        ("phy_to_mac_queue_limit_reached", "Radio receive queue full"),
        ("packet_validate_drop_count", "Malformed frames dropped"),
    ):
        counter(name, label)
    counter("last_message_lqi", "LQI of the last read", state=MEASURE)
    counter("last_message_rssi", "RSSI of the last read", unit=DBM,
            device_class=SensorDeviceClass.SIGNAL_STRENGTH, state=MEASURE)

    # manufacturer-specific (code 0x1141); 0x5003 neighbours and 0x5004 children are endpoints 5 and 6
    counter("outglow_uptime", "Uptime", on=True, unit=SECONDS, device_class=SensorDeviceClass.DURATION)
    b.enum("outglow_reset_cause", ResetCause, DIAG, entity_platform=EntityPlatform.SENSOR, entity_type=D,
           attribute_initialized_from_cache=False, translation_key="outglow_reset_cause",
           fallback_name="Last start cause")
    counter("outglow_watchdog_resets", "Watchdog restarts", on=True)
    for name, label in (
        ("outglow_relay_drop_queue_full", "Relayed frames lost: queue full"),
        ("outglow_relay_drop_no_route", "Relayed frames lost: no route"),
        ("outglow_relay_drop_mac_fail", "Relayed frames lost: next hop silent"),
        ("outglow_relay_drop_duplicate", "Relayed duplicates dropped"),
        ("outglow_nwk_status_sent", "Network Status sent"),
        ("outglow_broadcast_drop_table_full", "Broadcasts dropped: table full"),
        ("outglow_broadcast_queue_full", "Broadcasts sent once: queue full"),
        ("outglow_cca_busy", "Channel busy assessments"),
        ("outglow_channel_access_failures", "Channel access failures"),
        ("outglow_indirect_dropped", "Frames for sleeping children dropped"),
        ("outglow_indirect_expired", "Frames for sleeping children expired"),
        ("outglow_ble_lends", "Radio lent to Bluetooth"),
        ("outglow_flash_erases", "Settings flash erases"),
        ("outglow_rssi_below_90", "Frames below -90 dBm"),
        ("outglow_rssi_90_to_80", "Frames at -90..-80 dBm"),
        ("outglow_rssi_80_to_70", "Frames at -80..-70 dBm"),
        ("outglow_rssi_70_to_60", "Frames at -70..-60 dBm"),
        ("outglow_rssi_above_60", "Frames above -60 dBm"),
        ("outglow_nwk_status_received", "Network Status received"),
        ("outglow_ble_connections", "Bluetooth connections"),
        ("outglow_ble_disconnects", "Bluetooth disconnections"),
        ("outglow_ble_links_lost", "Bluetooth links lost"),
        ("outglow_ble_events", "Bluetooth connection events"),
        ("outglow_ble_events_skipped", "Bluetooth connection events missed"),
    ):
        counter(name, label)
    counter("outglow_ble_ms", "Radio time lent to Bluetooth", unit=MILLISECONDS,
            device_class=SensorDeviceClass.DURATION)
    for name, label in (
        ("outglow_rx_queue_peak", "Radio queue peak"),
        ("outglow_indirect_peak", "Indirect queue peak"),
        ("outglow_routes_used", "Routing table entries"),
        ("outglow_nwk_channel", "Channel"),
        ("outglow_nwk_update_id", "Network update id"),
        ("outglow_nwk_key_seq", "Network key sequence"),
        ("outglow_nwk_depth", "Network depth"),
    ):
        counter(name, label, state=MEASURE)
    counter("outglow_noise_floor", "Noise floor", on=True, unit=DBM,
            device_class=SensorDeviceClass.SIGNAL_STRENGTH, state=MEASURE)
    counter("outglow_noise_floor_max", "Noise floor, highest", unit=DBM,
            device_class=SensorDeviceClass.SIGNAL_STRENGTH, state=MEASURE)
    text("outglow_coordinator_next_hop", "Next hop to the coordinator", nwk_address, on=True)
    counter("outglow_coordinator_link_cost", "Link cost to the coordinator", on=True, state=MEASURE)
    b.binary_sensor("outglow_coordinator_many_to_one", DIAG, entity_type=D, initially_disabled=True,
                    attribute_converter=bool, translation_key="outglow_coordinator_many_to_one",
                    fallback_name="Route from many-to-one")
    text("outglow_last_nwk_status_received", "Last Network Status received", nwk_status)
    text("outglow_last_nwk_status_sent", "Last Network Status sent", nwk_status)
    text("outglow_nwk_pan_id", "PAN id", lambda v: f"0x{v:04x}")
    text("outglow_nwk_ext_pan_id", "Extended PAN id", eui64)
    text("outglow_nwk_parent", "Joined through", nwk_address)
    counter("outglow_nwk_frame_counter", "NWK frame counter")
    counter("outglow_loop_max", "Longest main loop round", on=True, unit=MICROSECONDS,
            device_class=SensorDeviceClass.DURATION, state=MEASURE)
    for name, label in (
        ("outglow_ble_lend_max", "Longest Bluetooth loan"),
        ("outglow_flash_busy_max", "Longest flash erase"),
    ):
        counter(name, label, unit=MICROSECONDS, device_class=SensorDeviceClass.DURATION, state=MEASURE)
    counter("outglow_stack_free", "Stack never used", unit=BYTES,
            device_class=SensorDeviceClass.DATA_SIZE, state=MEASURE)
    counter("outglow_irq_stack_free", "Interrupt stack never used", unit=BYTES,
            device_class=SensorDeviceClass.DATA_SIZE, state=MEASURE)

    b.command_button("outglow_refresh", DIAG, entity_type=D, translation_key="outglow_refresh",
                     fallback_name="Refresh diagnostics")
    b.command_button("outglow_clear_counters", DIAG, entity_type=EntityType.CONFIG, initially_disabled=True,
                     translation_key="outglow_clear_counters", fallback_name="Clear diagnostics counters")
    return b


# the endpoints of the bulb's standard objects (crates/zigbee-bulb/docs/objects.md)
EP_ALLOW_CHILDREN: Final = 7
EP_BLE_WINDOW: Final = 8
EP_BLE_MODE: Final = 9
PRESENT_VALUE: Final = "present_value"
# a setting changed by the bulb itself (a reset to factory defaults) or by another node is reported:
# every generic object's PresentValue is reportable (ZCL8 3.14)
SETTING_REPORTS: Final = ReportingConfig(min_interval=0, max_interval=3600, reportable_change=1)


def _objects(b: QuirkBuilder) -> QuirkBuilder:
    """Endpoint 7, Binary Value: whether end devices may join through the bulb."""
    return b.switch(PRESENT_VALUE, BinaryValue.cluster_id, endpoint_id=EP_ALLOW_CHILDREN,
                    entity_type=EntityType.CONFIG, attribute_initialized_from_cache=False,
                    reporting_config=SETTING_REPORTS, unique_id_suffix="allow_children", translation_key="allow_children",
                    fallback_name="Allow end devices to join")


def _bluetooth(b: QuirkBuilder) -> QuirkBuilder:
    """Endpoints 8 and 9: the window after power-on and the mode (endpoint 10, running, is ZHA's own)."""
    return (
        b.number(PRESENT_VALUE, AnalogValue.cluster_id, endpoint_id=EP_BLE_WINDOW, min_value=1, max_value=1440,
                 step=1, unit=MINUTES, mode="box", entity_type=EntityType.CONFIG,
                 attribute_initialized_from_cache=False, reporting_config=SETTING_REPORTS,
                 unique_id_suffix="ble_window",
                 translation_key="ble_window", fallback_name="Bluetooth window after power-on")
        .enum(PRESENT_VALUE, BleMode, MultistateValue.cluster_id, endpoint_id=EP_BLE_MODE,
              entity_type=EntityType.CONFIG, attribute_initialized_from_cache=False,
              reporting_config=SETTING_REPORTS, unique_id_suffix="ble_mode", translation_key="ble_mode", fallback_name="Bluetooth")
    )


def _sense(b: QuirkBuilder) -> QuirkBuilder:
    """0xFC5E: the motion sensing (occupancy and its timeout are ZHA's own, from 0x0406)."""
    s = OutglowSense
    a = s.AttributeDefs
    c = s.cluster_id
    return (
        b.replaces(s)
        .switch(a.motion_sensing.name, c, entity_type=EntityType.STANDARD, attribute_initialized_from_cache=False,
                translation_key="motion_sensing", fallback_name="Motion sensing")
        .number(a.motion_sensitivity.name, c, min_value=0, max_value=100, step=1,
                attribute_initialized_from_cache=False, translation_key="motion_sensitivity",
                fallback_name="Motion sensitivity")
        .switch(a.motion_auto_calibration.name, c, attribute_initialized_from_cache=False,
                translation_key="motion_auto_calibration", fallback_name="Motion automatic calibration")
        .switch(a.motion_self_tuning.name, c, attribute_initialized_from_cache=False,
                translation_key="motion_self_tuning", fallback_name="Motion self-tuning")
        .write_attr_button(a.motion_calibrate.name, SENSE_CALIBRATION_S, c,
                           unique_id_suffix="motion_calibrate_start", translation_key="motion_calibrate_start",
                           fallback_name="Calibrate motion sensing (room empty, 60 s)")
        .write_attr_button(a.motion_calibrate.name, 0, c, unique_id_suffix="motion_calibrate_stop",
                           initially_disabled=True, translation_key="motion_calibrate_stop",
                           fallback_name="Stop the motion calibration")
        .sensor(a.motion_calibrate.name, c, entity_type=D, unit=SECONDS, suggested_display_precision=0,
                unique_id_suffix="motion_calibration_left", translation_key="motion_calibration_left",
                fallback_name="Motion calibration time left")
        .number(a.motion_probe_rate.name, c, min_value=0, max_value=10, step=1, unit="/s",
                initially_disabled=True, translation_key="motion_probe_rate",
                fallback_name="Motion probe rate (advanced)")
        .number(a.motion_activity_rate.name, c, min_value=0, max_value=5, step=1, unit="/s",
                initially_disabled=True, translation_key="motion_activity_rate",
                fallback_name="Motion activity reports (advanced)")
        .sensor(a.motion_links.name, c, entity_type=D, attribute_converter=link_count,
                state_class=MEASURE, suggested_display_precision=0, translation_key="motion_links",
                fallback_name="Motion links")
        .sensor(a.motion_line_state.name, c, entity_type=D, attribute_converter=bit_count,
                state_class=MEASURE, suggested_display_precision=0, initially_disabled=True,
                unique_id_suffix="motion_links_moving", translation_key="motion_links_moving",
                fallback_name="Motion links seeing motion")
    )


def _has(cluster_id: int):
    def has(device: Any) -> bool:
        ep = device.endpoints.get(1)
        return ep is not None and cluster_id in getattr(ep, "in_clusters", {})

    return has


def _lacks(cluster_id: int):
    has = _has(cluster_id)
    return lambda device: not has(device)


def _has_ble(device: Any) -> bool:
    """An image with Bluetooth has the objects of endpoints 4 and 8 to 10; one without has none of them."""
    ep = device.endpoints.get(EP_BLE_MODE)
    return ep is not None and MultistateValue.cluster_id in getattr(ep, "in_clusters", {})


# One quirk for each mix of the optional parts: an image without Bluetooth has no endpoints 8 to 10,
# one built with `--no-sense` no 0xFC5E (a replaced cluster would be added where the bulb has none).
for ble in (True, False):
    for sense in (True, False):
        builder = QuirkBuilder()
        for model in MODELS:
            builder.applies_to(MANUFACTURER, model)
        builder.replaces(OutglowDiagnostic)
        builder.filter(_has_ble if ble else (lambda device: not _has_ble(device)))
        builder.filter(_has(OutglowSense.cluster_id) if sense else _lacks(OutglowSense.cluster_id))
        _diagnostics(builder)
        _objects(builder)
        if ble:
            _bluetooth(builder)
        if sense:
            _sense(builder)
        builder.add_to_registry()
