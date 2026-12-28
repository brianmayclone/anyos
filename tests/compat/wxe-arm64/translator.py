#!/usr/bin/env python3
"""Programs for x64 on ARM64, in a guest with the translator.

First a program that only checks how the kernel starts the translator, in its
place. Then the translator itself, built by scripts/build_x86run.py.
"""
import argparse
import struct
from pathlib import Path
import shutil
import subprocess
import tempfile

import image

HERE = Path(__file__).resolve().parent
PLACE = "add/System/Library/WXE/translator/x64start.exe"


def build(work):
    """The x64 program, which needs no DLL."""
    obj, exe = work / "x64first.obj", work / "wxe-x64first.exe"
    subprocess.run(["clang", "--target=x86_64-pc-windows-msvc", "-O2", "-Wall", "-Wextra", "-Werror", "-ffreestanding", "-fno-builtin",
                    "-fno-stack-protector", "-c", HERE / "x64first.c", "-o", obj], check=True)
    subprocess.run(["lld-link", "/nologo", "/machine:x64", "/nodefaultlib", "/subsystem:console", "/entry:start", "/timestamp:0",
                    f"/out:{exe}", obj], check=True)
    return exe


def without_code(program):
    """The same program as one of .NET alone: no entry point, but a CLI header."""
    pe = bytearray(program)
    optional = struct.unpack_from("<I", pe, 0x3c)[0] + 24
    sections = optional + struct.unpack_from("<H", pe, optional - 4)[0]
    place, offset = struct.unpack_from("<I", pe, sections + 12)[0], struct.unpack_from("<I", pe, sections + 20)[0]
    struct.pack_into("<I", pe, optional + 16, 0)
    struct.pack_into("<II", pe, optional + 112 + 14 * 8, place, 72)
    struct.pack_into("<I", pe, offset + 16, 1)
    return bytes(pe)


def programs(guest):
    image.desktop(guest)
    guest.enter("wxe managed.exe")
    guest.wait(rb"needs a translator on ARM64", 30)
    print("PASS an x64 program of .NET is refused", flush=True)


def run(options, host, expected, log):
    with tempfile.TemporaryDirectory(prefix="translator-") as tmp:
        work = Path(tmp)
        for source, target in ((host, PLACE), (build(work), "add/System/var/wxe/drive_c/test/wxe-x64first.exe")):
            (work / target).parent.mkdir(parents=True)
            shutil.copyfile(source, work / target)
        test = work / "add/System/var/wxe/drive_c/test"
        (test / "managed.exe").write_bytes(without_code((test / "wxe-x64first.exe").read_bytes()))
        shutil.copyfile(options.image, work / "test.img")
        size = str((work / "test.img").stat().st_size >> 20)
        subprocess.run([options.mkimage.resolve(), "--arm64", "--image-size", size, "--sysroot", "add", "--output", "test.img"],
                       cwd=work, check=True, stdout=subprocess.DEVNULL)
        image.PROGRAMS, image.OTHER_EXIT = ("wxe-x64first.exe",), {"wxe-x64first.exe": expected}
        try:
            image.check(work, options.kernel, programs, cpu=options.cpu)
        finally:
            shutil.copyfile(work / "serial", log)


def main():
    guest = Path("build/arm64")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kernel", type=Path, default=guest / "kernel.elf")
    parser.add_argument("--image", type=Path, default=guest / "anyos.img")
    parser.add_argument("--mkimage", type=Path, default=guest / "tools/mkimage")
    parser.add_argument("--fixtures", type=Path, default=Path(".work/wxe-user"))
    parser.add_argument("--translator", type=Path, default=Path(".work/x86run/x64start.exe"))
    parser.add_argument("--log", type=Path, default=guest / "translator.log")
    parser.add_argument("--cpu", default="cortex-a72")
    parser.add_argument("--only-start", action="store_true", help="without the translator itself")
    options = parser.parse_args()
    run(options, options.fixtures / "wxe-x86entry.exe", 0xc0000420, options.log)
    if not options.only_start:
        run(options, options.translator, 42, options.log)


if __name__ == "__main__":
    main()
