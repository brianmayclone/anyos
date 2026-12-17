#!/usr/bin/env python3
"""Exercise file resizing and process groups on both LXE ABIs in an offline anyOS guest."""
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
        for source, name in (("truncate.c", "trunc"), ("setsid.c", "session")):
            subprocess.run(["cc", f"-m{bits}", "-O2", "-ffreestanding", "-fno-stack-protector",
                            "-fno-pie", "-no-pie", "-fomit-frame-pointer", "-mstackrealign",
                            "-nostdlib", "-static", HERE / source, "-o", opt / f"{name}{bits}"],
                           check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--output", type=Path, default=Path("build/compat-linux-process-fs"))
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
        with (args.build / ".guest-verify.lock").open("a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            with desktop(args, memory_mib=1024, snapshot=False) as (guest, _):
                for bits in (64, 32):
                    session = guest.command(f"lxe run /opt/session{bits}", timeout=24)
                    check(b"SESSION_OK" in session, f"process group test failed in {guest.log}")
                    print(f"PASS {bits}-bit session and process group inheritance", flush=True)
                    result = guest.command(f"lxe run /opt/trunc{bits}", timeout=24)
                    check(b"TRUNCATE_OK" in result, f"resize failed in {guest.log}")
                    user = guest.command(f"lxe run --user /opt/trunc{bits}", timeout=20)
                    check(b"TRUNCATE_PERMISSIONS_OK" in user, f"permissions failed in {guest.log}")
                    print(f"PASS {bits}-bit truncate, ftruncate and permissions", flush=True)
                errors = guest_diagnostics(guest.log.read_bytes())
                check(not errors, f"guest errors {errors}")


if __name__ == "__main__":
    main()
