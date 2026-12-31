#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""The app menu tells two programs with the same name apart (#3028). The
picture shows the search for them. --dock names a newly built Dock."""
import argparse
from pathlib import Path
import tempfile
import time

from common_base import ROOT, overlay
from linux_gui import boot
from qmp_mouse import pointer

PROGRAMS = {"lxe_desktop=twin": "TwinA", "axe_package=org.example.twin": "TwinB"}


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--output", required=True, type=Path)
    cli.add_argument("--dock", type=Path)
    cli.add_argument("--qemu", default="qemu-system-x86_64")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        files = [(args.dock.resolve(strict=True), "/System/compositor/dock")] if args.dock else []
        for mark, folder in PROGRAMS.items():
            info = Path(work) / folder
            info.write_text(f"id=org.example.{folder}\nname=Twin\nexec=Launch\nversion=1.0\n{mark}\n")
            files.append((info, f"/Applications/{folder}.app/Info.conf"))
        disk = Path(work) / "names.qcow2"
        overlay((ROOT / "current").resolve(strict=True), disk, files)
        qmp = str(Path(work) / "qmp")
        with boot(args, disk, fresh=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
            mouse((332, 724), "left-down", "left-up")
            time.sleep(4)
            guest.text("twin")
            time.sleep(2)
            guest.screenshot("search")


if __name__ == "__main__":
    main()
