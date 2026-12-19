#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Round-trip a Unicode filename through an externally supplied x64 7za.exe."""
import argparse
import hashlib
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from linux_gui import boot
from run import check


def stage(args, work):
    build = args.build.resolve()
    root = work / "root"
    shutil.copytree(build / "sysroot", root, symlinks=True)
    programs = root / "System/bin"
    drive = root / "System/var/wxe/drive_c"
    for folder in (programs, drive):
        check(folder.resolve() == folder, "expected ordinary staging directories")
        folder.mkdir(parents=True, exist_ok=True)
    source = args.exe.read_bytes()
    print("7za.exe SHA-256", hashlib.sha256(source).hexdigest(), flush=True)
    with (programs / "archive.exe").open("xb") as dst:
        dst.write(source)
    # Stage the name inside an archive so mkimage never transcodes it.
    (work / "files").mkdir()
    (work / "files/Grüße Welt.txt").write_bytes("Grüße".encode())
    fixture = drive / "fixture.7z"
    check(not fixture.exists() and not fixture.is_symlink(), "unexpected existing fixture")
    subprocess.run([args.host_7z, "a", str(fixture), "files"], cwd=work, check=True)
    spec = work / "kernel32.def"
    spec.write_text("LIBRARY kernel32.dll\nEXPORTS\nExitProcess\nReadFile\nCreateFileW\nCloseHandle\n")
    lib = work / "kernel32.lib"
    obj = work / "check.obj"
    subprocess.run(["llvm-dlltool", "-m", "i386:x86-64", "-d", spec, "-l", lib], check=True)
    subprocess.run(["clang", "--target=x86_64-pc-windows-msvc", "-Os", "-ffreestanding",
                    "-fno-stack-protector", "-Wall", "-Wextra", "-Werror", "-c",
                    Path(__file__).with_suffix(".c"), "-o", obj], check=True)
    probe = programs / "bytecheck.exe"
    check(not probe.exists() and not probe.is_symlink(), "unexpected existing probe")
    subprocess.run(["lld-link", "/machine:x64", "/nodefaultlib", "/entry:mainCRTStartup",
                    "/subsystem:console", f"/out:{probe}", obj, lib], check=True)
    disk = work / "archive.img"
    with (args.output / "stage.log").open("w") as log:
        subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader",
                        build / "bootx64.efi", "--kernel",
                        build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                        "--output", disk, "--image-size", "2048", "--sysroot", root],
                       stdout=log, stderr=subprocess.STDOUT, check=True)
    return disk


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path, help="7-Zip Extra x64/7za.exe")
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--host-7z", default="7zz")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--default-threads", action="store_true")
    args = parser.parse_args()
    args.output = Path(tempfile.mkdtemp(dir=args.build.resolve(), prefix="archive-"))
    print("Logs", args.output, flush=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        disk = stage(args, Path(tmp))
        with boot(args, disk, fresh=True) as guest:
            guest.command("wxe setup")
            add = "a" if args.default_threads else "a -mmt1"
            for cmd in ("x fixture.7z -oitems", f"{add} packed.7z items",
                        "t packed.7z", "x packed.7z -ofinal", None):
                program = "archive.exe " + cmd if cmd else "bytecheck.exe"
                out = guest.command("wxe run /system/bin/" + program)
                check(re.search(rb"wxe run: process \d+ exited with 0\b", out),
                      f"failed guest process {program}")
                if cmd:
                    check(b"Everything is Ok" in out, f"incomplete operation {cmd}")
    print("PASS 7-Zip archive round trip and independent Win64 byte check")


if __name__ == "__main__":
    main()
