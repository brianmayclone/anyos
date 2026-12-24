#!/usr/bin/env python3
"""Inject keyboard and pointer input for windows_dinput32.c in a private guest.

Usage: windows_dinput32.py PROBE.exe OUTPUT_DIR (needs a prepared common base)
"""
import argparse
from pathlib import Path
import tempfile
import time

from common_base import ROOT, overlay
from linux_gui import boot
from qmp_mouse import pointer
from run import check


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("probe", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--wxe", type=Path, help="replace /System/bin/wxe")
    args = parser.parse_args()
    args.output.mkdir(parents=True)
    disk = args.output / "test.qcow2"
    files = [(args.probe.resolve(strict=True), "/System/var/wxe/drive_c/dinput.exe")]
    if args.wxe:
        files.append((args.wxe.resolve(strict=True), "/System/bin/wxe"))
    overlay((ROOT / "current").resolve(strict=True), disk,
            files)
    options = argparse.Namespace(output=args.output, persistent_overlay=True, host_gpu=None,
                                 qemu="qemu-system-x86_64", ovmf="/usr/share/ovmf/OVMF.fd")
    try:
        with tempfile.TemporaryDirectory() as work:
            qmp = work + "/qmp"
            with boot(options, disk, fresh=True, cpus=4, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
                guest.delay = .065
                guest.command("wxe setup", timeout=120)
                guest.enter("wxe run c:/dinput.exe")
                guest.wait(rb"READY keys", 40)
                mouse((400, 300))
                guest.send("sendkey a-up 700")
                guest.wait(rb"READY mouse", 20)
                mouse((420, 310), (440, 325), "right-down", "right-up", "wheel-up")
                guest.wait(rb"READY exclusive", 20)
                guest.send("mouse_set 2")  # the relative PS/2 mouse
                # The guest skips PS/2 packets that directly follow absolute ones.
                time.sleep(3)
                for _ in range(40):
                    guest.send("mouse_move -100 0")
                    time.sleep(.01)
                log = guest.wait(rb"process \d+ exited with \d+", 20)
                guest.screenshot("end")
                check(log.endswith(b" exited with 0"), log[-60:].decode(errors="replace"))
    finally:
        disk.unlink(missing_ok=True)
    print("windows_dinput32: ok")


if __name__ == "__main__":
    main()
