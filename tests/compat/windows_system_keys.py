#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Press the keys for windows_system_keys.c and windows_menu_keys.c in a private guest.

Usage: windows_system_keys.py OUTPUT_DIR PROBE.exe... (needs a prepared common base)
"""
import argparse
from pathlib import Path
import re
import time

from common_base import ROOT, overlay
from linux_gui import boot
from run import check

KEYS = ("f10", "alt", "alt-x", "ctrl-b", "a", "q")


def press(guest, program):
    """The exit code of the program at this path of the guest"""
    guest.enter("wxe run --status " + program)
    log = guest.wait(rb"(?:SYSKEYS|MENUKEY) ready", 60)
    keys = KEYS
    if b"MENUKEY ready" in log:
        keys = ("f10", "alt", "alt-x") * 2 + ("alt_r-q", "f10", "f10", "alt-x", "ret", "r", "q")
    time.sleep(2)  # The desktop still has to show and focus the window
    for key in keys:
        guest.send(f"sendkey {key} 100")
        time.sleep(.6)
    log = guest.wait(rb"wxe run: process \d+ exited with \d+\s", 90)
    return int(re.findall(rb"wxe run: process \d+ exited with (\d+)", log)[-1])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("output", type=Path)
    parser.add_argument("probes", type=Path, nargs="+")
    args = parser.parse_args()
    args.output.mkdir(parents=True)
    disk = args.output / "test.qcow2"
    overlay((ROOT / "current").resolve(strict=True), disk,
            [(p.resolve(strict=True), "/System/bin/" + p.name) for p in args.probes])
    options = argparse.Namespace(output=args.output, persistent_overlay=True, host_gpu=None,
                                 qemu="qemu-system-x86_64", ovmf="/usr/share/ovmf/OVMF.fd")
    try:
        with boot(options, disk, fresh=True, cpus=4) as guest:
            guest.command("wxe setup", timeout=120)
            for probe in args.probes:
                code = press(guest, "/System/bin/" + probe.name)
                print(probe.name, "exit", code, flush=True)
                check(code == 0, f"{probe.name}: see {guest.log}")
    finally:
        disk.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
