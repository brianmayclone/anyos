#!/usr/bin/env python3
"""Exercise real Linux i386 ELF images in an offline anyOS snapshot."""
from pathlib import Path
import re
import shutil
import subprocess

from linux_gui import HERE, boot, parser, stage
from run import check


def prepare(root, opt, glibc):
    obj = root.parent / "i386.o"
    subprocess.run(["nasm", "-f", "elf32", HERE / "linux_i386.asm", "-o", obj], check=True)
    subprocess.run(["ld", "-melf_i386", "-nostdlib", obj, "-o", opt / "elf32"], check=True)
    if not glibc:
        return
    subprocess.run(["cc", "-static", "-O2", HERE / "linux_i386.c", "-o", opt / "space64"],
                   check=True)
    lib = opt.parent / "lib"
    multiarch = lib / "i386-linux-gnu"
    multiarch.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(glibc / "ld-linux.so.2", lib / "ld-linux.so.2")
    shutil.copyfile(glibc / "libc.so.6", multiarch / "libc.so.6")
    subprocess.run(["cc", "-m32", "-fPIE", "-ffreestanding", "-fno-stack-protector",
                    "-c", HERE / "linux_i386.c", "-o", obj], check=True)
    subprocess.run(["ld", "-melf_i386", "-pie", "-rpath-link", glibc,
                    "--dynamic-linker", "/lib/ld-linux.so.2", "-o", opt / "pie32",
                    obj, glibc / "libc.so.6"], check=True)


def main():
    cli = parser()
    cli.add_argument("--glibc", type=Path, help="Debian i386 directory containing ld-linux.so.2 and libc.so.6")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.image or stage(args, lambda root, opt: prepare(root, opt, args.glibc))
    with boot(args, disk, fresh=not args.image) as guest:
        for mode in ("", "--user "):
            result = guest.command("lxe run " + mode + "/opt/elf32 test", expected_status=37)
            check(b"LXE_I386_OK" in result, "i386 startup, syscall or child-process probe failed")
        print("PASS ELF32 launch, execve, clock_nanosleep, fork, clone, TIDs, inherited sockets and wait")
        if args.glibc:
            baseline = guest.command("lxe run --user /opt/space64")
            result = guest.command("lxe run --user /opt/pie32")
            check(b"LXE_I386_LIBC_OK" in result, "i386 dynamic linking, fork, pthread or TLS failed")
            pattern = rb"LXE_SPACE_OK (\d+) (\d+) (\d+)"
            native, compat = re.search(pattern, baseline), re.search(pattern, result)
            check(native and compat and native.groups()[:2] == compat.groups()[:2],
                  "statvfs64 geometry differs between x86-64 and i386")
            print("PASS sendmsg/recvmsg vectors, SCM_RIGHTS and SCM_CREDENTIALS on both ABIs")
            print("PASS glibc statvfs64 and fstatvfs64 on both Linux ABIs")
            print("PASS i386 PT_INTERP, glibc fork, pthread_create/join, shared heap and private TLS")


if __name__ == "__main__":
    main()
