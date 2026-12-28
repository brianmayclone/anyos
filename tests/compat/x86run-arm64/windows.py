#!/usr/bin/env python3
"""Builds windows.c for x64, x86 and ARM64: windows.py OUTPUT_FOLDER"""
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
IMPORTS = {"kernel32": ("QueryPerformanceCounter@4", "QueryPerformanceFrequency@4"), "msvcrt": ("printf", "memset", "exit")}
KINDS = {"x64": ("x86_64", "i386:x86-64", ()), "x86": ("i686", "i386", ("-msse2", "-mfpmath=sse")), "arm64": ("aarch64", "arm64", ())}


def run(*command):
    subprocess.run([str(c) for c in command], check=True)


out = Path(sys.argv[1])
for kind, (target, machine, flags) in KINDS.items():
    work = out / kind
    work.mkdir(parents=True, exist_ok=True)
    parts = []
    for dll, names in IMPORTS.items():
        if kind != "x86":
            names = [name.split("@")[0] for name in names]
        (work / f"{dll}.def").write_text(f"LIBRARY {dll}.dll\nEXPORTS\n" + "\n".join(names) + "\n")
        run("llvm-dlltool", "-k", "-m", machine, "-d", work / f"{dll}.def", "-l", work / f"{dll}.lib")
        parts.append(work / f"{dll}.lib")
    for source in ("windows", "parts"):
        run("clang", f"--target={target}-pc-windows-msvc", *flags, "-O2", "-Wall", "-Werror", "-ffreestanding", "-fno-stack-protector",
            f'-DNAME="{kind}"', "-c", HERE / f"{source}.c", "-o", work / f"{source}.obj")
        parts.append(work / f"{source}.obj")
    run("lld-link", "/nologo", "/subsystem:console", "/entry:mainCRTStartup", f"/out:{out / f'times-{kind}.exe'}", *parts)
