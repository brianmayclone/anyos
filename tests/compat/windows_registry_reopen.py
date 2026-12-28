#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Run the deleted-key tests with prebuilt registry probes on a fresh offline guest."""
import argparse
from pathlib import Path
import re

from common_base import ROOT, overlay
from linux_gui import boot
from run import check

DRIVE = "/System/var/wxe/drive_c"
WIDTHS = (64, 32)


def cases():
    for parent in WIDTHS:
        yield f"store{parent}.exe", "reopen", None
    for mode in ("@=", "@@", "@"):
        for parent in WIDTHS:
            for child in WIDTHS:
                name = f"rs{child}.exe"
                yield f"rs{parent}.exe", f"{mode}c:/{name}", name


def verify(output, parent, argument, child):
    # A mistyped argument can run a different test in the same executable.
    starts = re.findall(rb"wxe spawn: '[^']*/([^'/]+)' -> T(\d+) \((pe32\+?),", output)
    expected = [parent, child] if child else [parent]
    check([(name.decode(), kind) for name, _, kind in starts] ==
          [(name, b"pe32+" if "64" in name else b"pe32") for name in expected],
          f"unexpected PE launches {starts}")
    pid = starts[0][1]
    if child:
        pattern = rb"lxe exit: tid=" + starts[1][1] + rb" parent=" + pid + rb" code=(\d+) "
        check(re.findall(pattern, output) == [b"0"], "missing successful child exit")
    exits = re.findall(rb"wxe run: process (\d+) exited with (\d+)\s", output)
    check(len(exits) == 1 and exits[0][0] == pid, f"unexpected parent exit {exits}")
    code = int(exits[0][1])
    if child:
        mode = {"@": "c", "@@": "v", "@=": "b"}[argument.split("c:/")[0]]
        marker = f"cursor {mode}"
    else:
        marker = f"reopen bits {64 if '64' in parent else 32:06d}"
    markers = re.findall(rb"^registry (cursor .|reopen bits [0-9]+)\r?$", output, re.MULTILINE)
    check(markers == [marker.encode()], f"expected {marker}, got {markers}, exit {code}")
    return code


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--probes", required=True, type=Path)
    cli.add_argument("--output", required=True, type=Path)
    cli.add_argument("--qemu", default="qemu-system-x86_64")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    disk = args.output / "registry.qcow2"
    names = sorted({parent for parent, _, _ in cases()})
    files = [((args.probes / name).resolve(strict=True), f"{DRIVE}/{name}") for name in names]
    overlay(args.base.resolve(strict=True), disk, files)
    failures = {}
    with boot(args, disk, fresh=True, online=False, standard_user=True) as guest:
        guest.offset = 0
        guest.wait(rb"wxe: offline runtime ready", 120)
        guest.open_terminal()
        for parent, argument, child in cases():
            guest.offset = guest.log.stat().st_size
            command = f"wxe run {DRIVE}/{parent} {argument}"
            code = verify(guest.command(command, 120), parent, argument, child)
            print(parent, argument, "exit", code, flush=True)
            if code:
                failures[parent, argument] = code
    check(not failures, f"deleted key checks failed {failures}")
    print("PASS registry key replacement")


if __name__ == "__main__":
    main()
