#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""First start of a maker's unmodified display driver on a real card in a VM.

    python3 tests/drivers/nt/card.py --driver FILE.sys --kernel KERNEL.elf --output DIR \\
        --card 0000:01:00.0 [--limit 90] [--machine q35] [--look | --trace] [--dry]

The card must already belong to vfio-pci. This script never binds or unbinds a
card, never loads or unloads a driver of the host and needs no rights of root.
The guest runs from an overlay that is deleted afterwards. The desktop of the
guest stays on QEMU's own card. The order for the driver is good for one start.

With --vulkan a program computes and draws through the Vulkan driver of the package,
see tests/graphics/vulkan_probe/build-windows.sh. It needs --disk, the UEFI image
of the same build as the kernel. If that works and --service is given, a native
program does the same through the graphics service, see docs/graphics-api.md.

The steps are read from the serial log. "Started" is not "shows a picture".
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import threading
import time

import display
from display import DISK, inject_esp_kernel, linux_gui, overlay
from overlay_files import inject

STEPS = [
    ("loaded", b": loaded at "),
    ("registered", b"registered with version"),
    ("started", b"NT display: started, "),
    ("engine", b"NT display: engine started, "),
    ("first work done", b"NT display: the card has finished its first work"),
    ("picture read back right", b"NT display: the card draws, proven"),
]
ENDS = [b"DriverEntry failed", b"NT display: stopped", b"NT driver: exception", b"abandon", b"starting the device",
        b"adding the device", b"PANIC", b"FATAL: ", b"panicked", b"is not the one that was ordered", b"order for a start ignored",
        b"NT display: no 3D with this card", b"did not finish its first work", b"NT display: no picture from the card",
        b"NT display: the card draws"]
SLOT = 8
VIRTUAL = (0x1af4, 0x1050, 0x1af4, 0x1100, 1)


C_DRIVE, VULKAN = "/System/var/wxe/drive_c/", "anyos-card"


class Guest(display.Guest):
    programs = False

    def login(self, *args, **options):
        """The driver starts before the login, and without programs only the log counts."""
        if self.programs:
            threading.Thread(target=self.watch, daemon=True).start()
            super().login(*args, **options)

    def watch(self):
        """Without the card there is nothing to wait for, so a failure ends the VM."""
        while self.process.poll() is None:
            text = self.log.read_bytes()
            if any(e in text for e in ENDS[:-1]):
                time.sleep(4)
                self.process.terminate()
                return
            time.sleep(1)

    def open_terminal(self):
        if self.programs:
            super(display.Guest, self).open_terminal()


def draw(guest, args, end):
    """Vulkan of the package, first alone and then for all programs. Returns what they said."""
    said = []

    def show(output):
        said.extend(l.strip().decode(errors="replace") for l in output.splitlines() if b"PROBE " in l)

    left = lambda: max(5, end - time.monotonic())
    guest.offset = 0
    ready = b"NT display: engine started"
    if ready not in guest.wait(b"|".join([ready, *ENDS]), left()):
        return ["PROBE not started, the card takes no work"]
    guest.command("wxe setup", left())
    guest.offset = guest.log.stat().st_size
    guest.enter(f"wxe run /system/bin/probe64.exe c:/{VULKAN}/{args.vulkan_driver.name} 5")
    output = guest.wait(rb"PROBE PASS|PROBE FAIL[^\r\n]*|wxe run: process \d+ exited with \d+", left())
    show(output)
    if b"PROBE PASS" in output and args.service:
        guest.enter("/System/bin/probe-native 5")
        show(guest.wait(rb"PROBE (?:PASS|FAIL)[^\r\n]*", left()))
    return said


linux_gui.Guest = Guest


def read(card, name):
    return int((Path("/sys/bus/pci/devices") / card / name).read_text(), 16)


def machine(command, args, memory):
    """The card at a fixed place of the guest, without its own start program"""
    command[command.index("-m") + 1] = str(memory)
    # Room for a memory window of 32 GiB
    command += ["-fw_cfg", "name=opt/ovmf/X-PciMmio64Mb,string=131072"]
    place = f"addr={SLOT}"
    if args.machine == "q35":
        command += ["-machine", "q35", "-device", f"pcie-root-port,id=slot8,chassis=1,slot=1,addr={SLOT}"]
        place = "bus=slot8,addr=0"
    if args.rehearse:
        return command + ["-device", f"virtio-gpu-pci,{place}"]
    return command + ["-device", f"vfio-pci,host={args.card},{place},rombar=0"]


