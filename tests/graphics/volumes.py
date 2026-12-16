#!/usr/bin/env python3
"""KVM hotplug regression. The boot disk is read-only via a QEMU snapshot.
Both secondary disks are private exFAT test images in a temporary directory.
"""

import argparse
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import options, desktop


def volume(path, partitioned):
    size = 64 * 1024 * 1024
    with path.open("wb") as out:
        out.truncate(size)
    subprocess.run(
        ["mkfs.exfat", "-L", "DATA" if partitioned else "USB", path],
        check=True,
        stdout=subprocess.DEVNULL,
    )
    if partitioned:
        data = path.read_bytes()
        mbr = bytearray(512)
        mbr[450] = 7
        struct.pack_into("<II", mbr, 454, 2048, size // 512)
        mbr[510:] = bytes([85, 170])
        with path.open("wb") as out:
            out.write(mbr)
            out.seek(2048 * 512)
            out.write(data)


def run(args, work):
    volume(work / "sata.img", True)
    volume(work / "usb.img", False)
    drives = [
        f"if=none,id={name},format=raw,file={work}/{name}.img"
        for name in ["sata", "usb"]
    ]
    with desktop(
        args,
        extra_drives=drives,
        extra_devices=["ide-hd,drive=sata,bus=ahci0.1", args.controller + ",id=usbctl"],
    ) as (guest, mouse):
        initial = guest.command("mount")
        print(initial[-550:], flush=True)
        guest.send("device_add usb-storage,drive=usb,id=stick,bus=usbctl.0")
        time.sleep(4)
        after = guest.command("mount")
        guest.screenshot("attached")
        print(after[-850:], flush=True)
        guest.send("device_del stick")
        time.sleep(3)
        final = guest.command("mount")
        guest.screenshot("removed")
        print(final[-850:], flush=True)
        sata = b"/Volumes/disk1p1 type exfat"
        usb = b"/Volumes/disk12 type exfat"
        assert sata in initial and usb not in initial
        assert sata in after and usb in after
        assert sata in final and usb not in final
    subprocess.run(["fsck.exfat", "-n", work / "usb.img"], check=True)
    print("PASS: MBR data disk remains accessible across USB hotplug and unplug")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/volumes/regression")
    parser.add_argument(
        "--controller", choices=["qemu-xhci", "usb-ehci"], default="qemu-xhci"
    )
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        run(args, Path(tmp))
