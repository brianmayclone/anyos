#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Restart and switch off a guest from a shell script.

The script writes a mark before the command and another one after it. The
guest has to end by itself, and only the first mark may be on its disk.
"""
from pathlib import Path
import subprocess

from common_base import ROOT, overlay
from guest_files import read
from linux_gui import boot, parser
from run import check


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--sh", type=Path, help="a shell to test instead of the one of the image")
    cli.add_argument("--reboot", type=Path, help="the same for the reboot program")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    args.persistent_overlay = True
    for name, command, text in [("restart", "reboot", b"reboot"), ("off", "shutdown", b"shutdown"),
                                ("program", "/System/bin/reboot", b"reboot")]:
        script = args.output / name
        script.write_text(f"echo before > /mark\n{command}\necho after > /mark\n")
        files = [(script, "/end")]
        files += [(path.resolve(strict=True), f"/System/bin/{target}")
                  for path, target in ((args.sh, "sh"), (args.reboot, "reboot")) if path]
        disk = args.output / f"{name}.qcow2"
        overlay(args.base.resolve(strict=True), disk, files)
        with boot(args, disk, fresh=True, online=False) as guest:
            guest.enter("sh /end")
            guest.wait(b"kernel: " + text + b" requested", 90)
            try:
                guest.process.wait(90)
            except subprocess.TimeoutExpired:
                check(False, f"{command}: the guest is still on")
        mark = read(disk, ["/mark"])["/mark"].split()
        check(mark == [b"before"], f"{command}: {mark}")
        disk.unlink()
        print("PASS", command, flush=True)


if __name__ == "__main__":
    main()
