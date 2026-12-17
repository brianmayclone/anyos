#!/usr/bin/env python3
"""Verify LXE timestamp updates on a private exFAT image across a cold boot."""
import argparse
import fcntl
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from compat.desktop import desktop
from compat.run import check, guest_diagnostics


def binaries(opt):
    opt.mkdir(parents=True, exist_ok=True)
    for bits in (32, 64):
        subprocess.run(["cc", f"-m{bits}", "-O2", "-ffreestanding", "-fno-stack-protector",
                        "-fno-pie", "-no-pie", "-fomit-frame-pointer", "-mstackrealign",
                        "-nostdlib", "-static", HERE / "utimensat.c", "-o", opt / f"ts{bits}"],
                       check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--output", type=Path, default=Path("build/compat-utimensat"))
    parser.add_argument("--kernel", type=Path)
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    kernel = args.kernel or args.build / "kernel/x86_64-anyos/release/anyos_kernel.elf"
    with tempfile.TemporaryDirectory(dir=output) as work:
        root = Path(work) / "sysroot"
        shutil.copytree(args.build / "sysroot", root, symlinks=True)
        binaries(root / "System/var/lxe/rootfs/opt")
        args.image = Path(work) / "guest.img"
        with (output / "mkimage.log").open("w") as log:
            subprocess.run([args.build / "buildsystem/mkimage", "--uefi", "--bootloader",
                            args.build / "bootx64.efi", "--kernel", kernel,
                            "--output", args.image, "--image-size", "4096", "--sysroot", root],
                           stdout=log, stderr=subprocess.STDOUT, check=True)
        for reboot in (False, True):
            args.output = output / ("remount" if reboot else "write")
            marker = b"UTIMENS_REMOUNT_OK" if reboot else b"UTIMENS_WRITE_OK"
            with (args.build / ".guest-verify.lock").open("a") as lock:
                fcntl.flock(lock, fcntl.LOCK_EX)
                with desktop(args, reboot=reboot, memory_mib=1024, snapshot=False) as (guest, _):
                    for bits in (64, 32):
                        result = guest.command(f"lxe run /opt/ts{bits}", timeout=20)
                        check(marker in result, f"missing {marker!r} in {guest.log}")
                        if reboot:
                            user = guest.command(f"lxe run --user /opt/ts{bits}", timeout=20)
                            check(b"UTIMENS_PERMISSIONS_OK" in user, "non-owner permission check")
                    errors = guest_diagnostics(guest.log.read_bytes())
                    check(not errors, f"guest errors {errors}")
            print(f"PASS x86-64 and i386 {args.output.name}", flush=True)


if __name__ == "__main__":
    main()
