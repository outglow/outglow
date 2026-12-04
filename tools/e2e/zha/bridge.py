"""The emulated bulb behind a deCONZ serial bridge (emulator/rs/scenarios/examples/deconz_bridge.rs).

Builds the bridge, starts it on a free port with the real firmware image and
follows its log: every APS frame both ways and the PWM state of the emulated
chip ("LIGHT ON, duty x%", "LIGHT OFF").
"""

from __future__ import annotations

import asyncio
import datetime as dt
import os
import re
import socket
import subprocess
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
IMAGE = ROOT / "target/tc32/bulb-tc32.bin"
BRIDGE = ROOT / "emulator/rs/target/release/examples/deconz_bridge"
# images from before this do not answer reads of their OTA client cluster: ZHA's interview hangs
IMAGE_NOT_BEFORE = dt.datetime(2026, 12, 1)
# the user's own instance listens here: never take it
RESERVED_PORTS = {20000}


def cargo_env() -> dict[str, str]:
    env = dict(os.environ)
    env["PATH"] = f"{Path.home() / '.cargo/bin'}:{env.get('PATH', '')}"
    return env


def check_image(image: Path = IMAGE) -> str:
    if not image.exists():
        raise SystemExit(f"no firmware image at {image}: build it with `nix develop -c cargo xtask build`")
    built = dt.datetime.fromtimestamp(image.stat().st_mtime)
    if built < IMAGE_NOT_BEFORE:
        raise SystemExit(f"{image} is from {built:%Y-%m-%d}, older than the OTA client fix: rebuild it")
    return f"{image.relative_to(ROOT)}, built {built:%Y-%m-%d %H:%M}"


def build_bridge() -> None:
    subprocess.run(
        ["cargo", "build", "--release", "-q", "-p", "scenarios", "--example", "deconz_bridge"],
        cwd=ROOT / "emulator/rs", env=cargo_env(), check=True,
    )


def free_port(start: int = 20001) -> int:
    for port in range(start, start + 200):
        if port in RESERVED_PORTS:
            continue
        with socket.socket() as s:
            try:
                s.bind(("127.0.0.1", port))
            except OSError:
                continue
            return port
    raise SystemExit("no free TCP port from 20001")


class Bridge:
    """One bridge process: a fresh, factory-new bulb and an unformed network."""

    def __init__(self, log_path: Path, port: int | None = None, image: Path = IMAGE) -> None:
        self.port = port or free_port()
        self.log_path = log_path
        self.image = image
        self.proc: subprocess.Popen | None = None

    @property
    def url(self) -> str:
        return f"socket://127.0.0.1:{self.port}"

    def start(self, timeout: float = 20) -> None:
        self.log_path.parent.mkdir(parents=True, exist_ok=True)
        log = self.log_path.open("w")
        self.proc = subprocess.Popen([str(BRIDGE), str(self.image), str(self.port)], cwd=ROOT,
                                     stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            if self.proc.poll() is not None:
                raise SystemExit(f"bridge exited ({self.proc.returncode}): see {self.log_path}")
            if f"deCONZ bridge on tcp/{self.port}" in self.text():
                return
            time.sleep(0.1)
        raise SystemExit(f"bridge did not start in {timeout} s: see {self.log_path}")

    def stop(self) -> None:
        if self.proc and self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(5)
            except subprocess.TimeoutExpired:
                self.proc.kill()

    # --- the log ---------------------------------------------------------------------------------

    def text(self) -> str:
        try:
            return self.log_path.read_text(errors="replace")
        except FileNotFoundError:
            return ""

    def mark(self) -> int:
        return len(self.text())

    def since(self, mark: int) -> str:
        return self.text()[mark:]

    def find(self, pattern: str, mark: int = 0) -> list[re.Match]:
        return list(re.finditer(pattern, self.since(mark), re.M))

    async def wait(self, pattern: str, mark: int = 0, timeout: float = 10) -> re.Match | None:
        end = time.monotonic() + timeout
        while True:
            found = self.find(pattern, mark)
            if found:
                return found[-1]
            if time.monotonic() > end:
                return None
            await asyncio.sleep(0.1)

    async def light(self, mark: int, timeout: float = 10, settle: float = 1.5) -> str | None:
        """The last LIGHT line after `mark`, once no new one came for `settle` s (fades end)."""
        if not await self.wait(r"^\[[ \d.]+\] LIGHT .*$", mark, timeout):
            return None
        count = 0
        while True:
            lines = self.find(r"^\[[ \d.]+\] (LIGHT .*)$", mark)
            if len(lines) == count:
                return lines[-1].group(1)
            count = len(lines)
            await asyncio.sleep(settle)
