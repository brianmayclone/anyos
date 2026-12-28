#!/usr/bin/env python3
"""Runs our own x86 programs with libx86run on this ARM64 Linux host or in anyOS.

check.py [--library DIR] [--time]
check.py [--library DIR] [--time] --image build/arm64/anyos.img [--kernel KERNEL] [--log FILE]
DIR is the output of scripts/build_x86run.py and is built when missing.
"""
import argparse
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(HERE.parent / "wxe-arm64"))
# The guest is one piece of memory that starts with its entry.
SCRIPT = """SECTIONS { . = 0x10000000; .all : { *(.text.start) *(.text*) *(.rodata*) *(.data*) *(.bss*) }
/DISCARD/ : { *(.eh_frame*) *(.comment) *(.note*) } }"""
GUESTS = {"64": ("x86_64-linux-gnu", "elf_x86_64", []), "32": ("i686-linux-gnu", "elf_i386", ["-msse2", "-mfpmath=sse"])}
RUNS = (("64",), ("32",), ("64", "unordered"))
WARNINGS = ("-O2", "-Wall", "-Werror")
START = rb"x86run/host' -> T(\d+) "


def run(*command):
    subprocess.run([str(c) for c in command], check=True)


def build(work, library, out):
    (work / "guest.ld").write_text(SCRIPT)
    for bits, (target, emulation, flags) in GUESTS.items():
        for source in ("guest", "parts"):
            run("clang", f"--target={target}", *flags, *WARNINGS, "-ffreestanding", "-fno-pic", "-fno-stack-protector",
                "-c", HERE / f"{source}.c", "-o", work / f"{source}.o")
        run("ld.lld", "-m", emulation, "-T", work / "guest.ld", "-e", "_start", work / "guest.o", work / "parts.o", "-o", work / "guest.elf")
        run("llvm-objcopy", "-O", "binary", work / "guest.elf", out / f"guest{bits}.bin")
    # Position independent, since the guest has the usual place of programs.
    run("clang", *WARNINGS, "-fPIE", "-I", library, "-c", HERE / "host.c", "-o", work / "host.o")
    run("clang", *WARNINGS, "-fPIE", "-c", HERE / "parts.c", "-o", work / "native.o")
    run("clang++", "-static-pie", work / "host.o", work / "native.o", library / "libx86run.a", "-o", out / "host")


def on_linux(work, options):
    build(work, options.library, work)
    failed = 0
    for bits, *more in RUNS:
        print(f"{bits} bit {' '.join(more)}", flush=True)
        try:
            command = [work / "host", work / f"guest{bits}.bin", bits, *more, *(["time"] if options.time else [])]
            failed |= subprocess.run(command, timeout=60).returncode
        except subprocess.TimeoutExpired:
            print("FAIL no end after 60 s")
            failed = 1
    return failed


def in_anyos(work, options):
    import image
    folder = work / "add/System/var/lxe/rootfs/opt/x86run"
    folder.mkdir(parents=True)
    build(work, options.library, folder)
    disk = work / "test.img"
    subprocess.run(["cp", "--sparse=always", options.image, disk], check=True)
    subprocess.run([(ROOT / "build/arm64/tools/mkimage").resolve(), "--arm64", "--image-size", str(disk.stat().st_size >> 20),
                    "--sysroot", "add", "--output", disk.name], cwd=work, check=True, stdout=subprocess.DEVNULL)
    failed = []

    def programs(guest):
        image.sign_in(guest)
        for bits, *more in RUNS:
            guest.enter(" ".join(("lxe run /opt/x86run/host", f"/opt/x86run/guest{bits}.bin", bits, *more, *(["time"] if options.time else []))))
            thread = re.search(START, guest.wait(START, 30))[1]
            ended = rb"lxe exit: tid=" + thread + rb" parent=\d+ code=(\d+)"
            code = re.search(ended, guest.wait(ended, 180))[1]
            print("PASS" if code == b"0" else "FAIL", f"{bits} bit {' '.join(more)} in anyOS, exit {int(code)}", flush=True)
            failed.append(code != b"0")
            time.sleep(1)

    try:
        image.check(work, options.kernel, programs, cpu="max", memory="2G")
    finally:
        if options.log and (work / "serial").exists():
            shutil.copyfile(work / "serial", options.log)
    return int(any(failed))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--library", type=Path, default=ROOT / ".work/x86run")
    parser.add_argument("--time", action="store_true", help="compare the speed with native code")
    parser.add_argument("--image", type=Path, help="run in anyOS with this image")
    parser.add_argument("--kernel", type=Path, default=ROOT / "build/arm64/kernel.elf")
    parser.add_argument("--log", type=Path, help="keeps the serial log here")
    options = parser.parse_args()
    options.library = options.library.resolve()
    if not options.library.is_dir():
        run(sys.executable, "-B", ROOT / "scripts/build_x86run.py", options.library)
    with tempfile.TemporaryDirectory(prefix="x86run-") as folder:
        return (in_anyos if options.image else on_linux)(Path(folder), options)


if __name__ == "__main__":
    sys.exit(main())
