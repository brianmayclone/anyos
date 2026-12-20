#!/usr/bin/env python3
"""Measure LXE child notification and pipe EOF without a vendor application."""
import argparse
from pathlib import Path
import subprocess
import tempfile

from common_base import ROOT, overlay
from linux_gui import boot
from run import check


def run(args):
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        probe = Path(work) / "shellwake"
        source = Path(__file__).with_name("linux_shell_wakeup.c")
        subprocess.run(["cc", "-Wall", "-Wextra", "-Werror", "-static", "-O2",
                        source, "-o", probe], check=True)
        disk = Path(work) / "guest.qcow2"
        overlay(ROOT / "current", disk, [(probe, "/System/var/lxe/rootfs/opt/shellwake")])
        with boot(args, disk, fresh=True) as guest:
            for _ in range(3):
                result = guest.command("lxe run /opt/shellwake", timeout=30)
                for mode in (b"signalfd", b"handler"):
                    marker = b"SHELL_WAKE_OK " + mode
                    check(marker in result, "missing child notification")
                    print(next(line for line in result.splitlines() if marker in line).decode(errors="replace"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    parser.add_argument("--output", type=Path, required=True)
    run(parser.parse_args())
