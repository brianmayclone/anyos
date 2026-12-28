#!/usr/bin/env python3
"""Builds sections.c for x64, x86 and ARM64 without an SDK: build.py OUTPUT_FOLDER"""
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
# Function and the bytes of its arguments, which are part of the name on x86.
KERNEL32 = {"CreateFileMappingW": 24, "MapViewOfFileEx": 24, "UnmapViewOfFile": 4, "CloseHandle": 4, "VirtualAlloc": 16,
            "VirtualFree": 12, "VirtualProtect": 16, "VirtualQuery": 12, "FlushInstructionCache": 12,
            "GetCurrentProcess": 0, "GetLastError": 0, "SetLastError": 4}
MSVCRT = ("printf", "exit")
KINDS = {"x64": ("x86_64", "i386:x86-64"), "x86": ("i686", "i386"), "arm64": ("aarch64", "arm64")}


def run(*command):
    subprocess.run([str(c) for c in command], check=True)


out = Path(sys.argv[1])
for kind, (target, machine) in KINDS.items():
    work = out / kind
    work.mkdir(parents=True, exist_ok=True)
    libraries = []
    names = [f"{name}@{size}" if kind == "x86" else name for name, size in KERNEL32.items()]
    for dll, exports in {"kernel32": names, "msvcrt": MSVCRT}.items():
        (work / f"{dll}.def").write_text(f"LIBRARY {dll}.dll\nEXPORTS\n" + "\n".join(exports) + "\n")
        run("llvm-dlltool", "-k", "-m", machine, "-d", work / f"{dll}.def", "-l", work / f"{dll}.lib")
        libraries.append(work / f"{dll}.lib")
    run("clang", f"--target={target}-pc-windows-msvc", "-O2", "-Wall", "-Wextra", "-Werror", "-ffreestanding", "-fno-stack-protector",
        f'-DNAME="{kind}"', "-c", HERE / "sections.c", "-o", work / "sections.obj")
    run("lld-link", "/nologo", "/subsystem:console", "/entry:mainCRTStartup", f"/out:{out / f'sections-{kind}.exe'}",
        work / "sections.obj", *libraries)
