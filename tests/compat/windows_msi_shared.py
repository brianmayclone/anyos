#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Remove two MSI products with 32 and 64 bits that share a SYSTEM value.

Build the packages and callers with build-pe-msi-shared.sh first. A good run
leaves nothing behind, so all four orders use one offline guest. The first
bad one ends the run.
"""
from pathlib import Path
import re

from common_base import ROOT, overlay
from linux_gui import boot, parser
from run import check

ORDERS = ["shared-shared", "shared-partner", "partner-shared", "partner-partner"]


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--wxe", type=Path, help="a wxe program to test instead of the one of the image")
    cli.add_argument("--fixture", type=Path, required=True, help="output of build-pe-msi-shared.sh")
    cli.add_argument("--orders", nargs="+", choices=ORDERS, default=ORDERS, help="installed first - removed first")
    args = cli.parse_args()
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    fixture = args.fixture.resolve(strict=True)
    files = [(fixture / f"{name}.msi", f"/System/var/wxe/drive_c/{name}.msi") for name in ("shared", "partner")]
    files += [(fixture / f"{order}.exe", f"/System/bin/{order}.exe") for order in args.orders]
    if args.wxe:
        files.append((args.wxe.resolve(strict=True), "/System/bin/wxe"))
    disk = out / "run.qcow2"
    overlay(args.base.resolve(strict=True), disk, files)
    args.persistent_overlay = True
    with boot(args, disk, fresh=True, online=False) as guest:
        guest.offset = 0
        guest.wait(rb"wxe: offline runtime ready", 120)
        for order in args.orders:
            guest.enter(f"wxe run --status /System/bin/{order}.exe")
            data = guest.wait(guest.done.replace(b"code=0 ", rb"code=(\d+) "), 80)
            code = int(re.findall(rb"wxe run: process \d+ exited with (\d+)", data)[-1])
            for line in re.findall(rb"CLAIM stage=[^\r\n]*", data):
                print(" ", line.decode())
            print("installed first - removed first:", order, "exit", code, flush=True)
            check(code == 0, "110 and 111: the value was gone after the first removal, others: 256 plus the line")
    print("PASS shared MSI values,", len(args.orders), "orders")


if __name__ == "__main__":
    main()
