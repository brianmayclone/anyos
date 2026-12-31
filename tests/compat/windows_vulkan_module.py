#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Load the 64-bit Vulkan driver of a card maker in WXE, without its card (#3105).

    python3 tests/compat/windows_vulkan_module.py --disk build/anyos-uefi.img --module nvoglv64.dll --output DIR

The module comes from the vendor's own package. It only enters a disposable
overlay, which is gone after the test. Loading says nothing about 3D.
"""
import argparse
from pathlib import Path
import re
import subprocess
import tempfile

from linux_gui import boot
from overlay_files import inject
from run import check

IMPORTS = "ExitProcess LoadLibraryA GetProcAddress GetLastError GetStdHandle WriteFile".split()


def build(work):
    (work / "kernel32.def").write_text("LIBRARY kernel32.dll\nEXPORTS\n" + "\n".join(IMPORTS) + "\n")
    source = Path(__file__).with_name("windows_vulkan_module.c")
    for command in (
        ["llvm-dlltool", "-m", "i386:x86-64", "-d", work / "kernel32.def", "-l", work / "kernel32.lib"],
        ["clang", "--target=x86_64-pc-windows-msvc", "-Os", "-ffreestanding", "-fno-stack-protector", "-Wall",
         "-Wextra", "-Werror", "-c", source, "-o", work / "probe.obj"],
        ["lld-link", "/machine:x64", "/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console",
         f"/out:{work / 'vkmodule.exe'}", work / "probe.obj", work / "kernel32.lib"],
    ):
        subprocess.run(command, check=True)
    return work / "vkmodule.exe"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--disk", type=Path, required=True)
    parser.add_argument("--module", type=Path, required=True)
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
        return command + ["-name", "anyOS-DirectX"]
    args.adjust_qemu = adjust

    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        work = Path(tmp)
        overlay = work / "guest.qcow2"
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", disk, overlay], check=True)
        inject(disk, overlay, [(build(work), "/System/bin/vkmodule.exe"),
                               (args.module.resolve(strict=True), "/System/bin/nvoglv64.dll")])
        with boot(args, overlay, fresh=True) as guest:
            guest.command("wxe setup", expected_status=0)
            output = guest.command("wxe run /system/bin/vkmodule.exe", 120)
    (args.output / "module.log").write_bytes(output)
    codes = re.findall(rb"wxe run: process \d+ exited with (\d+)\b", output)
    for line in re.findall(rb"^(?:load|loaded|negotiated|interface|instance|devices)[ a-z]*[0-9a-f]{8}", output, re.M):
        print("  ", line.decode())
    check(codes in ([b"77"], [b"78"]), f"expected exit 77 or 78, got {codes}, see windows_vulkan_module.c")
    print("PASS, exit", codes[0].decode())


if __name__ == "__main__":
    main()
