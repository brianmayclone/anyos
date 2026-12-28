#!/usr/bin/env python3
"""Start anyOS without UEFI from a drive that is not the first one.

The firmware starts the second SATA drive and calls it the first. The kernel
counts by port and has to find its system on that drive all the same. The
drive in front of it holds a partition of another system.
"""
import argparse
from pathlib import Path
import struct
import sys
import tempfile
import time

from module_boot import ROOT
import vm_preview
from vm_process import vm_process

CLEAN = "rootfs /tmp is clean"
BAD = ("KERNEL PANIC", "Failed to reset rootfs", "No FS driver matched")


def foreign(path, code):
    """A drive with one partition where anyOS has its own."""
    sector = bytearray(512)
    sector[:len(code)] = code
    sector[446:462] = struct.pack("<B3sB3sII", 0x80, b"\xfe\xff\xff", 0x83, b"\xfe\xff\xff", 8192, 1000000)
    sector[510:] = b"\x55\xaa"
    with path.open("wb") as disk:
        disk.write(sector)
        disk.truncate(1 << 30)


def start(image, front, log):
    log.write_bytes(b"")
    order = [("front", front), ("os", image)] if front else [("os", image)]
    command = ["qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "2", "-m", "2048", "-machine", "q35",
               "-display", "none", "-vga", "std", "-nic", "none", "-no-reboot", "-serial", f"file:{log.resolve()}"]
    for port, (name, path) in enumerate(order):
        command += ["-drive", f"if=none,id={name},format=raw,file={path},snapshot=on", "-device",
                    f"ide-hd,drive={name},bus=ide.{port}" + (",bootindex=1" if name == "os" else "")]
    attach = vm_preview.standalone_monitor(command)
    begin = time.monotonic()
    with vm_process(command) as vm:
        attach(vm, log)
        while time.monotonic() - begin < 90 and vm.poll() is None:
            text = log.read_text(errors="replace")
            for bad in BAD:
                if bad in text:
                    return "found " + bad
            if CLEAN in text:
                return ""
            time.sleep(.1)
    return "missing " + CLEAN


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("image", type=Path, help="the BIOS image")
    parser.add_argument("--logs", type=Path, required=True)
    args = parser.parse_args()
    args.logs.mkdir(parents=True, exist_ok=True)
    failed = False
    with tempfile.TemporaryDirectory(prefix="anyos-bios-") as work:
        other = Path(work) / "other.img"
        foreign(other, b"\xfa")
        for name, front in (("first", None), ("second", other)):
            wrong = start(args.image, front, args.logs / f"{name}.log")
            failed |= bool(wrong)
            print(f"{name} drive: {'FAIL, ' + wrong if wrong else 'PASS'}", flush=True)
    sys.exit(failed)


if __name__ == "__main__":
    main()