def main():
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--driver", type=Path, required=True)
    cli.add_argument("--kernel", type=Path, required=True)
    cli.add_argument("--card", required=True, help="place of the card at the host, like 0000:01:00.0")
    cli.add_argument("--base", type=Path, default=display.REPO / "build/common-base/clean")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--limit", type=int, default=120, help="seconds from the start of the VM to its end")
    cli.add_argument("--memory", type=int, default=8192, help="MiB for the guest")
    cli.add_argument("--machine", choices=["pc", "q35"], default="pc")
    cli.add_argument("--bus", default="00", help="bus of the card in the guest, 01 or later with q35")
    cli.add_argument("--look", action="store_true", help="only ask about the card, give it no work, name all calls")
    cli.add_argument("--trace", action="store_true", help="name all calls of the driver, and give the card work")
    cli.add_argument("--package", type=Path, help="folder of the driver package with its INF file and its settings")
    cli.add_argument("--with", dest="extra", action="append", default=[], metavar="NAME",
                     help="further file of the package that the driver reads, may be repeated")
    cli.add_argument("--vulkan", type=Path, metavar="PROGRAM", help="let this program compute and draw")
    cli.add_argument("--vulkan-driver", type=Path, metavar="DLL", help="the Vulkan driver of the package")
    cli.add_argument("--beside", type=Path, action="append", default=[], metavar="DLL", help="what it needs in its folder")
    cli.add_argument("--service", type=Path, help="graphics-service.exe, with --native")
    cli.add_argument("--native", type=Path, help="tests/graphics/native_vulkan")
    cli.add_argument("--disk", type=Path, help="image in place of --base")
    cli.add_argument("--rehearse", action="store_true", help="a virtual card in place of the real one, tests this script")
    cli.add_argument("--dry", action="store_true", help="show the QEMU arguments for the card and stop")
    args = cli.parse_args()
    if args.vulkan and not (args.vulkan_driver and args.disk) or args.service and not args.native:
        cli.error("--vulkan needs --vulkan-driver and --disk, --service needs --native")
    if args.dry:
        print(" ".join(machine(["qemu-system-x86_64", "-m", "0"], args, args.memory)))
        return
    if not args.rehearse:
        owner = (Path("/sys/bus/pci/devices") / args.card / "driver").resolve().name
        linux_gui.check(owner == "vfio-pci", f"{args.card} belongs to {owner}, not to vfio-pci")
    work = args.output.resolve() / time.strftime("%H%M%S")
    work.mkdir(parents=True)
    flat = work / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    names = ("vendor", "device", "subsystem_vendor", "subsystem_device", "revision")
    ids = dict(zip(names, VIRTUAL)) if args.rehearse else {n: read(args.card, n) for n in names}
    package = work / "driver.conf"
    package.write_text(f"service=nvlddmkm\nimage={args.driver.name}\nclass=display\n"
                       f"match={ids['vendor']:04X}:{ids['device']:04X}\n")
    place = f"{args.bus}:{0 if args.machine == 'q35' else SLOT:02x}.0"
    order = work / "nt.display"
    order.write_text(f"{place} {ids['vendor']:04x}:{ids['device']:04x} "
                     f"{ids['subsystem_device']:04x}:{ids['subsystem_vendor']:04x} {ids['revision']:02x} "
                     f"{hashlib.sha256(args.driver.read_bytes()).hexdigest()}{' look' if args.look else ' trace' if args.trace else ''}\n")
    folder = f"/System/Drivers/nt/{ids['vendor']:04x}-{ids['device']:04x}/"
    disk = work / "vm.qcow2"
    files = [(order, "/System/Drivers/nt.display"), (flat, "/System/kernel.bin")]
    settings = [package]
    if args.package:
        settings = sorted(args.package.glob("*.inf")) + [args.package / name for name in args.extra]
        linux_gui.check(sum(f.suffix == ".inf" for f in settings) == 1, "the package needs exactly one INF file")
    files += [(f, folder + f.name) for f in [*settings, args.driver]]
    if args.vulkan:
        Guest.programs = True
        files += [(args.vulkan, "/System/bin/probe64.exe")]
        files += [(f, f"{C_DRIVE}{VULKAN}/{f.name}") for f in [args.vulkan_driver, *args.beside]]
        if args.service:
            about, running = work / "card.json", work / "nt.running"
            about.write_text(json.dumps({"file_format_version": "1.0.0", "ICD": {
                "library_path": f".\\{args.vulkan_driver.name}", "api_version": "1.3.0"}}))
            running.write_text(f"name=card\nvulkan=C:\\{VULKAN}\\card.json\n")
            files += [(about, f"{C_DRIVE}{VULKAN}/card.json"), (running, "/System/Drivers/nt.running"),
                      (args.service, "/System/bin/graphics-service.exe"), (args.native, "/System/bin/probe-native")]
    if args.disk:
        image = args.disk.resolve(strict=True)
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", image, disk], check=True)
        inject(image, disk, files)
    else:
        base = args.base.resolve(strict=True)
        image = base / DISK
        overlay(base, disk, files)
    inject_esp_kernel(image, disk, flat)
    boot = argparse.Namespace(output=work, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                              adjust_qemu=lambda c: machine(c, args, args.memory))
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = "WDDM/card"
    log = work / "verify.log"
    failed, said = None, []
    end = time.monotonic() + args.limit
    try:
        with linux_gui.boot(boot, disk, fresh=args.vulkan is not None) as guest:
            if args.vulkan:
                said = draw(guest, args, end)
                end = 0
            while time.monotonic() < end and guest.process.poll() is None:
                text = log.read_bytes()
                if any(e in text for e in ENDS):
                    time.sleep(3)
                    break
                time.sleep(1)
            guest.screenshot("desktop")
    except Exception as e:
        failed = e
    finally:
        disk.unlink(missing_ok=True)
        flat.unlink(missing_ok=True)
    text = log.read_bytes() if log.exists() else b""
    for line in text.splitlines():
        if b"NT d" in line:
            print("  ", line.decode(errors="replace"))
    for name, sign in STEPS:
        print(f"{name}: {'yes' if sign in text else 'NO'}")
    for sign in ENDS:
        if sign in text:
            print("end:", sign.decode())
    if args.vulkan:
        print(*(said or ["PROBE has said nothing"]), sep="\n")
    if failed:
        print("the VM ended early:", failed)
    print("log:", log)


if __name__ == "__main__":
    main()
