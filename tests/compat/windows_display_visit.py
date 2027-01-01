# SPDX-License-Identifier: MIT
"""Builds windows_display_visit.c, whose case is "gone" of tests/drivers/nt/power_cut.py"""
from pathlib import Path
import subprocess

SOURCE = Path(__file__).with_suffix(".c")
CALLS = {"gdi32": ["D3DKMTEnumAdapters2", "D3DKMTEscape"],
         "kernel32": ["ExitProcess", "Sleep", "VirtualAlloc", "CreateThread"]}


def build(work, name, *options):
    libraries = []
    for module, exports in CALLS.items():
        about, library = work / f"visit-{module}.def", work / f"visit-{module}.lib"
        about.write_text(f"LIBRARY {module}.dll\nEXPORTS\n" + "\n".join(exports) + "\n")
        subprocess.run(["llvm-dlltool", "-m", "i386:x86-64", "-d", about, "-l", library], check=True)
        libraries.append(library)
    code, program = work / f"{name}.obj", work / f"{name}.exe"
    subprocess.run(["clang", "--target=x86_64-pc-windows-msvc", "-Os", "-ffreestanding", "-fno-stack-protector",
                    "-fno-strict-aliasing", "-mno-stack-arg-probe", "-Wall", "-Wextra", "-Werror", *options,
                    "-c", SOURCE, "-o", code], check=True)
    subprocess.run(["lld-link", "/machine:x64", "/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console",
                    f"/out:{program}", code, *libraries], check=True)
    return program
