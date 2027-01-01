#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Start an installer that Install Preparation gave a graphics driver (Linux/KVM, OVMF).

    python3 tests/compat/prepared_graphics.py --iso PREPARED.iso --output DIR [--ovmf CODE --ovmf-vars VARS]

`anyos-prep graphics CACHE 1af4:1050:1af4:1100 COPY.iso` prepares the file: it gets the driver
that Microsoft offers for the card of QEMU. The VM starts it from a USB stick without
a network, and nobody types a command before the desktop has to be on that driver.
The live system is needed for that, so the file must be newer than 0.7.10701.

With --base the files go from the prepared file to the disk of an installed system, as
the installer copies them, and that system starts for the first time. This needs no
live system. Anything before a10622aaef does not start a graphics driver by itself: give
such a base a --kernel. A virtual card proves nothing about a real one.
"""
import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "drivers/nt"))
from common_base import DISK, overlay as with_files
from live_boot import Machine, overlay, usb
import linux_gui
from overlay_files import inject_esp_kernel
from run import check
from setup_handover import programs

ON = rb"NT display: the desktop is on this card"
FAILED = rb"NT display: the desktop is back on"
PROGRAMS = {"driverctl": "/System/bin/driverctl", "svc": "/System/bin/svc", "notifyd": "/System/notifyd",
            "wxe": "/System/bin/wxe", "compositor": "/System/compositor/compositor"}
STORE = "/System/Drivers/nt/1af4-1050"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--iso", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    parser.add_argument("--ovmf-vars", default="/usr/share/OVMF/OVMF_VARS_4M.fd")
    parser.add_argument("--base", type=Path, help="published image of anyOS in place of the stick")
    parser.add_argument("--kernel", type=Path, help="with --base: this kernel, and the programs of this folder")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    return installed(args) if args.base else live(args)


def copied(iso, work):
    """[(file, place)] of the package as an installed system has it. An ISO has no lower case."""
    subprocess.run(["xorriso", "-osirrox", "on", "-indev", str(iso), "-extract",
                    STORE.upper(), str(work / "package")], check=True, capture_output=True)
    files = sorted(p for p in (work / "package").iterdir())
    check(len(files) > 3, f"no driver in {iso}")
    return [(p, f"{STORE}/{p.name.split(';')[0].lower()}") for p in files]


def driven(guest, log, shot, turn):
    """The desktop is on the driver by itself and stays there."""
    deadline = time.monotonic() + 90
    while not re.search(ON, log.read_bytes()):
        check(time.monotonic() < deadline, f"{turn} start: the driver did not get the desktop")
        time.sleep(.5)
    guest.command(f"ls {STORE}", expected_status=0)
    # It counts as good after 30 seconds of work.
    time.sleep(35)
    record = guest.command("cat /System/Drivers/nt.cards/00-08-0", expected_status=0)
    check(b" works" in record, f"{turn} start: not noted as good: {record!r}")
    check(not re.search(FAILED, log.read_bytes()), f"{turn} start: the driver lost the desktop")
    shot()
    guest.command("sync")
    print(f"PASS {turn} start: the desktop is on the driver of the package", flush=True)


def installed(args):
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        disk = args.output / "vm.qcow2"
        disk.unlink(missing_ok=True)
        work, files = Path(work), copied(args.iso, Path(work))
        if args.kernel:
            built = programs(work, args.base / "buildsystem/anyelf", PROGRAMS)
            flat = work / "kernel.bin"
            subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
            files += [(flat, "/System/kernel.bin"), *((built[name], place) for name, place in PROGRAMS.items())]
        with_files(args.base, disk, files)
        if args.kernel:
            inject_esp_kernel(args.base / DISK, disk, flat)
    # Without a size of its screen the VM gets another card.
    os.environ["GUEST_SCREEN"] = "1024x768"
    boot = argparse.Namespace(output=args.output, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                              persistent_overlay=True,
                              adjust_qemu=lambda c: [w + ",addr=8" if w.startswith("virtio-vga") else w for w in c]
                              + ["-machine", "q35"])
    real = boot.adjust_qemu

    def with_card(command):
        check(any(w.startswith("virtio-vga") for w in command), "the VM has no card for this driver")
        return real(command)

    boot.adjust_qemu = with_card
    log = args.output / "verify.log"
    try:
        with linux_gui.boot(boot, disk, fresh=True, cpus=2) as guest:
            driven(guest, log, lambda: guest.screenshot("driver"), "first")
    finally:
        disk.unlink(missing_ok=True)


def live(args):
    image = args.output / "stick.qcow2"
    image.unlink(missing_ok=True)
    overlay(args.iso, "raw", image, "12G")
    start = subprocess.Popen

    def with_card(command, **more):
        at = command.index("-vga")
        return start(command[:at] + ["-vga", "none", "-device", "virtio-vga,addr=8"] + command[at + 2:], **more)

    try:
        for turn in ("first", "second"):
            subprocess.Popen = with_card
            try:
                machine = Machine(args, args.output, turn, usb(image), memory=4096)
            finally:
                subprocess.Popen = start
            with machine as vm:
                vm.start(2, "saved")
                driven(vm.guest, vm.log, lambda: vm.shot("driver"), turn)
                vm.finish()
    finally:
        image.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
