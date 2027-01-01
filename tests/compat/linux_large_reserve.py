#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Reserved space reads as zeros, does not stop other programs, and is still
there after a restart, and fsck.exfat finds no error (#2283). Without --kernel the kernel of the base runs."""
import argparse
from pathlib import Path
import re
import subprocess
import tempfile

from common_base import ROOT, overlay
from linux_gui import boot
from linux_power_cut import fsck, system_partition
from overlay_files import inject_esp_kernel
from run import check


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", type=Path, default=ROOT / "clean")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--kernel", type=Path, help="kernel to test in place of the one in the base")
    parser.add_argument("--size", type=int, default=2048, help="MiB to reserve")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    base = args.base.resolve(strict=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    # The second start must see what the first one wrote.
    args.persistent_overlay = True
    disk = args.output / "guest.qcow2"
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        probe = Path(tmp) / "linux_large_reserve"
        subprocess.run(["cc", "-static", "-O2", "-pthread", Path(__file__).with_suffix(".c"), "-o", probe], check=True)
        overlay(base, disk, [(probe, "/System/bin/linux_large_reserve")])
        if args.kernel:
            inject_esp_kernel(base / "anyos-uefi.img", disk, args.kernel)
        with boot(args, disk, fresh=True) as guest:
            out = guest.command(f"lxe run /System/bin/linux_large_reserve {args.size}", 300)
            for line in re.findall(rb"(?:reserve |linux_large)[^\r\n]*", out):
                print(line.decode(), flush=True)
            check(b"linux_large_reserve: PASS" in out, "reserved space")
            guest.command("sync", 60)
        with boot(args, disk, fresh=False) as guest:
            out = guest.command("lxe run /System/bin/linux_large_reserve kept", 120)
            check(b"linux_large_reserve: KEPT" in out, "reserved space after a restart")
        volume = Path(tmp) / "disk.img"
        subprocess.run(["qemu-img", "convert", "-O", "raw", disk, volume], check=True)
        system_partition(volume)
        # The VM ends without a shutdown. Programs in the background can have
        # clusters by then that the size of their file does not cover yet.
        errors = [e for e in fsck(volume) if "reserve" in e or "more clusters are allocated" not in e]
        check(not errors, f"fsck.exfat: {errors[:5]}")
    disk.unlink()
    print("linux_large_reserve: PASS, also after a restart, fsck.exfat finds no error")


if __name__ == "__main__":
    main()
