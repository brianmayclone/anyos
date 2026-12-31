#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Programs of other systems draw with a Vulkan driver that is made for Windows (#3105).

    python3 tests/compat/windows_graphics_service.py --disk IMAGE --service graphics-service.exe \\
        --driver vulkan.dll --native PROGRAM --linux PROGRAM --output DIR

--driver is a Vulkan driver for the processor, by default the one of the image, see
docs/graphics-api.md. PROGRAM is tests/graphics/vulkan_probe, which computes, draws a
triangle and compares all numbers and pixels. Takes the UEFI image of a build and leaves
it unchanged. Needs FATtools, see overlay_files.py. This says nothing about a real card.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tempfile

from linux_gui import boot
from overlay_files import inject
from run import check

FOLDER = "/System/var/wxe/drive_c/anyos-test/"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("disk", "service", "driver", "native", "linux", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--kernel", type=Path, help="instead of the one in the image")
    parser.add_argument("--broken", action="store_true", help="a driver that does not load: the processor has to step in")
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
        guest_disk = work / "guest.qcow2"
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", disk, guest_disk], check=True)
        about, running, broken = work / "driver.json", work / "nt.running", work / "broken.dll"
        about.write_text(json.dumps({"file_format_version": "1.0.0", "ICD": {"library_path": ".\\driver.dll", "api_version": "1.3.0"}}))
        running.write_text("name=test\nvulkan=C:\\anyos-test\\driver.json\n")
        broken.write_bytes(b"MZ, but nothing else")
        files = [
            (args.service, "/System/bin/graphics-service.exe"),
            (broken if args.broken else args.driver, FOLDER + "driver.dll"),
            (about, FOLDER + "driver.json"),
            (running, "/System/Drivers/nt.running"),
            (args.native, "/System/bin/probe-native"),
            (args.linux, "/System/bin/probe-linux"),
        ]
        inject(disk, guest_disk, files)
        with boot(args, guest_disk, fresh=True) as guest:
            guest.command("wxe setup", expected_status=0)
            results = [(name, guest.command(line, 120)) for name, line in (
                ("native", "/System/bin/probe-native 20"),
                ("linux", "lxe run /System/bin/probe-linux 20"),
                ("native again", "/System/bin/probe-native 20"),
            )]
    log = (args.output / "verify.log").read_bytes()
    check(b"Graphics service: starts with the Windows driver" in log, "the service for Windows was not started")
    check((b"the Windows driver does not work" in log) == args.broken, "wrong service in use")
    for name, output in results:
        (args.output / f"{name.replace(' ', '-')}.log").write_bytes(output)
        check(re.search(rb"^PROBE PASS\s*$", output, re.M), f"{name}: no correct picture")
        device = re.search(rb'PROBE device "([^"\r\n]+)"', output)
        print(f"PASS {name} on {device[1].decode() if device else 'an unnamed device'}")


if __name__ == "__main__":
    main()
