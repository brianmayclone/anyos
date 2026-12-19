#!/usr/bin/env python3
"""Check WXE scheduled actions and per-user CONFD persistence on a disposable disk."""
import argparse
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

from linux_gui import boot
from run import check, stage_image


def stage(root, disk, build):
    shutil.copytree(build / "sysroot", root, symlinks=True)
    target = root / "System/bin/tasks.exe"
    check(target.resolve() == target, "unexpected link in test image")
    subprocess.run(["bash", Path(__file__).with_name("build-pe-tasks.sh"), target], check=True)
    subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader", build / "bootx64.efi",
                    "--kernel", build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                    "--output", disk, "--image-size", "2048", "--sysroot", root], check=True)


def probe(guest, phase):
    output = guest.command(f"wxe run /system/bin/tasks.exe {phase}", timeout=95)
    result = re.search(rb"wxe run: process \d+ exited with (\d+)", output)
    check(result and int(result[1]) == 0, f"task phase {phase} failed, see {guest.log}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--standard-user", action="store_true")
    args = parser.parse_args()
    args.output = args.output.resolve()
    check(not args.output.is_relative_to((args.build / "sysroot").resolve()),
          "keep the diagnostic outside the sysroot")
    args.output.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        disk = stage_image(Path(work), stage, args.build.resolve())
        scratch = disk.with_name("scratch.img")
        with scratch.open("xb") as file:
            file.truncate(64 << 20)
        with boot(args, disk, fresh=True, online=False, scratch_partition=scratch,
                  standard_user=args.standard_user) as guest:
            if args.standard_user:
                guest.open_terminal()
            guest.command("wxe setup")
            probe(guest, 1)
            time.sleep(20)  # allow a scheduler poll to change the marker
            probe(guest, 2)
            guest.command("sync")
        (args.output / "verify.log").rename(args.output / "first.log")
        with boot(args, disk, fresh=False, online=False, scratch_partition=scratch,
                  standard_user=args.standard_user) as guest:
            if args.standard_user:
                guest.open_terminal()
            probe(guest, 3)
    print("PASS WXE task registration, execution, cold restart and deletion")


if __name__ == "__main__":
    main()
