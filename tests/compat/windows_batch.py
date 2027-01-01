#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Run the complete command processor fixture on both Windows architectures."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile

from common_base import DISK, ROOT, overlay
from linux_gui import boot
from run import check


def verify(bits, output):
    """Match child exits to the actual launcher, ignoring unrelated thread exits."""
    folder, abi = {32: (b"syswow64", b"pe32"), 64: (b"system32", b"pe32+")}[bits]
    starts = list(re.finditer(
        rb"wxe spawn: '[^'\r\n]*/windows/(system32|syswow64)/cmd\.exe' -> T([1-9]\d*) \((pe32\+?),",
        output, re.I))
    check(len(starts) == 6, f"PE{bits}: expected parent and five children, got {len(starts)} starts")
    parent = starts[0]
    check((parent[1].lower(), parent[3]) == (folder, abi), f"PE{bits}: wrong command processor")
    check(b"BAD " not in output, f"PE{bits}: batch reported a failure")
    check(len({s[2] for s in starts}) == len(starts), f"PE{bits}: duplicate process ID")
    end = parent.end()
    for index, (child, status) in enumerate(zip(starts[1:], (3010, 7, 7, 0, 9)), 1):
        # The third command explicitly requests SysWOW64, even from a PE64 parent.
        expected = (b"syswow64", b"pe32") if index == 3 else (folder, abi)
        check((child[1].lower(), child[3]) == expected, f"PE{bits}: wrong image for child {index}")
        tid = child[2]
        exits = list(re.finditer(rb"lxe exit: tid=" + tid + rb" parent=(\d+) code=(\d+)\b", output))
        check(len(exits) == 1 and end <= child.start() < exits[0].start()
              and exits[0][1] == parent[2] and int(exits[0][2]) == status,
              f"PE{bits}: expected child {int(tid)} of {int(parent[2])} to exit with {status}")
        end = exits[0].end()
    marker = b"caret & sign (ok) 100%"
    check(output.count(marker) == 1 and output.index(marker) >= end, f"PE{bits}: missing final batch marker")
    end = output.index(marker) + len(marker)
    results = list(re.finditer(rb"wxe run: process (\d+) exited with (\d+)\b", output))
    check(len(results) == 1 and results[0].start() >= end and results[0].groups() == (parent[2], b"42"),
          f"PE{bits}: expected launcher exit 42 from {int(parent[2])}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", type=Path, default=ROOT / "clean")
    parser.add_argument("--kernel-elf", type=Path, required=True)
    parser.add_argument("--wxe", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    base = args.base.resolve(strict=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    # A newer PE32 CreateProcess needs the corresponding kernel's parent handles.
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        from overlay_files import inject_esp_kernel
        flat = Path(work) / "kernel.bin"
        subprocess.run([base / "buildsystem/anyelf", "pflat", args.kernel_elf, flat], check=True)
        files = [(flat, "/System/kernel.bin"), (args.wxe, "/System/bin/wxe"),
                 (Path(__file__).with_suffix(".cmd"), "/System/var/wxe/drive_c/check.cmd")]
        inputs = {dest: hashlib.sha256(src.read_bytes()).hexdigest() for src, dest in files}
        inputs["base"] = json.loads((base / "manifest.json").read_text())["commit"]
        (args.output / "inputs.json").write_text(json.dumps(inputs, indent=2) + "\n")
        disk = Path(work) / "guest.qcow2"
        overlay(base, disk, files)
        inject_esp_kernel(base / DISK, disk, flat)
        with boot(args, disk, online=False, fresh=True) as guest:
            guest.offset = 0
            guest.wait(rb"wxe: offline runtime ready", 120)
            for folder in ("syswow64", "system32"):
                output = guest.command(rf"wxe run c:/windows/{folder}/cmd.exe /c 'C:\check.cmd'", timeout=100)
                (args.output / f"{folder}.log").write_bytes(output)
    for bits, folder in ((32, "syswow64"), (64, "system32")):
        verify(bits, (args.output / f"{folder}.log").read_bytes())
        print(f"PE{bits}: children 3010 7 7 0 9, parent 42")


if __name__ == "__main__":
    main()
