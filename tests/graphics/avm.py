#!/usr/bin/env python3
"""The AVM window on a disposable 1024x768 desktop with nested AMD-V or VT-x.

Every run starts from a fresh image and brings its small test systems on a
second disk. They are built with NASM, xorriso and the mkimage of the build.
The default run creates, edits, installs, starts and removes machines.
--kernel VMLINUZ also starts that Linux kernel without an installation.
--download uses the network to cancel and restart a download of Ubuntu.
"""
import argparse
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests"))
from compat.desktop import desktop, options


FILES = "/Volumes/disk1p1/"

# Places in the window of AVM on a 1024x768 desktop.
SYSTEMS = {name: (600, 203 + 60 * i) for i, name in
           enumerate(("windows", "linux", "debian", "other", "kernel"))}
CONFIRM = (676, 447)    # In the dialog before a loss. Enter does not confirm it.
WELCOME = (628, 533)
NEW = (158, 666)
PRIMARY = (902, 666)   # Create, Save, Download
SECONDARY = (787, 666)  # Back, Cancel
START = (902, 146)     # Start, Open
EDIT = (774, 146)
REMOVE = (370, 666)
NAME = (700, 237)
MEDIUM = (650, 325)
LIST, TEXT, KEYS, FULL, POWER = ((x, 80) for x in (798, 862, 894, 926, 958))


def machine(number):
    return 158, 171 + 48 * number


def write(guest, text):
    for char in text:
        guest.key("shift-" + char.lower() if char.isupper()
                  else {".": "dot", "/": "shift-7", " ": "spc", "z": "y", "y": "z"}.get(char, char))
    time.sleep(.65)


def fill(guest, click, place, text):
    click(*place)
    guest.key("ctrl-a")
    write(guest, text)


def open_app(guest):
    write(guest, "/Applications/AVM.app")
    guest.key("ret")
    ready = guest.wait(rb"\[permdialog\] entering event loop|avmmanager: ui ready", 20)
    if b"permdialog" in ready:
        guest.screenshot("permissions")
        guest.key("ret")
    guest.wait(rb"avmmanager: Probe exited 0", 25)
    time.sleep(.8)


def choose_system(click, kind, start=NEW):
    click(*start)
    time.sleep(.5)
    click(*SYSTEMS[kind])
    time.sleep(.5)


def saved(guest, count):
    guest.wait(rb"avmmanager: library saved, %d machines" % count, 15)
    time.sleep(.6)


def download_form(guest, click, filename, volume="/Volumes/disk1"):
    # The line below the medium belongs to systems with a known source.
    click(866, 370)
    time.sleep(.5)
    fill(guest, click, (650, 225), volume)
    fill(guest, click, (700, 270), filename)


def installers(guest, click):
    choose_system(click, "linux")
    for count, minimum in enumerate((28 << 20, 4 << 20), 1):
        download_form(guest, click, "linux.iso", "/Volumes/disk2")
        guest.screenshot(f"ready-{count}")
        click(*PRIMARY)
        while True:
            result = guest.wait(rb"media\.part size=\d+", 60)
            match = re.search(rb"media\.part size=(\d+)", result)
            if int(match.group(1)) >= minimum:
                guest.screenshot(f"progress-{count}")
                click(*SECONDARY)
                break
        # The app returns to the form of the machine.
        guest.wait(rb"avmmanager: Fetch exited 1", 90)
        time.sleep(1)
    click(*SECONDARY)
    click(*PRIMARY)


def power_off(guest, click):
    click(*POWER)
    time.sleep(.5)
    guest.screenshot("power")
    click(*CONFIRM)
    guest.wait(rb"avmmanager: Guest exited [03]", 25)
    time.sleep(.6)


def remove(guest, click, number, left):
    click(*machine(number))
    click(*REMOVE)
    time.sleep(.5)
    guest.screenshot("remove")
    click(*CONFIRM)
    saved(guest, left)


def lit(guest, name, row):
    """Bright pixels in a text row of the 640x400 test system. The picture
    fills the width of the window."""
    guest.screenshot(name)
    with Image.open(guest.log.with_name(f"guest-{name}.png")) as frame:
        top = 101 + row * 23.5
        part = frame.convert("L").crop((42, round(top) + 2, 982, round(top + 23.5) - 2))
        return sum(part.histogram()[128:])


def shown(guest, name, row, timeout=10):
    deadline = time.monotonic() + timeout
    while lit(guest, name, row) < 150:
        assert time.monotonic() < deadline, f"{name} missing in {guest.log.parent}"
        time.sleep(.5)


def input_while_starting(guest, click):
    """Keys and pointer reach the worker before and while it sets up."""
    for wait in (0, .1, .3, .6):
        click(*START)
        time.sleep(wait)
        for i in range(4):
            click(420 + 40 * i, 380)
            guest.key("a")
        result = guest.wait(rb"avmmanager: Guest exited \d+", 60)
        assert b"Guest exited 0" in result, f"input after {wait} s"
        time.sleep(.6)


