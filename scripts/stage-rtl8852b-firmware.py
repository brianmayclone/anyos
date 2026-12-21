#!/usr/bin/env python3
"""Stage the pinned, redistributable RTL8852B firmware for an image build."""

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

def stage(output: Path) -> None:
    if output.is_file() and digest(output.read_bytes()) == SHA256:
        return
    with urllib.request.urlopen(URL, timeout=45) as response:
        firmware = base64.b64decode(response.read(), validate=True)
    if digest(firmware) != SHA256:
        raise ValueError("RTL8852B firmware digest does not match the pinned release")
    output.parent.mkdir(parents=True, exist_ok=True)
    temporary = output.with_name(output.name + ".download")
    try:
        temporary.write_bytes(firmware)
        os.replace(temporary, output)
    finally:
        temporary.unlink(missing_ok=True)

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    stage(parser.parse_args().output)
