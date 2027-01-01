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
import time

import axe_graphics
import axe_guest
from linux_gui import boot
from overlay_files import inject, inject_esp_kernel
from run import check

MACOS = "/Users/Shared/anyos-test"
ORBIT = "/System/var/lxe/rootfs/opt/axe/tree/system/app/Orbit/Orbit.apk"
FOLDER = "/System/var/wxe/drive_c/anyos-test/"


def workers(guest):
    """How many the service has started. It replaces each one that a program takes."""
    time.sleep(3)
    return guest.log.read_bytes().count(b"wxe spawn: '/System/bin/graphics-service.exe'")


def check_metal(output, as_card):
    """Match the Vulkan entry in the host to the Metal device used by the program."""
    devices = re.findall(rb'MXE Metal: (Venus|local) device "([^"\r\n]+)"', output)
    check(len(devices) == 1, "Metal: expected one device report from mxe-host (MXE_METAL=trace)")
    route, name = devices[0]
    if as_card:
        wrapped = re.fullmatch(rb"Virtio-GPU Venus \((.+)\)", name)
        check(route == b"Venus" and wrapped, "Metal: expected the card through Venus")
        name = wrapped[1]
    else:
        check(route == b"local", "Metal: expected local fallback without a card")
    check(name in output.splitlines(), "Metal: program did not report the same device")
    # metal.m checks both rendered pixels and the results of compute kernels.
    result = re.search(rb"(?m)^(\d+) checks, 0 failures\r?$", output)
    check(result and int(result[1]) >= 156, "Metal: incomplete test or failures")
    print("PASS Metal", route.decode(), name.decode(errors="replace"), result[1].decode(), "checks")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("disk", "service", "driver", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--native", type=Path, help="native probe (omit both probes for Android alone)")
    parser.add_argument("--linux", type=Path, help="Linux probe")
    parser.add_argument("--direct3d", type=Path, action="append", default=[], metavar="PROGRAM",
                        help="tests/graphics/windows_d3d11_card.c, for 64 or 32 bits")
    parser.add_argument("--windows", type=Path, metavar="PROGRAM",
                        help="tests/graphics/vulkan_probe/build-windows.sh: uses the driver itself, without the service")
    parser.add_argument("--macos", type=Path, metavar="DIR", help="with --as-card test Venus, otherwise local fallback. "
                        "DIR contains metal, test.metallib and a trace-enabled (MXE_METAL=trace) "
                        "mxe-host for an image built without ANYOS_MXE_OPENGL")
    parser.add_argument("--android", type=Path, metavar="APK", help="on an image with AXE, defaults to a processor driver: "
                        "tests/graphics/vulkan_probe/build-android.sh")
    parser.add_argument("--android-venus", type=Path, help="replace vulkan.venus.so in the Android test overlay")
    parser.add_argument("--as-card", type=Path, metavar="DLL",
                        help="windows_vulkan_as_card.c: --driver claims to be a card, so 64-bit Direct3D takes it as well")
    parser.add_argument("--wxe", type=Path, help="WXE with graphics worker support for an older image")
    parser.add_argument("--kernel", type=Path, help="instead of the one in the image")
    parser.add_argument("--broken", action="store_true", help="a driver that does not load: the processor has to step in")
    parser.add_argument("--show", action="store_true", help="open a window for the guest")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    if args.as_card and args.broken:
        parser.error("--as-card and --broken select different drivers")
    if args.android_venus and not args.android:
        parser.error("--android-venus needs --android")
    if not (args.native and args.linux) and (not args.android or args.native or args.linux or
                                             args.macos or args.windows or args.direct3d):
        parser.error("supply both --native and --linux unless testing Android alone")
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
            (running, "/System/Drivers/nt.model"),
        ]
        if args.wxe:
            files.append((args.wxe, "/System/bin/wxe"))
        if args.native:
            files += [(args.native, "/System/bin/probe-native"), (args.linux, "/System/bin/probe-linux")]
        if args.as_card:
            files[1:2] = [(args.as_card, FOLDER + "driver.dll"), (args.driver, FOLDER + "real.dll")]
        if args.windows:
            files.append((args.windows, "/System/bin/probe64.exe"))
        if args.macos:
            files += [(args.macos / name, f"{MACOS}/{name}") for name in ("metal", "test.metallib")]
            if (args.macos / "mxe-host").exists():
                files.append((args.macos / "mxe-host", "/System/mxe/bin/mxe-host"))
        if args.android:
            files.append((args.android, f"{MACOS}/probe.apk"))
        if args.android_venus:
            files.append((args.android_venus, f"{MACOS}/vulkan.venus.so"))
        files += [(program, f"/System/bin/d3d{i}.exe") for i, program in enumerate(args.direct3d)]
        if args.kernel:
            flat = work / "kernel.bin"
            subprocess.run(["objcopy", "-O", "binary", args.kernel.resolve(strict=True), flat], check=True)
            files.append((flat, "/System/kernel.bin"))
        inject(disk, guest_disk, files)
        if args.kernel:
            inject_esp_kernel(disk, guest_disk, flat)
        socket = str(work / "q")
        with boot(args, guest_disk, fresh=True, qmp=socket) as guest:
            guest.command("wxe setup", expected_status=0)
            # Boot refreshes nt.running from real cards. Install the fixture only afterwards.
            guest.command("cp /System/Drivers/nt.model /System/Drivers/nt.running", expected_status=0)
            guest.command("chmod 600 /System/Drivers/nt.running", expected_status=0)
            results = []
            probes = (
                ("native", "/System/bin/probe-native 20"),
                ("linux", "lxe run /System/bin/probe-linux 20"),
                ("native again", "/System/bin/probe-native 20"),
            )
            for name, line in probes if args.native else ():
                # A native program leaves no line about its end.
                guest.enter(line)
                results.append((name, guest.wait(rb"PROBE (PASS|FAIL)[^\r\n]*", 60)))
                time.sleep(1)
            if args.windows and not args.broken:
                guest.command("wxe run /system/bin/probe64.exe c:/anyos-test/driver.dll 20", expected_status=0)
            if not args.broken:
                # The service runs, but it has not started this program.
                guest.command("wxe run /system/bin/graphics-service.exe /work 0 c:/anyos-test/driver.json", expected_status=1)
            drawn = [(p.stem, guest.command(f"wxe run /system/bin/d3d{i}.exe", expected_status=0)) for i, p in enumerate(args.direct3d)]
            if args.macos:
                if args.as_card:
                    before = workers(guest)
                guest.enter("export MXE_METAL=trace")
                output = guest.command(f"mxe run {MACOS}/metal {MACOS}/test.metallib", 180, expected_status=0)
                (args.output / "macos.log").write_bytes(output)
                if args.as_card:
                    check(workers(guest) > before, "Metal: no worker of the Windows graphics service")
                check_metal(output, args.as_card is not None)
            if args.android:
                # The first start unpacks Android. Orbit itself draws with the processor.
                axe_guest.play(guest, socket)
                if args.android_venus:
                    vendor = "/System/var/lxe/rootfs/opt/axe/tree/vendor/lib64/hw"
                    guest.command(f"cp {MACOS}/vulkan.venus.so {vendor}/vulkan.venus.so", 30, expected_status=0)
                guest.command(f"cp {MACOS}/probe.apk {ORBIT}", 30, expected_status=0)
                before = workers(guest)
                guest.enter("axe play")
                output = guest.wait(rb"AXE_WINDOW_CLOSED -?\d+\s", 120)
                (args.output / "android.log").write_bytes(output)
                renderer, device = axe_graphics.verify(output, local=not args.as_card, spawned=workers(guest) - before)
    log = (args.output / "verify.log").read_bytes()
    check(b"Graphics service: starts with the Windows driver" in log, "the service for Windows was not started")
    check((b"the Windows driver does not work" in log) == args.broken, "wrong service in use")
    check(args.broken or b"graphics service: no worker" in log, "a program of somebody else became a worker")
    if args.android:
        axe_graphics.verify_startup(log, broken=args.broken, cpu=not (args.as_card or args.broken))
        print("PASS Android GLES on", renderer, "and Vulkan on", device)
    for name, output in results:
        (args.output / f"{name.replace(' ', '-')}.log").write_bytes(output)
        check(b"PROBE PASS" in output, f"{name}: no correct picture")
        device = re.search(rb'PROBE device "([^"\r\n]+)"', output)
        print(f"PASS {name} on {device[1].decode() if device else 'an unnamed device'}")
    for name, output in drawn:
        (args.output / f"{name}.log").write_bytes(output)
        check(b"D3D11CARD PASS" in output, f"{name}: Direct3D 11 has drawn nothing correct")
        device = re.search(rb'D3D11CARD default: [^\r\n]*?"([^"\r\n]+)"', output)
        name_of = device[1].decode() if device else "an unnamed device"
        # A 64-bit program only leaves its own renderer for a card.
        check("Venus" in name_of or not args.as_card, f"{name}: not through the service but on {name_of}")
        print(f"PASS {name} on {name_of}")


if __name__ == "__main__":
    main()
