#!/usr/bin/env python3
"""Install a macOS application by double-clicking its disk image.

English, 1024x768, ordinary user. --dmg is a local image of Rectangle.
"""
import os
from pathlib import Path
import subprocess
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/window")
from common_base import DISK, ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from qmp_mouse import pointer
from run import check


def exercise(guest, socket):
    guest.open_terminal()
    guest.enter("/applications/finder.app/finder /check")
    guest.wait(rb"first_present tid=.*size=884x552", 45)
    time.sleep(2)
    with pointer(guest, socket) as mouse:
        def click(x, y, count=1):
            mouse((x, y), *(["left-down", "left-up"] * count), (804, 410))
            time.sleep(.8)

        guest.screenshot("folder")
        click(383, 256, 2)
        guest.wait(rb"MXE_IMAGE_STOP the image is damaged", 60)
        guest.screenshot("damaged")
        click(*PRIMARY)
        click(383, 224, 2)
        guest.wait(rb"MXE_IMAGE_CONFIRM", 60)
        guest.screenshot("confirm")
        click(*SECOND)
        guest.wait(rb"MXE_IMAGE_CANCEL", 15)
        check(b"/Applications/.mxe-" not in guest.log.read_bytes(), "written before consent")
        click(383, 224, 2)
        guest.wait(rb"MXE_IMAGE_CONFIRM", 60)
        time.sleep(.6)
        click(*PRIMARY)
        time.sleep(2)
        guest.screenshot("approval")
        click(*APPROVE)
        guest.wait(rb"MXE_IMAGE_SAVED", 90)
        guest.screenshot("installed")
        click(*SECOND)
        # What the installed application says if it cannot run.
        click(84, 120)  # closes the Finder, the terminal is below
        guest.screenshot("terminal")
        guest.enter("open /Applications/Rectangle.app")
        guest.wait(rb"first_present tid=\d+ win=\d+ size=400x494", 30)
        guest.screenshot("permission")
        click(*ALLOW)
        guest.wait(rb"MXE_LAUNCH_FAILED \d+ Rectangle", 60)
        guest.wait(rb"first_present tid=\d+ win=\d+ size=480x360", 30)
        guest.screenshot("launch")
        click(*PRIMARY)
    print("PASS double click, damaged image, cancel, install, start")


# The window is 480x360 and centred by the desktop.
PRIMARY = (690, 554)
SECOND = (564, 554)
ALLOW = (640, 610)
APPROVE = (620, 505)  # the question for an administrator
PARTS = {"host": "/System/mxe/bin/mxe-host", "command": "/System/bin/mxe",
         "finder": "/Applications/Finder.app/Finder"}


def main():
    cli = parser()
    cli.add_argument("--dmg", type=Path, required=True)
    for name in PARTS:
        cli.add_argument(f"--{name}", type=Path, help="replaces the file of the base")
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    args = cli.parse_args()
    base = args.base.resolve(strict=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    data = bytearray(args.dmg.read_bytes())
    data[len(data) // 3] ^= 0x10
    bad = args.output / "Damaged.dmg"
    bad.write_bytes(data)
    disk = args.output / "test.qcow2"
    overlay(base, disk, [
        *((getattr(args, name).resolve(strict=True), place) for name, place in PARTS.items() if getattr(args, name)),
        (args.dmg.resolve(strict=True), "/check/An App.dmg"), (bad, "/check/Damaged.dmg")])
    if args.kernel:
        flat = args.output / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        inject_esp_kernel(base / DISK, disk, flat)
    socket = str(args.output / "q")
    with boot(args, disk, fresh=True, qmp=socket, cpus=2, online=False, standard_user=True) as guest:
        exercise(guest, socket)


if __name__ == "__main__":
    main()
