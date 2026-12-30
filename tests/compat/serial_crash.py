#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Lines of the serial log stay whole when a program crashes for the first time.

The host reads the port slowly, so many lines still wait inside the kernel when
faults64.exe ends with its deliberate crash. Two that empty the queue at once mix
up the letters. Every round is a fresh start, as only the first crash can show it.

serial_crash.py --base COMMON_BASE --kernel KERNEL.bin --rounds 8 --output NEW_FOLDER
"""
import re
import subprocess
import threading
import time
from pathlib import Path

import serial_log
from common_base import DISK, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel

slow = threading.Event()
WHOLE = {b"lxe exit": rb"lxe exit: tid=\d+ parent=\d+ code=\d+ waiter=\d+ children_killed=\d+\r?$",
         b"wxe exception": rb"wxe exception: T\d+ 0x[0-9a-f]+ in [\w. ]+ at 0x[0-9a-f]+, access \d of 0x[0-9a-f]+\r?$"}


def pace():
    """About 60 KiB in a second."""
    if not slow.is_set():
        return 4096
    time.sleep(.004)
    return 256


def torn(output, code):
    """What cannot be read. A mixed line has lost its name, so stray brackets count too."""
    found = [] if b"faults passed" in output else ["faults passed"]
    # The wait ends in the middle of the last line. Reports of slow windows are
    # full of brackets by themselves.
    lines = [line for line in output.split(b"\n")[:-1] if not re.match(rb"\[\d+\] \[desktop\]", line)]
    for name, whole in WHOLE.items():
        found += [line.decode(errors="replace") for line in lines if name in line and not re.search(whole, line)]
    if not re.search(rb"wxe run: process \d+ exited with %d\r?\n" % code, output):
        found.append(f"exited with {code}")
    # Two times in one line are two lines.
    found += [line.decode(errors="replace") for line in lines if re.search(rb"\[[^\]]*\[|\][^\]]*\][^\]]*\]", line)]
    return found


cli = parser()
cli.add_argument("--base", type=Path, required=True)
cli.add_argument("--rounds", type=int, default=8)
cli.add_argument("--code", type=int, default=0xC0000005, help="139 for kernels before #47")
args = cli.parse_args()
base, root, kernel = args.base.resolve(strict=True), args.output.resolve(), args.kernel.resolve(strict=True)
programs = root / "programs"
programs.mkdir(parents=True)
subprocess.run(["bash", Path(__file__).with_name("build-pe-faults.sh"), programs], check=True)
serial_log.PIPE_BYTES, serial_log.pace = 4096, pace
bad = 0
for number in range(args.rounds):
    args.output = root / str(number)
    args.output.mkdir()
    disk = args.output / "disk.qcow2"
    overlay(base, disk, [(programs / "faults64.exe", "/System/bin/faults64.exe"), (kernel, "/System/kernel.bin")])
    inject_esp_kernel(base / DISK, disk, kernel)
    with boot(args, disk, fresh=True) as guest:
        guest.text("wxe run /system/bin/faults64.exe")
        slow.set()
        try:
            guest.key("ret")
            output = guest.wait(guest.done.replace(b"code=0 ", rb"code=\d+ "), 90)
        finally:
            slow.clear()
    disk.unlink()
    found = torn(output, args.code)
    bad += bool(found)
    print(f"round {number}: {'FAIL' if found else 'PASS'}", *found[:4], sep="\n  " if found else " ", flush=True)
print(f"{bad} of {args.rounds} starts with mixed up lines")
raise SystemExit(bool(bad))