def keyboard_and_pointer(guest, click):
    """The system of avm_input.asm answers each kind of input in its own row."""
    choose_system(click, "other")
    fill(guest, click, NAME, "Input")
    click(840, 548)  # The size of the disk, whose last entry is a file
    guest.key("end")
    guest.key("ret")
    time.sleep(.5)
    fill(guest, click, (650, 593), FILES + "key.img")
    guest.screenshot("input-form")
    click(*PRIMARY)
    saved(guest, 2)
    click(*START)
    guest.wait(rb"avmmanager: guest display ready", 40)
    shown(guest, "input-ready", 3, 40)
    for name, row in (("key", 4), ("pointer", 5), ("tab", 6), ("space", 7), ("cad", 8)):
        assert lit(guest, "input-ready", row) < 150, f"row of {name} not empty"
    click(410, 380)
    shown(guest, "pointer", 5)
    guest.key("a")
    shown(guest, "key", 4)
    # Tab and Space belong to the guest and must not reach a button of AVM.
    guest.key("tab")
    shown(guest, "tab", 6)
    guest.key("spc")
    shown(guest, "space", 7)
    click(*TEXT)
    guest.screenshot("text")
    click(926, 80)  # The button that returns to the picture
    click(*KEYS)
    time.sleep(.5)
    guest.screenshot("keyboard")
    click(868, 112)
    shown(guest, "cad", 8)
    power_off(guest, click)
    remove(guest, click, 1, 1)
    # Repeated keys after a removal must never confirm another removal.
    guest.key("spc")
    time.sleep(4)
    guest.screenshot("after-remove")
    assert b"library saved, 0 machines" not in guest.log.read_bytes()


def exercise(guest, click, args):
    open_app(guest)
    guest.screenshot("welcome")
    # A missing medium must not leave a disk or a machine behind.
    choose_system(click, "windows", WELCOME)
    fill(guest, click, NAME, "Setup")
    click(*PRIMARY)
    time.sleep(.5)
    guest.screenshot("missing-medium")
    assert b"library saved" not in guest.log.read_bytes()
    # Windows has a line for the download below the medium.
    fill(guest, click, MEDIUM, FILES + "avm.iso")
    click(*PRIMARY)
    saved(guest, 1)
    guest.screenshot("overview")
    click(56, 80)
    time.sleep(1)
    open_app(guest)
    guest.screenshot("reopened")

    # The test installer needs a second disk.
    click(*EDIT)
    time.sleep(.5)
    guest.screenshot("settings")
    click(889, 494)  # New…
    time.sleep(.5)
    guest.screenshot("new-disk")
    click(*PRIMARY)
    time.sleep(1)
    guest.screenshot("two-disks")
    click(*PRIMARY)
    saved(guest, 1)
    # It writes both disks and restarts. The installed system checks them and
    # turns the machine off, which has to be remembered for the next start.
    click(*START)
    guest.wait(rb"avmmanager: Guest exited 3", 90)
    saved(guest, 1)
    guest.screenshot("installed")
    click(*START)
    guest.wait(rb"avmmanager: Guest exited 0", 60)
    time.sleep(.6)
    guest.screenshot("started-from-disk")

    input_while_starting(guest, click)
    keyboard_and_pointer(guest, click)

    if args.kernel:
        choose_system(click, "kernel")
        fill(guest, click, NAME, "Kernel")
        fill(guest, click, MEDIUM, FILES + "vmlinuz")
        click(*PRIMARY)
        saved(guest, 2)
        click(*START)
        time.sleep(12)
        assert lit(guest, "kernel", 8) > 150, "no text of the kernel"
        if b"avmmanager: Guest exited" not in guest.log.read_bytes()[-400:]:
            power_off(guest, click)

    if args.download:
        installers(guest, click)
    click(56, 80)
    time.sleep(1)
    guest.command("sync")


def test_systems(work, kernel):
    """A small exFAT disk with the test systems."""
    files = work / "files"
    command = ["bash", ROOT / "tests/compat/avm/fixtures.sh", files]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    subprocess.run(["nasm", "-f", "bin", ROOT / "tests/graphics/avm_input.asm",
                    "-o", files / "key.img"], check=True)
    if kernel:
        shutil.copyfile(kernel, files / "vmlinuz")
    disk = work / "files.img"
    subprocess.run([ROOT / "build/buildsystem/mkimage", "--arm64", "--output", disk, "--image-size",
                    "256", "--sysroot", files, "--reset"], check=True, stdout=subprocess.DEVNULL)
    return disk


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/avm-manager")
    parser.add_argument("--kernel", type=Path)
    parser.add_argument("--download", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        disks = [test_systems(Path(work), args.kernel)]
        if args.download:
            volume = Path(work) / "media.img"
            with volume.open("xb") as f:
                f.truncate(8 << 30)
            subprocess.run(["mkfs.exfat", "-L", "AVM", volume], check=True)
            disks.append(volume)
        drives = [f"if=none,id=data{i},format=raw,file={disk}" for i, disk in enumerate(disks, 1)]
        devices = [f"ide-hd,drive=data{i},bus=ahci0.{i}" for i in range(1, len(disks) + 1)]
        with desktop(args, network=args.download, memory_mib=6144, extra_drives=drives,
                     extra_devices=devices) as (guest, mouse):
            exercise(guest, mouse.drag, args)
        if args.download:
            result = subprocess.check_output(["fsck.exfat", "-n", volume], text=True)
            assert "directories 1, files 0" in result, result
    print("AVM control center passed")


if __name__ == "__main__":
    main()
