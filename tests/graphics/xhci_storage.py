#!/usr/bin/env python3
"""Exercise two independent hot-plugged USB storage devices and verify their exFAT data.

Run with an anyOS image matching --sysroot. The OS disk uses a QEMU
snapshot. Both writable USB images exist only inside a temporary directory.
"""

import argparse
import hashlib
from pathlib import Path
import struct
import subprocess
import tempfile
import time

from volumes import desktop, options, volume


def payload(path):
    """Read the single file in the root of a fresh exFAT image, offline."""
    data = path.read_bytes()
    assert data[3:11] == b"EXFAT   "
    sector = 1 << data[108]
    size = sector << data[109]

    def word(offset):
        return struct.unpack_from("<I", data, offset)[0]

    fat = word(80) * sector
    heap = word(88) * sector

    def cluster(n):
        assert 2 <= n < word(92) + 2
        offset = heap + (n - 2) * size
        return data[offset : offset + size]

    root = cluster(word(96))
    streams = [root[n : n + 32] for n in range(0, size, 32) if root[n] == 0xC0]
    assert len(streams) == 1, f"{path.name} has {len(streams)} files, expected one"
    (entry,) = streams
    current, length = struct.unpack_from("<IQ", entry, 20)
    assert 0 < length <= len(data)
    result = bytearray()
    while len(result) < length:
        result.extend(cluster(current))
        current = current + 1 if entry[1] & 2 else word(fat + current * 4)
    return result[:length]


def file_command(guest, command):
    # /Volumes is case-sensitive. The generic terminal helper handles only
    # lower-case key names and cp/umount can exit with 0 on an error.
    print(command, flush=True)
    keys = {"/": "shift-7", ".": "dot", " ": "spc", "y": "z"}
    for c in command:
        guest.key("shift-" + c.lower() if c.isupper() else keys.get(c, c))
    guest.key("ret")
    output = guest.wait(guest.done)
    assert b"cp: cannot" not in output and b"umount: failed" not in output, output[
        -600:
    ]
    time.sleep(0.65)


def mounted(guest, *expected):
    output = guest.command("mount")
    for disk in (12, 13):
        marker = f"/Volumes/disk{disk} type exfat".encode()
        assert (marker in output) == (disk in expected), output[-600:]


def run(args, work):
    drives = []
    for n in (1, 2):
        image = work / f"stick{n}.img"
        volume(image, False)
        drives.append(f"if=none,id=drive{n},format=raw,file={image}")
    with desktop(
        args, extra_drives=drives, extra_devices=[args.controller + ",id=usbctl"]
    ) as (guest, _):
        mounted(guest)
        for n in (1, 2):
            guest.send(
                f"device_add usb-storage,drive=drive{n},id=stick{n},bus=usbctl.0"
            )
            time.sleep(2)
            mounted(guest, *range(12, 12 + n))
        # The icon pack is several MiB. Copying it across the two devices
        # exercises both bulk directions, event cycles and transfer link TRBs.
        file_command(guest, "cp /System/media/ico.pak /Volumes/disk12/from.pak")
        file_command(guest, "cp /Volumes/disk12/from.pak /Volumes/disk13/to.pak")
        file_command(guest, "umount /Volumes/disk12")
        guest.send("device_del stick1")
        time.sleep(2)
        mounted(guest, 13)
        file_command(guest, "cp /Volumes/disk13/to.pak /tmp/check.pak")
        file_command(guest, "umount /Volumes/disk13")
        guest.send("device_del stick2")
        time.sleep(2)
        mounted(guest)
    expected = (args.sysroot / "System/media/ico.pak").read_bytes()
    failures = []
    for path in sorted(work.glob("stick*.img")):
        actual = payload(path)
        assert actual == expected, f"data mismatch on {path.name}"
        print(path.name, len(actual), "bytes", hashlib.sha256(actual).hexdigest())
        if subprocess.run(["fsck.exfat", "-n", path]).returncode:
            failures.append(path.name)
    if failures:
        raise RuntimeError(f"exFAT check failed on {failures}")
    print(f"PASS: {args.controller} two-device copy and independent disconnect")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/xhci-storage")
    parser.add_argument("--sysroot", type=Path, default=Path("build/sysroot"))
    parser.add_argument(
        "--controller", choices=["usb-ehci", "qemu-xhci"], default="qemu-xhci"
    )
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        run(args, Path(tmp))
