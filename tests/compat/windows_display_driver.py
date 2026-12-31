#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Run the gdi32 graphics driver probe in both widths, with no driver installed (#3105).

Takes the UEFI image of a build and leaves it unchanged. Needs FATtools, see overlay_files.py.
"""
import argparse
from pathlib import Path
import re
import subprocess
import tempfile

from linux_gui import boot
from overlay_files import inject
from run import check


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--disk", type=Path, required=True)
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
        return command + ["-name", "anyOS-DirectX"]
    args.adjust_qemu = adjust

    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        work = Path(tmp)
        names = {bits: f"display{bits}.exe" for bits in (64, 32)}
        subprocess.run(["bash", Path(__file__).with_name("build-pe-display-driver.sh"),
                        work / names[64], work / names[32]], check=True)
        guest_disk = work / "guest.qcow2"
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", disk, guest_disk], check=True)
        inject(disk, guest_disk, [(work / name, "/System/bin/" + name) for name in names.values()])
        with boot(args, guest_disk, fresh=True) as guest:
            guest.command("wxe setup", expected_status=0)
            results = {bits: guest.command(f"wxe run /system/bin/{name}") for bits, name in names.items()}
    for bits, output in results.items():
        (args.output / f"{names[bits]}.log").write_bytes(output)
        codes = re.findall(rb"wxe run: process \d+ exited with (\d+)\b", output)
        check(codes == [b"0"], f"PE{bits}: expected exit 0, got {codes}. The code is the number of the failed check")
        print(f"PASS PE{bits}")


if __name__ == "__main__":
    main()
