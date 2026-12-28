#!/usr/bin/env python3
"""Programs for x64 on ARM64, in a guest with the translator.

First a program that only checks how the kernel starts the translator, in its
place. Then the translator itself, built by scripts/build_x86run.py.
"""
import argparse
import re
import struct
from pathlib import Path
import shutil
import subprocess
import tempfile

import image

HERE = Path(__file__).resolve().parent
# Its last exception has no handler
FAULTS = 0xc0000005
PLACE = "add/System/Library/WXE/translator/x64start.exe"


def link(work, output, source, *options, defines=()):
    obj = work / (source + ".obj")
    subprocess.run(["clang", "--target=x86_64-pc-windows-msvc", "-O2", "-Wall", "-Wextra", "-Werror", "-ffreestanding", "-fno-builtin",
                    "-fno-stack-protector", *defines, "-c", HERE / source, "-o", obj], check=True)
    subprocess.run(["lld-link", "/nologo", "/machine:x64", "/nodefaultlib", "/subsystem:console", "/timestamp:0",
                    f"/out:{work / output}", obj, *options], check=True)
    return work / output


def build(work):
    """The first x64 program needs no DLL. The second one uses those of the system and one of its own."""
    sources = "".join((HERE / name).read_text() for name in ("x64libraries.c", "x64threads.c"))
    imports = sorted(set(re.findall(r"^IMPORT .*?(\w+)\(", sources, re.M)))
    (work / "kernel32.def").write_text("LIBRARY kernel32.dll\nEXPORTS\n" + "\n".join(n for n in imports if not n.startswith("library_")))
    subprocess.run(["llvm-dlltool", "-m", "i386:x86-64", "-d", work / "kernel32.def", "-l", work / "kernel32.lib"], check=True)
    # Programs that also run on x86-64
    subprocess.run([HERE.parent / "build-pe-faults.sh", work, "-DNO_FLOAT_TRAPS"], check=True)
    return (link(work, "wxe-x64first.exe", "x64first.c", "/entry:start"),
            link(work, "wxe-x64library.dll", "x64library.c", "/dll", "/entry:DllMain", f"/implib:{work / 'library.lib'}"),
            link(work, "wxe-x64plugin.dll", "x64library.c", "/dll", "/entry:DllMain"),
            link(work, "wxe-x64refuse.dll", "x64library.c", "/dll", "/entry:DllMain", defines=("-DREFUSE",)),
            work / "faults64.exe",
            link(work, "wxe-x64threads.exe", "x64threads.c", "/entry:start", work / "kernel32.lib", work / "library.lib"),
            link(work, "wxe-x64libraries.exe", "x64libraries.c", "/entry:start", work / "kernel32.lib", work / "library.lib"))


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
        test = work / "add/System/var/wxe/drive_c/test"
        test.mkdir(parents=True)
        for file in build(work):
            shutil.copyfile(file, test / file.name)
        (work / PLACE).parent.mkdir(parents=True)
        shutil.copyfile(host, work / PLACE)
        if "wxe-x64libraries.exe" in expected:
            shutil.copyfile(options.fixtures / "wxe-plugin.dll", test / "wxe-arm64.dll")
            shutil.copytree(options.libraries, work / "add/System/Library/WXE/amd64")
        (test / "managed.exe").write_bytes(without_code((test / "wxe-x64first.exe").read_bytes()))
        shutil.copyfile(options.image, work / "test.img")
        size = str((work / "test.img").stat().st_size >> 20)
        subprocess.run([options.mkimage.resolve(), "--arm64", "--image-size", size, "--sysroot", "add", "--output", "test.img"],
                       cwd=work, check=True, stdout=subprocess.DEVNULL)
        image.PROGRAMS, image.OTHER_EXIT = tuple(expected), expected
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
    parser.add_argument("--libraries", type=Path, default=Path(".work/wxe-amd64"), help="from scripts/arm64/build-wxe-amd64.py")
    parser.add_argument("--log", type=Path, default=guest / "translator.log")
    parser.add_argument("--cpu", default="cortex-a72")
    parser.add_argument("--only-start", action="store_true", help="without the translator itself")
    options = parser.parse_args()
    run(options, options.fixtures / "wxe-x86entry.exe", {"wxe-x64first.exe": 0xc0000420}, options.log)
    if not options.only_start:
        run(options, options.translator, {"wxe-x64first.exe": 42, "wxe-x64libraries.exe": 43, "wxe-x64threads.exe": 44, "faults64.exe": FAULTS}, options.log)


if __name__ == "__main__":
    main()
