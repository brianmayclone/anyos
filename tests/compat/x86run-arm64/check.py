#!/usr/bin/env python3
"""Runs our own x86 programs with libx86run on this ARM64 Linux host.

check.py [LIBRARY]
LIBRARY is the output of scripts/build_x86run.py and is built when missing.
"""
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
# The guest is one piece of memory that starts with its entry.
SCRIPT = """SECTIONS { . = 0x400000; .all : { *(.text.start) *(.text*) *(.rodata*) *(.data*) *(.bss*) }
/DISCARD/ : { *(.eh_frame*) *(.comment) *(.note*) } }"""
GUESTS = {"64": ("x86_64-linux-gnu", "elf_x86_64", []), "32": ("i686-linux-gnu", "elf_i386", ["-msse2", "-mfpmath=sse"])}


def run(*command):
    subprocess.run([str(c) for c in command], check=True)


def main():
    library = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ROOT / ".work/x86run"
    if not library.is_dir():
        run(sys.executable, "-B", ROOT / "scripts/build_x86run.py", library)
    failed = 0
    with tempfile.TemporaryDirectory() as folder:
        work = Path(folder)
        (work / "guest.ld").write_text(SCRIPT)
        for bits, (target, emulation, flags) in GUESTS.items():
            run("clang", f"--target={target}", *flags, "-O2", "-Wall", "-Werror", "-ffreestanding", "-fno-pic", "-fno-stack-protector",
                "-c", HERE / "guest.c", "-o", work / "guest.o")
            run("ld.lld", "-m", emulation, "-T", work / "guest.ld", "-e", "_start", work / "guest.o", "-o", work / "guest.elf")
            run("llvm-objcopy", "-O", "binary", work / "guest.elf", work / f"guest{bits}.bin")
        run("clang", "-O2", "-Wall", "-Werror", "-I", library, "-c", HERE / "host.c", "-o", work / "host.o")
        run("clang", "-O2", "-Wall", "-Werror", "-c", HERE / "guest.c", "-o", work / "native.o")
        run("clang++", work / "host.o", work / "native.o", library / "libx86run.a", "-o", work / "host")
        for bits, *options in (("64",), ("32",), ("64", "unordered")):
            print(f"{bits} bit {' '.join(options)}", flush=True)
            try:
                failed |= subprocess.run([work / "host", work / f"guest{bits}.bin", bits, *options], timeout=60).returncode
            except subprocess.TimeoutExpired:
                print("FAIL no end after 60 s")
                failed = 1
    return failed


if __name__ == "__main__":
    sys.exit(main())
