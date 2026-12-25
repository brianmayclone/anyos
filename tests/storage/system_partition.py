#!/usr/bin/env python3
"""Checks which partition the kernel takes as system on MBR drives.

system_partition.py KERNEL_IMAGE WORK_FOLDER

KERNEL_IMAGE is a BIOS image with one exFAT partition, such as build/kernel.img
of a kernel project of anyOS Studio. Earlier versions could add a second
partition in a format that is gone (type 0xCF). It must never become the
system, whatever its size. With two exFAT partitions the second is the system.
"""
import argparse
from pathlib import Path
import re
import shutil
import struct
import subprocess
import time

MIB = 2048


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("image", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--seconds", type=int, default=60)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    args = parser.parse_args()
    args.work.mkdir(parents=True, exist_ok=True)
    data = args.image.read_bytes()
    assert data[510:512] == b"\x55\xaa" and data[450] == 7, "no exFAT partition in slot 0"
    assert data[462:510] == bytes(48), "more than one partition"
    first, size = struct.unpack_from("<II", data, 454)
    start = (len(data) // 512 + MIB - 1) // MIB * MIB
    volume = data[first * 512:(first + size) * 512]
    for name, kind, sectors, content, system in [
        ("smaller unknown partition", 0xCF, 8 * MIB, b"\x5a" * 65536, 1),
        ("larger unknown partition", 0xCF, 512 * MIB, b"\x5a" * 65536, 1),
        ("unknown content as type 7", 7, 512 * MIB, b"\x5a" * 65536, 1),
        ("second exFAT partition", 7, size, volume, 2),
    ]:
        disk, log = args.work / "disk.img", args.work / (name.replace(" ", "-") + ".log")
        shutil.copyfile(args.image, disk)
        with disk.open("r+b") as file:
            file.seek(462)
            file.write(struct.pack("<B3sB3sII", 0, b"\xfe\xff\xff", kind, b"\xfe\xff\xff", start, sectors))
            file.seek(start * 512)
            file.write(content)
            file.truncate((start + sectors) * 512)
        log.unlink(missing_ok=True)
        guest = subprocess.Popen([
            args.qemu, "-accel", "kvm", "-cpu", "host", "-m", "512", "-smp", "2", "-display", "none",
            "-device", "ahci,id=ahci", "-drive", f"id=disk,if=none,format=raw,cache=unsafe,file={disk}",
            "-device", "ide-hd,drive=disk,bus=ahci.0", "-serial", f"file:{log}", "-no-reboot"])
        try:
            end = time.monotonic() + args.seconds
            while True:
                text = log.read_text(errors="replace") if log.exists() else ""
                mounted = re.search(r"Mounted (\S+) at '/' \(LBA (\d+)|No FS driver matched.*", text)
                if mounted:
                    break
                assert guest.poll() is None, f"{name}: the machine stopped, see {log}"
                assert time.monotonic() < end, f"{name}: no system after {args.seconds} s, see {log}"
                time.sleep(.2)
        finally:
            guest.kill()
            guest.wait()
            disk.unlink()
        expected = first if system == 1 else start
        assert mounted.group(1) == "exFAT" and int(mounted.group(2)) == expected, f"{name}: {mounted.group(0)}"
        chosen = re.search(r"Root partition: sda(\d)", text)
        assert chosen and int(chosen.group(1)) == system, f"{name}: {chosen}"
        print(f"{name}: system on partition {system}", flush=True)


if __name__ == "__main__":
    main()
