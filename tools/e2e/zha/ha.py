"""Smoke test in Home Assistant itself (Docker): the quirk loads via `zha: custom_quirks_path:`.

A fresh Home Assistant (the image's version, 2026.12.0 when written) in a
container named `outglow-ha-e2e` with host networking on its own port, a
minimal configuration, the repository's zha/ mounted read-only as the custom
quirks folder. Onboarding and the ZHA config flow go through the REST API (a
socket:// path to the bridge, a new network); the rest through the websocket
API: permit joining, wait for the bulb, then check the ZHA device (quirk
applied, quirk class) and the entity registry (every entity of the quirk: its
domain, category, whether it is disabled by default, its unit), and drive two
of them through HA services (the light and the Bluetooth mode), watching the
bridge log.
"""

from __future__ import annotations

import asyncio
import json
import subprocess
import time
from pathlib import Path
from typing import Any

import aiohttp

from bridge import Bridge

IMAGE = "ghcr.io/home-assistant/home-assistant:stable"
CONTAINER = "outglow-ha-e2e"
QUIRKS_IN_CONTAINER = "/config/custom_zha_quirks"


def docker(*args: str, check: bool = True) -> str:
    return subprocess.run(["docker", *args], check=check, capture_output=True, text=True).stdout.strip()


def fresh_config(cfg: Path, port: int) -> None:
    if cfg.exists():  # written by the container as root: remove it from inside one
        docker("run", "--rm", "-v", f"{cfg.parent}:/w", "--entrypoint", "rm", IMAGE, "-rf", f"/w/{cfg.name}")
    cfg.mkdir(parents=True)
    (cfg / "configuration.yaml").write_text(f"""\
# minimal: no discovery integrations (the container shares the host network)
http:
  server_port: {port}
api:
config:
onboarding:
websocket_api:
frontend:
logger:
  default: warning
  logs:
    zhaquirks: info
zha:
  custom_quirks_path: {QUIRKS_IN_CONTAINER}
""")
    # Home Assistant 2026.12 keeps the HTTP settings in .storage/http and takes the port of its
    # YAML only once; seeded here, a restart (the ZHA config flow) does not fall back to 8123
    (cfg / ".storage").mkdir()
    (cfg / ".storage" / "http").write_text(json.dumps({
        "version": 3, "minor_version": 2, "key": "http",
        "data": {"stable": {"server_port": port, "ssl_peer_certificate_remote": False,
                            "cors_allowed_origins": ["https://cast.home-assistant.io"], "login_attempts_threshold": -1,
                            "ip_ban_enabled": True, "ssl_profile": "intermediate_v6", "use_x_frame_options": True,
                            "created_at": "2026-01-01T00:00:00+00:00", "error": None, "error_message": None},
                 "pending": None, "yaml_migration_done": True},
    }))


