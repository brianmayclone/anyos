#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Start an installer that Install Preparation gave a graphics driver (Linux/KVM, OVMF).

    python3 tests/compat/prepared_graphics.py --iso PREPARED.iso --output DIR [--ovmf CODE --ovmf-vars VARS]

`anyos-prep graphics CACHE 1af4:1050:1af4:1100 COPY.iso` prepares the file: it gets the driver
that Microsoft offers for the card of QEMU. The VM starts it from a USB stick without
a network, and nobody types a command before the desktop has to be on that driver.
A virtual card proves nothing about a real one.
"""
import argparse
from pathlib import Path
import re
import subprocess
import time

from live_boot import Machine, overlay, usb
from run import check

ON = rb"NT display: the desktop is on this card"
FAILED = rb"NT display: the desktop is back on"
STORE = "/System/Drivers/nt/1af4-1050"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--iso", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    parser.add_argument("--ovmf-vars", default="/usr/share/OVMF/OVMF_VARS_4M.fd")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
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
                guest = vm.guest
                deadline = time.monotonic() + 90
                while not re.search(ON, vm.log.read_bytes()):
                    check(time.monotonic() < deadline, f"{turn} start: the driver did not get the desktop")
                    time.sleep(.5)
                guest.command(f"ls {STORE}", expected_status=0)
                # It counts as good after 30 seconds of work.
                time.sleep(35)
                record = guest.command("cat /System/Drivers/nt.cards/00-08-0", expected_status=0)
                check(b" works" in record, f"{turn} start: not noted as good: {record!r}")
                check(not re.search(FAILED, vm.log.read_bytes()), f"{turn} start: the driver lost the desktop")
                vm.shot("driver")
                guest.command("sync")
                vm.finish()
            print(f"PASS {turn} start: the desktop is on the driver from the stick", flush=True)
    finally:
        image.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
