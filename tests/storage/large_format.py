#!/usr/bin/env python3
"""Format and remount a disposable 953.8 GiB NVMe partition from Setup."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile
import time

from ntfs_resize import Setup, command


class StorageSetup(Setup):
    def enter(self, text):
        mapping = {" ": "spc", "-": "slash", "y": "z", "z": "y",
                   "/": "shift-7", ">": "shift-less", "V": "shift-v"}
        for char in text:
            self.key(mapping.get(char, char))
        self.key("ret")

SECTORS = 2000409264
START = 2048


def exercise(args, folder):
    disk = folder / "large.img"
    with disk.open("xb") as f:
        f.truncate(SECTORS * 512)
    command(args.output / "partition.log", "sfdisk", "--no-reread", "--no-tell-kernel",
            disk, data=f"label: gpt\nstart={START}, size={SECTORS-START-33}, type=EBD0A0A2-B9E5-4433-87C0-68B6B72699C7\n".encode())
    with StorageSetup(args, folder, disk) as guest:
        guest.check("fdisk format sda1 " + args.format, b"VOLUME PLAN", "preview")
        guest.check("fdisk format sda1 " + args.format + " --apply", b"VOLUME OK", "format")
        guest.check("fdisk mount sda1 --apply", b"VOLUME OK", "mount")
        guest.enter("echo storagecheck > /Volumes/sda1/probe")
        # Closing a CoreFS writer can flush metadata for a large volume.
        # Do not inject the next command while that shell operation runs.
        time.sleep(12)
        guest.check("fdisk unmount sda1 --apply", b"VOLUME OK", "unmount")
        guest.check("fdisk mount sda1 --apply", b"VOLUME OK", "remount")
        guest.enter("cat /Volumes/sda1/probe")
        guest.wait(rb"storagecheck\r?\n", 30)
        guest.check("fdisk unmount sda1 --apply", b"VOLUME OK", "final-unmount")
    command(args.output / "sfdisk-verify.log", "sfdisk", "--verify", disk)
    table = json.loads(subprocess.check_output(["sfdisk", "--json", disk]))["partitiontable"]
    part, = table["partitions"]
    assert part["start"] == START and part["size"] == SECTORS-START-33
    print("PASS: large volume format, mount, persisted file, and unmount", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--firmware", type=Path, default=Path("/usr/share/OVMF"))
    parser.add_argument("--format", choices=["exfat", "corefs"], default="corefs")
    args = parser.parse_args()
    args.iso = args.iso.resolve(strict=True)
    args.output = args.output.resolve()
    args.firmware = args.firmware.resolve(strict=True)
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        exercise(args, Path(tmp))
