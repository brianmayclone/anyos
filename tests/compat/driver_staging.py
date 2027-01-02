#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Boot with a partial driver download left behind by a previous session."""

from pathlib import Path
from tempfile import TemporaryDirectory

from common_base import ROOT, overlay
from linux_gui import boot, parser

STAGING = "/System/Drivers/download"
KEEP = (
    "/System/Drivers/download-old/marker",
    "/System/Drivers/nt/ffff-fffe/marker",
    "/Users/root/.cache/drivers/marker",
)


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--init", type=Path, help="replacement /System/init for the fixed run")
    cli.add_argument("--anyui", type=Path, help="libanyui.so matching the init client")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    base = args.base.resolve(strict=True)
    (args.output / "base.json").write_bytes((base / "manifest.json").read_bytes())

    with TemporaryDirectory(dir=args.output) as work:
        disk = Path(work) / "guest.qcow2"
        files = []
        for n, path in enumerate((f"{STAGING}/package.cab", f"{STAGING}/unpacked/sub/partial.sys", *KEEP)):
            marker = Path(work) / str(n)
            marker.write_bytes(f"STAGING_CHECK_{n}\n".encode())
            files.append((marker, path))
        if args.init:
            files.append((args.init.resolve(strict=True), "/System/init"))
        if args.anyui:
            files.append((args.anyui.resolve(strict=True), "/Libraries/libanyui.so"))
        overlay(base, disk, files)
        with boot(args, disk, fresh=True, online=False, cpus=2) as guest:
            log = (args.output / "verify.log").read_bytes()
            if b"compositor: init completed (exit=0)" not in log or b"PANIC:" in log:
                raise AssertionError("startup failed before the cleanup check")
            for n, path in enumerate(KEEP, start=2):
                out = guest.command(f"cat {path}", expected_status=0)
                if f"STAGING_CHECK_{n}".encode() not in out:
                    raise AssertionError(f"changed marker in {path}")
                print("PASS preserved", path, flush=True)
            guest.command(f"ls {STAGING}", expected_status=2)
            print("PASS removed interrupted download", flush=True)


if __name__ == "__main__":
    main()
