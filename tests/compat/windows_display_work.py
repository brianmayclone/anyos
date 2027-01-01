#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""A Windows program lets the model of a card work, in both widths (#3105).

    bash tests/drivers/nt/build.sh DIR
    python3 tests/compat/windows_display_work.py --disk IMAGE --driver DIR/gpusim.sys --output DIR

It runs three times, so that it also meets what the ones before have left behind.
Takes the UEFI image of a build and leaves it unchanged. Needs FATtools, see overlay_files.py.
"""
import argparse
import hashlib
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from linux_gui import boot
from overlay_files import inject, inject_esp_kernel
from run import check

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "drivers/nt"))
import display

SOURCE = Path(__file__).with_name("windows_display_work.c")


def pointer(work, bits):
    """windows_display_pointer.c"""
    return link(work, bits, SOURCE.with_name("windows_display_pointer.c"), f"pointer{bits}", {
        "gdi32": {"D3DKMTEnumAdapters2": 4, "D3DKMTEscape": 4},
        "kernel32": {"ExitProcess": 4, "GetCurrentProcessId": 0, "Sleep": 4, "GetCommandLineA": 0, "VirtualAlloc": 16,
                     "VirtualFree": 12, "CreateThread": 24, "SuspendThread": 4, "GetCurrentThreadId": 0, "OpenThread": 12}})


def order(work, bits, name="order"):
    """windows_display_order.c, or another one that needs as little: ranges, events, opened"""
    source = SOURCE.with_name(f"windows_display_{name}.c")
    calls = re.findall(r"CALL\((\w+)\)", source.read_text().split("__declspec(dllimport) void")[0])
    calls.remove("name")
    return link(work, bits, source, f"{name}{bits}", {
        "gdi32": {f"D3DKMT{c}": 4 for c in calls}, "kernel32": {
            "ExitProcess": 4, "Sleep": 4, "WaitForSingleObject": 8, "CloseHandle": 4, "DuplicateHandle": 28,
            "GetCurrentProcess": 0, "CreateEventA": 16, "CreateMutexA": 12, "GetCommandLineA": 0,
            "GetTickCount": 0, "CreateThread": 24}})


def link(work, bits, source, name, functions, *options):
    """A program without a runtime. `functions`: for each library the names and the bytes of their arguments"""
    target, machine, dlltool = {64: ("x86_64", "x64", "i386:x86-64"), 32: ("i686", "x86", "i386")}[bits]
    libraries = []
    for module, exports in functions.items():
        about, library = work / f"{name}-{module}.def", work / f"{name}-{module}.lib"
        about.write_text(f"LIBRARY {module}.dll\nEXPORTS\n" + "".join(f"{n}{'' if bits == 64 else f'@{b}'}\n" for n, b in exports.items()))
        subprocess.run(["llvm-dlltool", "-m", dlltool, "-k", "-d", about, "-l", library], check=True)
        libraries.append(library)
    program, code = work / f"{name}.exe", work / f"{name}.obj"
    subprocess.run(["clang", f"--target={target}-pc-windows-msvc", "-Os", "-ffreestanding", "-fno-stack-protector",
                    "-fno-strict-aliasing", "-Wall", "-Wextra", "-Werror", *options, "-c", source, "-o", code], check=True)
    subprocess.run(["lld-link", f"/machine:{machine}", "/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console",
                    f"/out:{program}", code, *libraries], check=True)
    return program


def build(work, bits, *options):
    """The program, and for its libraries only what it calls"""
    calls = re.findall(r"CALL\((\w+)\)", SOURCE.read_text().split("__declspec(dllimport) void")[0])
    calls.remove("name")
    return link(work, bits, SOURCE, f"work{bits}", {
        "gdi32": {f"D3DKMT{c}": 4 for c in calls},
        "kernel32": {"ExitProcess": 4, "VirtualAlloc": 16, "VirtualFree": 12, "QueryPerformanceCounter": 4,
                     "QueryPerformanceFrequency": 4, "GetStdHandle": 4, "WriteFile": 20}}, *options)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--disk", type=Path, required=True)
    parser.add_argument("--driver", type=Path, required=True, help="gpusim.sys")
    parser.add_argument("--escape-kernel", type=Path, help="ELF file of the same kernel with the feature display-escape-test")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--show", action="store_true", help="open a window for the guest")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    disk = args.disk.resolve(strict=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)

    def adjust(command):
        if args.show:
            command[command.index("-display") + 1] = "gtk"
        return command + ["-name", "anyOS-DirectX"] + display.CARD
    args.adjust_qemu = adjust

    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        work = Path(tmp)
        guest_disk = work / "guest.qcow2"
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", disk, guest_disk], check=True)
        files = [(build(work, bits), f"/System/bin/work{bits}.exe") for bits in (64, 32)]
        files += display.package(work, args.driver, hashlib.sha256(args.driver.read_bytes()).hexdigest())
        if args.escape_kernel:
            kernel = work / "kernel.bin"
            subprocess.run(["objcopy", "-O", "binary", args.escape_kernel, kernel], check=True)
            files.append((kernel, "/System/kernel.bin"))
        inject(disk, guest_disk, files)
        if args.escape_kernel:
            inject_esp_kernel(disk, guest_disk, kernel)
        with boot(args, guest_disk, fresh=True) as guest:
            guest.offset = 0
            guest.wait(b"NT display: engine started", 30)
            guest.command("wxe setup", expected_status=0)
            results = [(bits, guest.command(f"wxe run /system/bin/work{bits}.exe")) for bits in (64, 32, 64)]
    wanted = b"77" if args.escape_kernel else b"0"
    for number, (bits, output) in enumerate(results):
        (args.output / f"run{number}-{bits}.log").write_bytes(output)
        codes = re.findall(rb"wxe run: process \d+ exited with (\d+)\b", output)
        check(codes == [wanted], f"run {number}, PE{bits}: expected exit {wanted.decode()}, got {codes}. The code is the number of the failed check")
        print(f"PASS PE{bits}")
    log = (args.output / "verify.log").read_bytes()
    for text in (b"NT driver: exception", b"abandon"):
        check(text not in log, f"unexpected {text.decode()}")


if __name__ == "__main__":
    main()
