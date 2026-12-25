#!/usr/bin/env python3
"""AVM on a disposable 1024x768 guest desktop with nested AMD-V or VT-x.

Start from a fresh image. --media also expects /t.iso (El Torito serial
marker AVM MBR PASS), /vmlinuz and /initrd (marker AVM LINUX PASS).
--input boots /key.img assembled from tests/graphics/avm_input.asm.
The default run is offline. --download explicitly enables guest networking
to test cancelling and restarting Ubuntu on a disposable exFAT volume.
"""
import argparse
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options


# Places in the window of AVM on a 1024x768 desktop.
SYSTEMS = {name: (600, 203 + 60 * i) for i, name in
           enumerate(("windows", "linux", "debian", "other", "kernel"))}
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


def download_form(guest, click, filename):
    # The line below the medium belongs to systems with a known source.
    click(866, 370)
    time.sleep(.5)
    fill(guest, click, (650, 237), "/Volumes/disk1")
    fill(guest, click, (700, 282), filename)


def installers(guest, click):
    choose_system(click, "linux")
    for count, minimum in enumerate((28 << 20, 4 << 20), 1):
        download_form(guest, click, "linux.iso")
        guest.screenshot(f"ready-{count}")
        click(*PRIMARY)
        while True:
            result = guest.wait(rb"AVMFETCH (?:ERROR .+|DONE|PROGRESS \d+ \d+)", 120)
            match = re.search(rb"AVMFETCH PROGRESS (\d+)", result)
            assert match, result[-250:]
            if int(match.group(1)) >= minimum:
                guest.screenshot(f"progress-{count}")
                click(*SECONDARY)
                break
        result = guest.wait(rb"avmmanager: Fetch exited 1", 90)
        assert b"Download cancelled." in result, result[-250:]
        time.sleep(.5)
        click(*SECONDARY)
        time.sleep(.5)
    click(*SECONDARY)
    click(*PRIMARY)


def power_off(guest, click):
    click(*POWER)
    time.sleep(.5)
    guest.screenshot("power")
    guest.key("ret")
    guest.wait(rb"avmmanager: Guest exited 0", 25)
    time.sleep(.6)


def remove(guest, click, number, left):
    click(*machine(number))
    click(*REMOVE)
    time.sleep(.5)
    guest.screenshot("remove")
    guest.key("ret")
    saved(guest, left)


def exercise(guest, click, args):
    open_app(guest)
    guest.screenshot("welcome")
    if args.download:
        installers(guest, click)

    # A missing medium must not leave a disk or a machine behind.
    choose_system(click, "windows", WELCOME if not args.download else NEW)
    click(*PRIMARY)
    time.sleep(.5)
    guest.screenshot("missing-medium")
    assert b"library saved" not in guest.log.read_bytes()
    fill(guest, click, MEDIUM, args.medium)
    click(*PRIMARY)
    saved(guest, 1)
    guest.screenshot("machine")
    click(56, 80)
    time.sleep(1)
    open_app(guest)
    guest.screenshot("reopened")
    # Editing a saved machine checks that ConfD returned all values.
    click(*EDIT)
    time.sleep(.5)
    guest.screenshot("settings")
    click(*PRIMARY)
    saved(guest, 1)

    if args.input:
        choose_system(click, "other")
        fill(guest, click, NAME, "Input")
        fill(guest, click, MEDIUM, "/key.img")
        click(*PRIMARY)
        saved(guest, 2)
        click(*START)
        guest.wait(rb"AVM input ready", 40)
        time.sleep(1)
        click(410, 380)
        guest.key("a")
        guest.wait(rb"AVM key pass", 10)
        # Tab must stay inside the guest, even when followed by a key
        # that would activate the next focusable host control.
        for key in ("tab", "shift-tab"):
            guest.key(key)
            guest.wait(rb"AVM tab pass", 10)
            guest.key("spc")
            guest.wait(rb"AVM space pass", 10)
        click(615, 409)
        status = guest.wait(rb"AVM mouse 09 00 00", 10)
        packets = re.findall(rb"AVM mouse 28 (..) (..)", status)
        # The picture of 640x400 fills the width of 940 units. The i8042
        # reports an inverted Y axis.
        dx = sum(int(x, 16) for x, _ in packets)
        dy = sum(256 - int(y, 16) for _, y in packets)
        assert abs(dx - 205 * 640 / 940) <= 2 and abs(dy - 29 * 640 / 940) <= 2, (dx, dy)
        guest.wait(rb"AVM mouse 08 00 00", 10)
        guest.screenshot("input")
        click(*TEXT)
        guest.screenshot("text")
        click(*TEXT)
        click(*KEYS)
        time.sleep(.5)
        guest.screenshot("keyboard")
        assert b"AVM CAD pass" not in guest.log.read_bytes()
        click(868, 112)
        guest.wait(rb"AVM CAD pass", 10)
        power_off(guest, click)
        remove(guest, click, 1, 1)
        # Repeated keys after a removal must never confirm another removal.
        guest.key("spc")
        time.sleep(.5)
        assert b"library saved, 0 machines" not in guest.log.read_bytes()

    if args.media:
        choose_system(click, "other")
        fill(guest, click, NAME, "Firmware")
        fill(guest, click, MEDIUM, "/t.iso")
        click(*PRIMARY)
        saved(guest, 2)
        click(*START)
        guest.wait(rb"AVM MBR PASS", 60)
        time.sleep(1)
        guest.screenshot("firmware")
        power_off(guest, click)

        choose_system(click, "kernel")
        fill(guest, click, NAME, "Kernel")
        fill(guest, click, MEDIUM, "/vmlinuz")
        click(*PRIMARY)
        saved(guest, 3)
        click(*EDIT)
        time.sleep(.5)
        # The lines of the kernel are the last ones of the settings.
        for _ in range(4):
            guest.key("shift-tab")
        guest.screenshot("kernel-settings")
        click(*SECONDARY)
        remove(guest, click, 1, 2)
        guest.screenshot("library")
        # This click must select the second machine, not a stale hidden row.
        click(*machine(1))
        guest.screenshot("kernel")
    click(56, 80)
    time.sleep(1)
    guest.command("sync")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/avm-manager")
    parser.add_argument("--media", action="store_true")
    parser.add_argument("--input", action="store_true")
    parser.add_argument("--download", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        extra = {}
        if args.download:
            volume = Path(work) / "media.img"
            with volume.open("xb") as f:
                f.truncate(8 << 30)
            subprocess.run(["mkfs.exfat", "-L", "AVM", volume], check=True)
            extra["extra_drives"] = [f"if=none,id=data,format=raw,file={volume}"]
            extra["extra_devices"] = ["ide-hd,drive=data,bus=ahci0.1"]
        with desktop(args, network=args.download, memory_mib=3072, **extra) as (guest, mouse):
            exercise(guest, mouse.drag, args)
        if args.download:
            result = subprocess.check_output(["fsck.exfat", "-n", volume], text=True)
            assert "directories 1, files 0" in result, result
    print("AVM control center passed")


if __name__ == "__main__":
    main()
