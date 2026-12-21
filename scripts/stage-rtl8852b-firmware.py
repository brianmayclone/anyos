#!/usr/bin/env python3
"""Stage verified Intel and Realtek firmware and license texts for an image build."""

import argparse
import base64
import hashlib
import os
from pathlib import Path
import urllib.request

URL = (
    "https://kernel.googlesource.com/pub/scm/linux/kernel/git/firmware/"
    "linux-firmware/+/refs/tags/20250917/rtw89/rtw8852b_fw-1.bin?format=TEXT"
)
SHA256 = (Path(__file__).resolve().parents[1] /
          "kernel/src/drivers/network/rtw89/firmware.sha256").read_text().strip()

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
    if output.is_file() and digest(output.read_bytes()) == SHA256:
        return
    with urllib.request.urlopen(URL, timeout=45) as response:
        firmware = base64.b64decode(response.read(), validate=True)
    if digest(firmware) != SHA256:
        raise ValueError("RTL8852B firmware digest does not match the pinned release")
    publish(output, firmware)

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    stage(parser.parse_args().output)
