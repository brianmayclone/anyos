#!/usr/bin/env python3
"""Stage verified Intel and Realtek firmware and license texts for an image build."""

import argparse
import base64
import hashlib
import os
from pathlib import Path
import time
import urllib.request

BASE = (
    "https://kernel.googlesource.com/pub/scm/linux/kernel/git/firmware/"
    "linux-firmware/+/refs/tags/20250917/"
)
URL = BASE + "rtw89/rtw8852b_fw-1.bin?format=TEXT"
SHA256 = (Path(__file__).resolve().parents[1] /
          "kernel/src/drivers/network/rtw89/firmware.sha256").read_text().strip()

# Verified files by their digest, for all build folders of this computer.
CACHE = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "anyos/firmware"
TRIES = 4

def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()

def publish(output: Path, data: bytes) -> None:
    if output.is_file() and output.read_bytes() == data:
        return
    output.parent.mkdir(parents=True, exist_ok=True)
    temporary = output.with_name(output.name + ".download")
    try:
        temporary.write_bytes(data)
        os.replace(temporary, output)
    finally:
        temporary.unlink(missing_ok=True)

def stage(output: Path, root: Path = Path(__file__).resolve().parents[1]) -> None:
    manifest = root / "drivers/network/wifi.sha256"
    files = {}
    for entry in manifest.read_text().splitlines():
        expected, name = entry.split()
        data = (root / "sysroot/System/Drivers/wifi" / name).read_bytes()
        if digest(data) != expected:
            raise ValueError(f"{name} does not match the pinned release")
        files[name] = data
    for name, data in files.items():
        publish(output.parent / name, data)
    for filename, source in (
        ("iwl_wifi/pnvm.sha256", "intel/iwlwifi"),
        ("iwl_wifi/ucode.sha256", "intel/iwlwifi"),
        ("wlan/firmware.sha256", "rtw89"),
        ("wlan/rtw88.sha256", "rtw88"),
    ):
        manifest = root / "drivers/network" / filename
        for entry in manifest.read_text().splitlines():
            expected, name = entry.split()
            fetch(output.parent / name, BASE + f"{source}/{name}?format=TEXT", expected)
    # Corrections for wired adapters, beside the folder of Wi-Fi
    for entry in (root / "drivers/network/realtek/firmware.sha256").read_text().splitlines():
        expected, name = entry.split()
        fetch(output.parent.parent / "ethernet" / name, BASE + f"rtl_nic/{name}?format=TEXT", expected)
    fetch(output, URL, SHA256)


def fetch(output: Path, url: str, expected: str) -> None:
    if output.is_file() and digest(output.read_bytes()) == expected:
        return
    kept = CACHE / expected
    if kept.is_file() and digest(data := kept.read_bytes()) == expected:
        publish(output, data)
        return
    firmware = download(url)
    if digest(firmware) != expected:
        raise ValueError(f"{output.name} digest does not match the pinned release")
    publish(output, firmware)
    try:
        publish(kept, firmware)
    except OSError:
        pass  # Only the next build is slower.


def download(url: str) -> bytes:
    """The server is sometimes out of reach for a moment."""
    for left in reversed(range(TRIES)):
        try:
            with urllib.request.urlopen(url, timeout=45) as response:
                return base64.b64decode(response.read(), validate=True)
        except (OSError, ValueError) as error:
            if not left:
                raise
            print(f"{url}: {error}, trying again", flush=True)
            time.sleep(5 * (TRIES - left))
    raise AssertionError

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    stage(parser.parse_args().output)
