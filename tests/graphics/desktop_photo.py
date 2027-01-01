#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Request a diagnostic desktop PNG, then retrieve it after the VM stops."""

import argparse
import bisect
import json
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from selfhost.extract import extract


def request(guest, number, *, expected=None, glass=False):
    """Call on an unlocked test desktop with the desktop-proof compositor."""
    saved = guest.offset
    try:
        guest.offset = guest.log.stat().st_size
        guest.key("ctrl-alt-f12")
        data = guest.wait(rb"DESKTOP_PNG [^\r\n]+[\r\n]", 30)
    finally:
        guest.offset = saved
    match = re.search(
        rb"(?m)^DESKTOP_PNG saved /System/var/desktop-%d\.png [1-9][0-9]*x[1-9][0-9]* "
        rb"card=(true|false) bdf=([0-9a-f]{4}) pci=([0-9a-f]{4}:[0-9a-f]{4}) "
        rb"surface=(true|false) glass=(true|false)(?=[\r\n])" % number, data)
    if not match:
        raise RuntimeError(f"No completed desktop image {number}")
    if expected is not None:
        bdf, pci = expected
        if match.groups()[:3] != (b"true", bdf.encode(), pci.encode()) or match[4] != b"true":
            raise RuntimeError(f"Unconfirmed desktop renderer: {match[0]!r}")
    if glass and match[5] != b"true":
        raise RuntimeError("No glass readback in this frame")
    return match[0].decode()


def check_composition(log):
    """Check all published counters through the end of the supplied log."""
    counts = re.findall(rb"(?m)^DESKTOP_COMPOSE gpu=(\d+) cpu=(\d+)\r?$", log)
    if not counts or not int(counts[-1][0]):
        raise RuntimeError("Missing complete GPU desktop frame")
    if any(int(cpu) for _, cpu in counts):
        raise RuntimeError("CPU composition after renderer switch")
    return int(counts[-1][0])


def prove_desktop(guest, number, expected, size):
    """Call after the pixel test on an unlocked desktop with visible glass."""
    if not expected or len(expected) != 2:
        raise ValueError("expected guest BDF and PCI ID")
    with guest.log.open("rb") as log:
        if not any(line.rstrip(b"\r\n") == b"compositor: Vulkan 2D pixel test passed"
                   for line in log):
            raise RuntimeError("Missing compositor Vulkan 2D pixel test")
    marker = request(guest, number, expected=expected, glass=True)
    check_composition(guest.log.read_bytes())
    if f" {size[0]}x{size[1]} card=" not in marker:
        raise RuntimeError(f"Unexpected desktop size: {marker}")
    return marker


class Overlay:
    """Read only the extents used by the exFAT reader. No full disk copy."""
    def __init__(self, path):
        self.path = path
        info = json.loads(subprocess.check_output(["qemu-img", "info", "--output=json", path]))
        if info["format"] != "qcow2" or info.get("backing-filename-format") != "raw":
            raise ValueError("expected one stopped qcow2 overlay on a raw base")
        self.base = Path(info["full-backing-filename"])
        self.blocks = json.loads(subprocess.check_output(["qemu-img", "map", "--output=json", path]))
        self.starts = [b["start"] for b in self.blocks]

    def stat(self):
        return self.base.stat()

    def open(self, mode):
        if mode != "rb":
            raise ValueError("read-only")
        return self

    def __enter__(self):
        self.top = self.path.open("rb")
        try:
            self.raw = self.base.open("rb")
        except BaseException:
            self.top.close()
            raise
        return self

    def __exit__(self, *exc):
        self.raw.close()
        self.top.close()

    def seek(self, offset):
        self.pos = offset

    def read(self, length):
        data = bytearray()
        while len(data) < length:
            block = self.blocks[bisect.bisect_right(self.starts, self.pos) - 1]
            rel = self.pos - block["start"]
            take = min(length - len(data), block["length"] - rel)
            if take <= 0 or rel < 0:
                raise ValueError("outside image")
            if block["zero"]:
                data.extend(bytes(take))
            else:
                if block["depth"] not in (0, 1) or "offset" not in block or block.get("compressed"):
                    raise ValueError("expected a plain extent")
                source = self.raw if block["depth"] else self.top
                source.seek(block["offset"] + rel)
                part = source.read(take)
                if len(part) != take:
                    raise ValueError("short extent")
                data.extend(part)
            self.pos += take
        return bytes(data)


def collect(disk, number, output):
    from PIL import Image
    extract(Overlay(disk), f"/System/var/desktop-{number}.png", output)
    with Image.open(output, formats=["PNG"]) as image:
        image.load()
        # The framebuffer high byte is not a colour component.
        if image.convert("RGB").getbbox() is None:
            raise RuntimeError("The captured desktop is entirely black")
        return image.size


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("disk", type=Path)
    cli.add_argument("number", type=int)
    cli.add_argument("output", type=Path)
    args = cli.parse_args()
    print(collect(args.disk, args.number, args.output))