class HA:
    def __init__(self, port: int) -> None:
        self.base = f"http://127.0.0.1:{port}"
        self.http = aiohttp.ClientSession()
        self.token = ""
        self.ws: aiohttp.ClientWebSocketResponse | None = None
        self.msg_id = 0

    async def close(self) -> None:
        if self.ws:
            await self.ws.close()
        await self.http.close()

    async def wait_up(self, timeout: float) -> bool:
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            try:
                async with self.http.get(f"{self.base}/api/onboarding") as r:
                    if r.status == 200:
                        return True
            except aiohttp.ClientError:
                pass
            await asyncio.sleep(2)
        return False

    async def post(self, path: str, body: Any = None, form: dict | None = None, auth: bool = True) -> Any:
        headers = {"Authorization": f"Bearer {self.token}"} if auth and self.token else {}
        kw = {"data": form} if form is not None else {"json": body if body is not None else {}}
        async with self.http.post(f"{self.base}{path}", headers=headers, **kw) as r:
            text = await r.text()
            if r.status >= 400:
                raise RuntimeError(f"POST {path}: {r.status} {text[:300]}")
            return json.loads(text) if text else None

    async def get(self, path: str) -> Any:
        async with self.http.get(f"{self.base}{path}", headers={"Authorization": f"Bearer {self.token}"}) as r:
            return await r.json()

    async def onboard(self) -> None:
        cid = f"{self.base}/"
        user = await self.post("/api/onboarding/users", {
            "client_id": cid, "name": "Outglow e2e", "username": "e2e", "password": "outglow-e2e", "language": "en",
        }, auth=False)
        tok = await self.post("/auth/token", form={
            "grant_type": "authorization_code", "code": user["auth_code"], "client_id": cid,
        }, auth=False)
        self.token = tok["access_token"]
        for step in ("core_config", "analytics"):
            await self.post(f"/api/onboarding/{step}", {})

    async def zha_flow(self, path: str, log: list[str]) -> dict:
        r = await self.post("/api/config/config_entries/flow", {"handler": "zha", "show_advanced_options": True})
        for _ in range(30):
            kind, step, fid = r.get("type"), r.get("step_id"), r.get("flow_id")
            log.append(f"{kind}:{step}")
            if kind == "create_entry":
                return r
            if kind == "abort":
                raise RuntimeError(f"ZHA config flow aborted: {r.get('reason')}")
            if kind == "progress":
                await asyncio.sleep(2)
                r = await self.get(f"/api/config/config_entries/flow/{fid}")
                continue
            if kind == "menu":
                options = r.get("menu_options") or []
                pick = next((o for o in ("setup_strategy_recommended", "form_new_network") if o in options), options[0])
                body: dict = {"next_step_id": pick}
            elif step == "choose_serial_port":
                body = {"path": path}
            elif step == "manual_pick_radio_type":
                schema = r["data_schema"][0]
                body = {"radio_type": next(o for o in schema["options"] if "ConBee" in str(o))}
                body["radio_type"] = body["radio_type"][0] if isinstance(body["radio_type"], list) else body["radio_type"]
            elif step == "manual_port_config":
                body = {"path": path, "baudrate": 115200, "flow_control": "none"}
            else:
                body = {}
            r = await self.post(f"/api/config/config_entries/flow/{fid}", body)
        raise RuntimeError(f"ZHA config flow did not finish: {log}")

    async def connect(self) -> None:
        self.ws = await self.http.ws_connect(f"{self.base}/api/websocket")
        await self.ws.receive_json()
        await self.ws.send_json({"type": "auth", "access_token": self.token})
        ok = await self.ws.receive_json()
        if ok.get("type") != "auth_ok":
            raise RuntimeError(f"websocket auth: {ok}")

    async def call(self, msg_type: str, **kw: Any) -> Any:
        assert self.ws
        self.msg_id += 1
        mid = self.msg_id
        await self.ws.send_json({"id": mid, "type": msg_type, **kw})
        while True:
            m = await self.ws.receive_json(timeout=60)
            if m.get("id") == mid and m.get("type") == "result":
                if not m.get("success"):
                    raise RuntimeError(f"{msg_type}: {m.get('error')}")
                return m.get("result")


