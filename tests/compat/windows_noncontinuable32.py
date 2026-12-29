#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check the PE32 process status after an illegal attempt to resume RaiseException."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tempfile

from common_base import ROOT, overlay
from linux_gui import boot
from run import check


def build(work):
    source = Path(__file__).resolve().with_suffix(".c")
    imports = {
        "kernel32": "ExitProcess@4 RaiseException@16 GetCurrentProcessId@0 GetStdHandle@4 WriteFile@20",
        "msvcrt": "_except_handler3",
    }
    for lib, symbols in imports.items():
        spec = work / f"{lib}.def"
        spec.write_text(f"LIBRARY {lib}.dll\nEXPORTS\n" + "\n".join(symbols.split()) + "\n")
        subprocess.run(["llvm-dlltool", "-m", "i386", "-k", "-d", spec.name,
                        "-l", f"{lib}.lib"], cwd=work, check=True)
    subprocess.run(["clang", "--target=i686-pc-windows-msvc", "-Os", "-fexceptions",
                    "-fno-stack-protector", "-Wall", "-Wextra", "-Werror",
                    "-c", source, "-o", "main.obj"], cwd=work, check=True)
    subprocess.run(["lld-link", "/machine:x86", "/nodefaultlib", "/safeseh:no",
                    "/entry:mainCRTStartup", "/subsystem:console", "/out:resume32.exe",
                    "main.obj", "kernel32.lib", "msvcrt.lib"], cwd=work, check=True)
    binary = work / "resume32.exe"
    symbols = subprocess.check_output(["llvm-readobj", "--coff-imports", binary])
    check(re.search(rb"Symbol: _except_handler3\s", symbols), "missing PE32 _except_handler3 import")
    return binary


def verify(output):
    check(output.count(b"SEH32_RESUME") == 1, "expected exactly one PE32 continuation attempt")
    marker = re.search(rb"SEH32_RESUME pid=(\d+)\b", output)
    check(marker and int(marker[1]) > 0, "PE32 filter did not report a continuation attempt")
    exits = re.findall(rb"wxe run: process (\d+) exited with (\d+)\b", output[marker.end():])
    statuses = [int(code) for pid, code in exits if int(pid) == int(marker[1])]
    check(statuses == [0xC0000025], f"expected PE32 status 0xc0000025, got {statuses}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", type=Path, default=ROOT / "current")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    base = args.base.resolve(strict=True)
    print("Guest base", json.loads((base / "manifest.json").read_text())["commit"], flush=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        work = Path(tmp)
        disk = work / "guest.qcow2"
        overlay(base, disk, [(build(work), "/System/bin/resume32.exe")])
        with boot(args, disk, fresh=True, online=False) as guest:
            guest.command("wxe setup")
            verify(guest.command("wxe run /system/bin/resume32.exe"))
    print("PASS PE32 noncontinuable exception, process status 0xc0000025")


if __name__ == "__main__":
    main()
