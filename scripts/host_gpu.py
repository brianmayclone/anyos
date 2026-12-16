#!/usr/bin/env python3
"""Resolve the DRM render node of a host GPU without opening or rebinding it."""
import argparse
from pathlib import Path
import os
import re


VENDORS = {"0x1002": "amd", "0x10de": "nvidia", "0x8086": "intel"}


def adapters(drm=Path("/sys/class/drm")):
    for node in sorted(drm.glob("renderD*")):
        if not re.fullmatch(r"renderD[0-9]+", node.name):
            continue
        device = (node / "device").resolve()
        try:
            vendor = (device / "vendor").read_text().strip()
            chip = (device / "device").read_text().strip()
            driver = (device / "driver").resolve(strict=True).name
        except OSError:
            continue
        yield (device.name, VENDORS.get(vendor, vendor), chip, driver, Path("/dev/dri") / node.name)


def resolve(selection, cards):
    matches = [c for c in cards if selection.lower() in (c[0], c[1], str(c[4]).lower())]
    if len(matches) != 1:
        raise ValueError(f"{selection!r} matches {len(matches)} render nodes. "
                         "Select one PCI address from --list-host-gpus.")
    return matches[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("gpu", nargs="?")
    args = parser.parse_args()
    cards = list(adapters())
    if args.gpu is None:
        print("PCI address   Vendor   Device   Driver      Render node           Access")
        for pci, vendor, chip, driver, node in cards:
            access = "rw" if os.access(node, os.R_OK | os.W_OK) else "unavailable"
            print(f"{pci:13} {vendor:8} {chip:8} {driver:11} {str(node):21} {access}")
        return
    try:
        print(resolve(args.gpu, cards)[4])
    except ValueError as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
