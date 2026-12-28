#!/usr/bin/env python3
"""Runs our own x86 programs with libx86run on this ARM64 Linux host or in anyOS.

check.py [--library DIR] [--time]
check.py [--library DIR] [--time] --image build/arm64/anyos.img [--kernel KERNEL] [--log FILE]
DIR is the output of scripts/build_x86run.py and is built when missing.
"""
import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(HERE.parent / "lxe-arm64"))
import guest

# The guest is one piece of memory that starts with its entry.
SCRIPT = """SECTIONS { . = 0x10000000; .all : { *(.text.start) *(.text*) *(.rodata*) *(.data*) *(.bss*) }
/DISCARD/ : { *(.eh_frame*) *(.comment) *(.note*) } }"""
GUESTS = {"64": ("x86_64-linux-gnu", "elf_x86_64", []), "32": ("i686-linux-gnu", "elf_i386", ["-msse2", "-mfpmath=sse"])}
RUNS = (("64",), ("32",), ("64", "unordered"))
WARNINGS = ("-O2", "-Wall", "-Werror")


def run(*command):
    subprocess.run([str(c) for c in command], check=True)


def build(work, library, out):
    (work / "guest.ld").write_text(SCRIPT)
    for bits, (target, emulation, flags) in GUESTS.items():
        for source in ("guest", "parts", "divide"):
            run("clang", f"--target={target}", *flags, *WARNINGS, "-ffreestanding", "-fno-pic", "-fno-stack-protector",
                "-c", HERE / f"{source}.c", "-o", work / f"{source}.o")
        run("ld.lld", "-m", emulation, "-T", work / "guest.ld", "-e", "_start", work / "guest.o", work / "parts.o", work / "divide.o", "-o", work / "guest.elf")
        run("llvm-objcopy", "-O", "binary", work / "guest.elf", out / f"guest{bits}.bin")
    # Position independent, since the guest has the usual place of programs.
    run("clang", *WARNINGS, "-fPIE", "-ffixed-x18", "-I", library, "-c", HERE / "host.c", "-o", work / "host.o")
    run("clang", *WARNINGS, "-fPIE", "-ffixed-x18", "-I", library, "-c", HERE / "marked.c", "-o", work / "marked.o")
    run("clang", *WARNINGS, "-fPIE", "-ffixed-x18", "-I", library, "-c", HERE / "divisions.c", "-o", work / "divisions.o")
    run("clang", *WARNINGS, "-fPIE", "-c", HERE / "parts.c", "-o", work / "native.o")
    run("clang++", "-static-pie", work / "host.o", work / "marked.o", work / "divisions.o", work / "native.o", library / "libx86run.a", "-o", out / "host")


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
    more = ["time"] if options.time else []
    return int(guest.run(work, options, "x86run", lambda out: build(work, options.library, out),
                         [("host", f"/opt/x86run/guest{bits}.bin", bits, *run, *more) for bits, *run in RUNS]))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--library", type=Path, default=ROOT / ".work/x86run")
    parser.add_argument("--time", action="store_true", help="compare the speed with native code")
    guest.add_options(parser)
    options = parser.parse_args()
    options.library = options.library.resolve()
    if not options.library.is_dir():
        run(sys.executable, "-B", ROOT / "scripts/build_x86run.py", options.library)
    with tempfile.TemporaryDirectory(prefix="x86run-") as folder:
        return (in_anyos if options.image else on_linux)(Path(folder), options)


if __name__ == "__main__":
    sys.exit(main())
