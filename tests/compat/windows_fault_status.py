#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check the original NT status at the native WXE launcher after a processor fault."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tempfile

from common_base import ROOT, overlay
from linux_gui import boot
from run import check


def verify(bits, output):
    # The fixture handles earlier faults and writes the marker just before
    # the final unhandled access violation. A crash before it proves nothing.
    abi = {32: b"pe32", 64: b"pe32+"}[bits]
    path = f"/system/bin/faults{bits}.exe".encode()
    starts = list(re.finditer(rb"wxe spawn: '" + re.escape(path) + rb"' -> T([1-9]\d*) \("
                              + re.escape(abi) + rb",", output))
    check(len(starts) == 1, f"PE{bits}: missing or ambiguous fault fixture launch")
    marker = b"faults passed"
    check(output.count(marker) == 1 and output.index(marker) >= starts[0].end(),
          f"PE{bits}: missing or misplaced final fault marker")
    exits = list(re.finditer(rb"wxe run: process (\d+) exited with (\d+)\b", output))
    check(len(exits) == 1 and exits[0][1] == starts[0][1] and exits[0].start() > output.index(marker),
          f"PE{bits}: missing, ambiguous or unrelated launcher result")
    status = int(exits[0][2])
    check(status == 0xC0000005, f"PE{bits}: expected STATUS_ACCESS_VIOLATION (0xc0000005), got {status:#x} ({status})")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", type=Path, default=ROOT / "clean")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    base = args.base.resolve(strict=True)
    print("Guest base", json.loads((base / "manifest.json").read_text())["commit"], flush=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        work = Path(tmp)
        subprocess.run(["bash", Path(__file__).with_name("build-pe-faults.sh"), work], check=True)
        disk = work / "guest.qcow2"
        names = {bits: f"faults{bits}.exe" for bits in (32, 64)}
        overlay(base, disk, [(work / name, "/System/bin/" + name) for name in names.values()])
        with boot(args, disk, fresh=True, online=False) as guest:
            guest.command("wxe setup", expected_status=0)
            for bits, name in names.items():
                # command also compares the shell result with the launcher.
                output = guest.command(f"wxe run /system/bin/{name}")
                (args.output / f"{name}.log").write_bytes(output)
    for bits, name in names.items():
        verify(bits, (args.output / f"{name}.log").read_bytes())
        print(f"PASS PE{bits} access violation status 0xc0000005")


if __name__ == "__main__":
    main()
