#!/usr/bin/env python3
"""Check a sound, a damaged and the mounted system volume with fsck.exfat in a guest."""
import argparse
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options

MIB = 1024 * 1024


def shared_cluster(volume):
    """Let two files of a new volume use the same cluster."""
    data = bytearray(volume.read_bytes())
    fat, _, heap, _, root = struct.unpack_from("<5I", data, 80)
    size = 512 << data[109]
    at = heap * 512 + (root - 2) * size
    bitmap = None
    while data[at]:
        if data[at] == 0x81:
            bitmap = heap * 512 + (struct.unpack_from("<I", data, at + 20)[0] - 2) * size
        at += 32
    cluster = root + 100
    data[bitmap + (cluster - 2) // 8] |= 1 << (cluster - 2) % 8
    struct.pack_into("<I", data, fat * 512 + cluster * 4, 0xffffffff)
    for name in ("one", "two"):
        entry = bytearray(96)
        entry[0], entry[1], entry[4] = 0x85, 2, 0x20
        entry[32], entry[33], entry[35] = 0xc0, 1, len(name)
        struct.pack_into("<Q", entry, 40, 100)
        struct.pack_into("<IQ", entry, 52, cluster, 100)
        entry[64] = 0xc1
        entry[66:66 + 2 * len(name)] = name.encode("utf-16le")
        total = 0
        for i, byte in enumerate(entry):
            if i not in (2, 3):
                total = ((total >> 1 | total << 15) + byte) & 0xffff
        struct.pack_into("<H", entry, 2, total)
        data[at:at + 96] = entry
        at += 96
    volume.write_bytes(data)


def exercise(args, folder):
    disk = folder / "secondary.img"
    with disk.open("xb") as f:
        f.truncate(256 * MIB)
    subprocess.run(["sfdisk", "--no-reread", "--no-tell-kernel", "--quiet", disk], check=True, text=True,
                   input="label: dos\n2048,204800,7\n206848,204800,7\n")
    for index, start in enumerate((1, 101)):
        part = folder / f"part{index}.img"
        with part.open("xb") as f:
            f.truncate(100 * MIB)
        subprocess.run(["mkfs.exfat", "-c", "4096", part], check=True, stdout=subprocess.DEVNULL)
        if index:
            shared_cluster(part)
        with disk.open("r+b") as f:
            f.seek(start * MIB)
            f.write(part.read_bytes())

    drive = f"if=none,id=data,format=raw,file={disk}"
    with desktop(args, extra_drives=[drive], extra_devices=["ide-hd,drive=data,bus=ahci0.1"]) as (guest, _):

        def run(command, code, *expected):
            guest.enter(command)
            # Only children of the terminal, not other programs that end.
            out = guest.wait(rb"lxe exit: tid=\d+ parent=[1-9]\d* code=\d+ ", 90)
            text = out.decode(errors="replace").replace("\r", "")
            print(f"== {command}")
            print("\n".join(re.findall(r"^(?:sd|error|warning|note|fsck|\{).*", text, re.M)), flush=True)
            assert re.search(rb"code=%d " % code, out[-24:]), out[-1500:]
            for part in expected:
                assert part in text, (part, text[-1500:])
            time.sleep(.5)
            return text

        # anyOS mounts the volumes of a data disk on its own.
        listing = run("fdisk -l", 0)
        mounts = dict(re.findall(r"^\s*(sdb\d)\b.*?(/Volumes/[^#\n]*?)\s*(?:#.*)?$", listing, re.M))
        if "sdb1" not in mounts:
            run("fdisk mount sdb1 --apply", 0)
        run(f"cp -r /System/fonts '{mounts.get('sdb1', '/Volumes/sdb1')}/fonts'", 0)
        for name in mounts.keys() | {"sdb1"}:
            run(f"fdisk unmount {name} --apply", 0)
        run("fsck.exfat sdb1", 0, "sdb1: no errors")
        run("fsck -t exfat sdb2", 4, "/two: uses a cluster that is already in use", "sdb2: 1 error")
        run("fsck.exfat --json sdb2", 4, '"clean":false', '"errors":1')
        run("fsck.exfat sdz9", 1, "no volume sdz9")
        run("fsck.exfat sda2", 0, "sda2: no errors", "is mounted at /")

    # The volume that anyOS wrote is also sound for another implementation.
    part = folder / "part0.img"
    with disk.open("rb") as f:
        f.seek(MIB)
        part.write_bytes(f.read(100 * MIB))
    subprocess.run(["fsck.exfat", "-n", part], check=True)
    print("PASS: sound, damaged and mounted volumes")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/volumes/fsck")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        exercise(args, Path(tmp))