async def run(bridge: Bridge, res, work: Path, port: int, quirks: Path, join_timeout: float, keep: bool,
              container: str = CONTAINER) -> None:
    from run import EXPECTED, MEASURED_EACH_MINUTE  # the same expectations as the in-process test

    sec = "ha"
    cfg = work / "config"
    docker("rm", "-f", container, check=False)
    fresh_config(cfg, port)
    docker("run", "-d", "--name", container, "--network", "host", "-e", "TZ=UTC",
           "-v", f"{cfg}:/config", "-v", f"{quirks}:{QUIRKS_IN_CONTAINER}:ro", IMAGE)
    version = docker("exec", container, "python3", "-c",
                     "import homeassistant.const as c, zha, importlib.metadata as m;"
                     "print(c.__version__, 'zha', m.version('zha'), 'zigpy', m.version('zigpy'), 'zha-quirks', m.version('zha-quirks'))",
                     check=False)
    ha = HA(port)
    try:
        up = await ha.wait_up(240)
        if not res.add(sec, "Home Assistant up", up, f"{version}, http://127.0.0.1:{port}, container {container}"):
            return
        await ha.onboard()
        steps: list[str] = []
        entry = await ha.zha_flow(bridge.url, steps)
        res.add(sec, "ZHA config flow (socket://, new network)", entry.get("type") == "create_entry",
                f"{' > '.join(steps)}; {entry.get('result', {}).get('state') if isinstance(entry.get('result'), dict) else ''}")
        await ha.connect()

        # the quirk was loaded from custom_quirks_path (the zhaquirks log line)
        await asyncio.sleep(2)
        logs = docker("logs", container, check=False) + subprocess.run(
            ["docker", "logs", container], capture_output=True, text=True).stderr
        res.add(sec, "custom quirks loaded", "Loaded custom quirks" in logs,
                "zhaquirks: Loaded custom quirks" if "Loaded custom quirks" in logs else logs[-300:])

        mark = bridge.mark()
        await ha.call("call_service", domain="zha", service="permit", service_data={"duration": 180})
        cycled = await bridge.wait(r"bulb: power cycle", mark, 15)
        res.add(sec, "zha.permit reaches the bulb", cycled is not None)

        device = None
        end = time.monotonic() + join_timeout
        while time.monotonic() < end:
            devices = await ha.call("zha/devices")
            device = next((d for d in devices if d.get("manufacturer") == "Outglow"), None)
            if device and device.get("entities") and len(device["entities"]) > 20:
                break
            await asyncio.sleep(3)
        if not res.add(sec, "bulb paired and interviewed", bool(device and device.get("entities")),
                       f"{device.get('manufacturer')} / {device.get('model')}, {len(device.get('entities', []))} entities"
                       if device else "no device"):
            return
        await asyncio.sleep(5)  # entities still being added to the registry
        device = await ha.call("zha/device", ieee=device["ieee"])
        res.add(sec, "quirk applied", bool(device.get("quirk_applied")) and str(device.get("quirk_class", "")).startswith("outglow:"),
                f"quirk_applied={device.get('quirk_applied')} quirk_class={device.get('quirk_class')}")

        # the entity registry: every entity of the quirk with its domain, category, enabled state
        registry = await ha.call("config/entity_registry/list")
        prefix = f"{device['ieee']}-"
        ours = {str(e["unique_id"])[len(prefix):].split("-", 1)[-1]: e for e in registry
                if e.get("platform") == "zha" and str(e.get("unique_id", "")).startswith(prefix)}
        states = {s["entity_id"]: s for s in await ha.get("/api/states")}
        bad, n = [], 0
        for suffix, platform, category, unit, enabled in EXPECTED:
            e = ours.get(suffix)
            if e is None:
                bad.append(f"{suffix}: missing")
                continue
            n += 1
            domain = e["entity_id"].split(".")[0]
            disabled = e.get("disabled_by")
            problems = []
            if domain != platform:
                problems.append(f"domain {domain}")
            if e.get("entity_category") != category:
                problems.append(f"category {e.get('entity_category')}")
            if enabled != (disabled is None):
                problems.append(f"disabled_by {disabled}")
            st = states.get(e["entity_id"])
            if enabled and st is not None:
                if unit is not None and st["attributes"].get("unit_of_measurement") != unit:
                    problems.append(f"unit {st['attributes'].get('unit_of_measurement')}")
                unknown_ok = suffix in MEASURED_EACH_MINUTE and st["state"] == "unknown"  # the first minute
                if platform in ("sensor", "binary_sensor", "select", "switch", "number") and st["state"] in ("unavailable", "unknown") and not unknown_ok:
                    problems.append(f"state {st['state']}")
            elif enabled:
                problems.append("no state")
            if problems:
                bad.append(f"{suffix}: {', '.join(problems)}")
        res.add(sec, f"entity registry: the {len(EXPECTED)} quirk entities", not bad,
                "; ".join(bad) if bad else f"{n} found; domains, categories, disabled by default, units and states as expected")
        names = {suffix: e["entity_id"] for suffix, e in ours.items()}
        res.add(sec, "entity ids (examples)", True,
                ", ".join(names.get(s, "?") for s in ("ble_mode", "motion_sensing", "outglow_uptime", "outglow_refresh")))

        # through HA services: a quirk setting and the light
        ble = names.get("ble_mode")
        if ble:
            mark = bridge.mark()
            await ha.call("call_service", domain="select", service="select_option",
                          service_data={"entity_id": ble, "option": "off"})
            w = await bridge.wait(r"ep9 profile 0x0104 cluster 0x0014: [01]0[0-9a-f]{2}0255002103", mark, 10)
            r = await bridge.wait(r"ep9 -> coordinator profile 0x0104 cluster 0x0014: [01]8\w\w0400", mark, 10)
            await asyncio.sleep(1)
            st = (await ha.get(f"/api/states/{ble}")).get("state")
            res.add(sec, "select.select_option Bluetooth -> off", bool(w and r) and st == "off",
                    f"write {'seen' if w else 'missing'}, response {'SUCCESS' if r else 'missing'}, state {st}")
            await ha.call("call_service", domain="select", service="select_option",
                          service_data={"entity_id": ble, "option": "always on"})
        light = next((e["entity_id"] for e in registry if e.get("device_id") == device.get("device_reg_id")
                      and e["entity_id"].startswith("light.")), None)
        if light is None:
            light = next((e["entity_id"] for e in registry if e["entity_id"].startswith("light.")
                          and str(e.get("unique_id", "")).startswith(device["ieee"])), None)
        for service, data, want in (("turn_off", {}, "LIGHT OFF"), ("turn_on", {"brightness": 255}, "LIGHT ON, duty 100.0%")):
            mark = bridge.mark()
            await ha.call("call_service", domain="light", service=service, service_data={"entity_id": light, **data})
            line = await bridge.light(mark, timeout=8)
            res.add(sec, f"light.{service} {data or ''}".strip(), bool(line and line.startswith(want)), line or "no LIGHT line")
    finally:
        await ha.close()
        if keep:
            print(f"Home Assistant left running: http://127.0.0.1:{port} (user e2e / outglow-e2e), "
                  f"container {container}, and its bridge")
        else:
            docker("rm", "-f", container, check=False)
