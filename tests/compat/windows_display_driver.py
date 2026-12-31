#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Run the gdi32 graphics driver probe in both widths (#3105).

Without --driver no driver is installed. With viogpudo.sys of virtio-win it runs
for a second, virtual card, and the probe asks it.

Takes the UEFI image of a build and leaves it unchanged. Needs FATtools, see overlay_files.py.
"""
import argparse
import hashlib
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from linux_gui import boot
from overlay_files import inject
from run import check

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "drivers/nt"))
import display


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--disk", type=Path, required=True)
    parser.add_argument("--driver", type=Path, help="viogpudo.sys")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--show", action="store_true", help="open a window for the guest")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    disk = args.disk.resolve(strict=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)

    def adjust(command):
        if args.show:
            command[command.index("-display") + 1] = "gtk"
        return command + ["-name", "anyOS-DirectX"] + (display.CARD if args.driver else [])
    args.adjust_qemu = adjust

    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        work = Path(tmp)
        names = {bits: f"display{bits}.exe" for bits in (64, 32)}
        subprocess.run(["bash", Path(__file__).with_name("build-pe-display-driver.sh"),
                        work / names[64], work / names[32]], check=True)
        guest_disk = work / "guest.qcow2"
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", disk, guest_disk], check=True)
        files = [(work / name, "/System/bin/" + name) for name in names.values()]
        if args.driver:
            files += display.package(work, args.driver, hashlib.sha256(args.driver.read_bytes()).hexdigest())
        inject(disk, guest_disk, files)
        with boot(args, guest_disk, fresh=True) as guest:
            if args.driver:
                guest.offset = 0
                guest.wait(display.STARTED, 30)
            guest.command("wxe setup", expected_status=0)
            results = {bits: guest.command(f"wxe run /system/bin/{name}") for bits, name in names.items()}
    wanted = b"77" if args.driver else b"0"
    for bits, output in results.items():
        (args.output / f"{names[bits]}.log").write_bytes(output)
        codes = re.findall(rb"wxe run: process \d+ exited with (\d+)\b", output)
        check(codes == [wanted], f"PE{bits}: expected exit {wanted.decode()}, got {codes}. The code is the number of the failed check")
        print(f"PASS PE{bits}")


if __name__ == "__main__":
    main()
