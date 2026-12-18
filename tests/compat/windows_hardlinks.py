#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Run the Win64 hard link probe twice on a fresh, disposable CoreFS partition."""
import argparse
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile

from linux_gui import boot
from run import check


def stage(args, work):
    build = args.build.resolve()
    root = work / "root"
    shutil.copytree(build / "sysroot", root, symlinks=True)
    links = root / "System/var/wxe/drive_c/Links"
    probe = root / "System/bin/link.exe"
    check(links.resolve() == links and probe.resolve() == probe, "unexpected link in sysroot")
    links.mkdir(parents=True, exist_ok=True)
    source = Path(__file__).with_suffix(".c").resolve()
    exports = ("CreateFileW WriteFile ReadFile CloseHandle DeleteFileW CreateHardLinkW "
               "GetFileInformationByHandle GetLastError ExitProcess")
    (work / "k.def").write_text("LIBRARY KERNEL32.dll\nEXPORTS\n" + exports.replace(" ", "\n") + "\n")
    partition = work / "links.img"
    mbr = bytearray(512)
    mbr[450] = 0x83
    struct.pack_into("<II", mbr, 454, 2048, 65536)
    mbr[510:] = b"\x55\xaa"
    with partition.open("xb") as disk:
        disk.write(mbr)
        disk.truncate((2048 + 65536) * 512)
    image = work / "boot.img"
    with (args.output / "stage.log").open("w") as log:
        def run(*cmd):
            subprocess.run(cmd, cwd=work, stdout=log, stderr=subprocess.STDOUT, check=True)

        run(args.mkfs.resolve(), "--output", partition, "--offset", "1M", "--size", "32M",
            "--inodes", "1024", "--journal-blocks", "512")
        run("llvm-dlltool", "-m", "i386:x86-64", "-d", "k.def", "-l", "k.lib")
        run("clang", "--target=x86_64-pc-windows-msvc", "-ffreestanding", "-O2",
            "-c", source, "-o", "link.obj")
        run("lld-link", "/entry:start", "/subsystem:console", "/nodefaultlib",
            f"/out:{probe}", "link.obj", "k.lib")
        run(build / "buildsystem/mkimage", "--uefi", "--bootloader", build / "bootx64.efi",
            "--kernel", build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
            "--output", image, "--image-size", "4096", "--sysroot", root)
    return image, partition


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--mkfs", type=Path, required=True, help="host mkfs-corefs-host executable")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    args.output = args.output.resolve()
    check(not args.output.is_relative_to((args.build / "sysroot").resolve()), "output within sysroot")
    args.output.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        image, partition = stage(args, Path(tmp))
        for status in (43, 44):
            with boot(args, image, fresh=status == 43, scratch_partition=partition) as guest:
                if status == 43:
                    guest.command("wxe setup")
                # Guest.enter normally sends unshifted letters.
                key = guest.key
                guest.key = lambda name: key({"S": "shift-s", "L": "shift-l"}.get(name, name))
                guest.command("umount /mnt/corefs")
                out = guest.command("mount -t corefs /dev/sdb1 /System/var/wxe/drive_c/Links")
                check(b"failed to mount" not in out, "mount failed")
                out = guest.command("wxe run /system/bin/link.exe")
                result = re.search(rb"wxe run: process [0-9]+ exited with ([0-9]+)", out)
                check(result and int(result[1]) == status, f"expected probe exit {status}")
                guest.command("sync")
            (args.output / "verify.log").rename(args.output / f"pass-{status}.log")
    print("Win64 hard links passed, including cold restart")


if __name__ == "__main__":
    main()
