#!/usr/bin/env python3
"""Check the UTF-8 limit across fresh macOS AppKit clients of the anyOS clipboard.

Build tests/mxe/clipboard.m with system/mxe/libraries.py --test and pass the
resulting clipboard executable via --probe.
"""
import os
from pathlib import Path

from common_base import ROOT, overlay
from linux_gui import boot, check, parser


def main():
    cli = parser()
    cli.description = __doc__
    cli.set_defaults(build=ROOT / "current")
    cli.add_argument("--probe", type=Path, required=True)
    cli.add_argument("--replace", nargs=2, action="append", default=[], metavar=("HOST", "GUEST"))
    args = cli.parse_args()
    if args.image or args.kernel:
        cli.error("requires a fresh overlay on the common LXE base")
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/AppKit clipboard")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.output / "test.qcow2"
    program = "/Users/Shared/mxe/clipboard"
    overlay(args.build, disk, [
        (args.probe.resolve(strict=True), program),
        *((Path(host).resolve(strict=True), dest) for host, dest in args.replace),
    ])
    with boot(args, disk, fresh=True, online=False) as guest:
        for mode, marker in [
            ("write", b"offered bytes=1048576"),
            ("read", b"read bytes=1048576 match=1"),
            ("oversize", b"offered bytes=1048577"),
            ("read", b"read bytes=1048576 match=1"),
        ]:
            log = guest.command(f"mxe run {program} {mode}", timeout=60)
            check(b"MXE clipboard " + marker in log, f"clipboard {mode} failed, see {guest.log}")
            print(marker.decode(), flush=True)


if __name__ == "__main__":
    main()
