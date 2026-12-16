#!/usr/bin/env python3
"""Exercise two additional SATA disks across shared and distinct HBAs."""
import argparse
import hashlib
from pathlib import Path
import subprocess
import tempfile

from volumes import desktop, options, volume
from xhci_storage import file_command, payload


def run(args, work):
    drives, devices = [], []
    if args.two_controllers:
        devices.append("ahci,id=ahci1")
    for n in (1, 2):
        image = work / f"sata{n}.img"
        volume(image, False)
        drives.append(f"if=none,id=data{n},format=raw,file={image}")
        bus = "ahci1.0" if args.two_controllers and n == 2 else f"ahci0.{n}"
        devices.append(f"ide-hd,drive=data{n},bus={bus}")
    with desktop(args, extra_drives=drives, extra_devices=devices) as (guest, _):
        result = guest.command("mount")
        for disk in (1, 2):
            assert f"/Volumes/disk{disk} type exfat".encode() in result, result[-600:]
        file_command(guest, "cp /System/media/ico.pak /Volumes/disk1/icon.pak")
        file_command(guest, "cp /Volumes/disk1/icon.pak /Volumes/disk2/icon.pak")
        file_command(guest, "umount /Volumes/disk1")
        file_command(guest, "cp /Volumes/disk2/icon.pak /tmp/check.pak")
        file_command(guest, "umount /Volumes/disk2")
        assert b"/Volumes/disk" not in guest.command("mount")
        serial = guest.log.read_bytes()
        assert b"command failed after retries" not in serial and b"AHCI flush failed" not in serial
    expected = (args.sysroot / "System/media/ico.pak").read_bytes()
    for path in sorted(work.glob("sata*.img")):
        actual = payload(path)
        assert actual == expected, path.name
        subprocess.run(["fsck.exfat", "-n", path], check=True)
        print(path.name, len(actual), hashlib.sha256(actual).hexdigest())
    print("PASS AHCI across", 2 if args.two_controllers else 1, "controllers")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/ahci-storage")
    parser.add_argument("--sysroot", type=Path, default=Path("build/sysroot"))
    parser.add_argument("--two-controllers", action="store_true")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        run(args, Path(tmp))
