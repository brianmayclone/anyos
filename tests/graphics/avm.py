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


def write(guest, text):
    for char in text:
        guest.key("shift-" + char.lower() if char.isupper()
                  else {".": "dot", "/": "shift-7", " ": "spc", "z": "y", "y": "z"}.get(char, char))
    time.sleep(.65)


def open_app(guest):
    write(guest, "/Applications/AVM.app")
    guest.key("ret")
    ready = guest.wait(rb"\[permdialog\] entering event loop|avmmanager: ui ready", 20)
    if b"permdialog" in ready:
        guest.screenshot("permissions")
        guest.key("ret")
    guest.wait(rb"avmmanager: Probe exited 0", 25)
    time.sleep(.8)


def installers(guest, click):
    click(230, 515)
    for count, minimum in enumerate((28 << 20, 4 << 20), 1):
        click(469, 426)
        click(477, 364)
        guest.key("ctrl-a")
        write(guest, "/Volumes/disk1")
        click(465, 444)
        guest.key("ctrl-a")
        write(guest, "linux.iso")
        guest.screenshot(f"ready-{count}")
        click(832, 623)
        while True:
            result = guest.wait(rb"AVMFETCH (?:ERROR .+|DONE|PROGRESS \d+ \d+)", 120)
            match = re.search(rb"AVMFETCH PROGRESS (\d+)", result)
            assert match, result[-250:]
            if int(match.group(1)) >= minimum:
                guest.screenshot(f"progress-{count}")
                click(667, 621)
                break
        result = guest.wait(rb"avmmanager: Fetch exited 1", 90)
        assert b"Download cancelled." in result, result[-250:]
        time.sleep(.5)
    click(710, 625)


def exercise(guest, click, args):
    open_app(guest)
    guest.screenshot("choices")
    click(817, 622)
    status = guest.wait(rb"avmmanager: Test exited 0", 20)
    assert b"AVM TEST PASS" in status
    click(842, 623)
    if args.download:
        installers(guest, click)

    # Disk creation only writes two small AVMDISK1 headers to the snapshot.
    click(515, 516)
    click(841, 622)
    for y in (356, 433):
        click(746, y)
        click(837, 622)
    guest.screenshot("hardware")
    click(840, 621)
    guest.wait(rb"avmmanager: library saved, 1 machines", 15)
    click(103, 132)
    time.sleep(1)
    open_app(guest)
    guest.screenshot("reopened")
    # Editing a saved machine checks that ConfD returned both drive paths.
    click(174, 518)
    click(840, 621)
    guest.screenshot("reopened-hardware")
    click(840, 621)
    guest.wait(rb"avmmanager: library saved, 1 machines", 15)

    if args.input:
        click(819, 196)
        click(230, 515)
        click(837, 628)
        click(492, 283)
        click(442, 354)
        write(guest, "/key.img")
        click(841, 622)
        guest.wait(rb"avmmanager: library saved, 2 machines", 15)
        click(575, 518)
        guest.wait(rb"AVM input ready", 40)
        time.sleep(1)
        click(421, 410)
        guest.key("a")
        guest.wait(rb"AVM key pass", 10)
        # Tab must stay inside the guest, even when followed by a key
        # that would activate the next focusable host control.
        for key in ("tab", "shift-tab"):
            guest.key(key)
            guest.wait(rb"AVM tab pass", 10)
            guest.key("spc")
            guest.wait(rb"AVM space pass", 10)
        click(626, 439)
        status = guest.wait(rb"AVM mouse 09 00 00", 10)
        packets = re.findall(rb"AVM mouse 28 (..) (..)", status)
        # 205 x 29 desktop units at a 722x451 logical canvas correspond
        # to 182 x 26 guest pixels. The i8042 reports an inverted Y axis.
        dx = sum(int(x, 16) for x, _ in packets)
        dy = sum(256 - int(y, 16) for _, y in packets)
        assert abs(dx - 182) <= 2 and abs(dy - 26) <= 2, (dx, dy)
        guest.wait(rb"AVM mouse 08 00 00", 10)
        guest.screenshot("input")
        click(832, 178)
        guest.wait(rb"avmmanager: Guest exited 0", 20)
        click(834, 622)
        # Remove the temporary entry before exercising the ISO workflow.
        click(443, 518)
        click(182, 624)
        click(784, 472)
        guest.wait(rb"avmmanager: library saved, 1 machines", 15)

    if args.media:
        click(819, 196)
        click(230, 515)
        click(443, 369)
        write(guest, "/t.iso")
        click(837, 628)
        click(492, 283)
        click(841, 622)
        guest.wait(rb"avmmanager: library saved, 2 machines", 15)
        click(575, 518)
        guest.wait(rb"AVM MBR PASS", 60)
        time.sleep(1)
        guest.screenshot("firmware")
        click(832, 178)
        guest.wait(rb"avmmanager: Guest exited 0", 20)
        click(834, 622)

        click(819, 196)
        click(792, 518)
        click(443, 369)
        write(guest, "/vmlinuz")
        click(443, 443)
        write(guest, "/initrd")
        click(837, 628)
        click(841, 622)
        guest.wait(rb"avmmanager: library saved, 3 machines", 15)
        time.sleep(.5)
        guest.screenshot("library")
        click(844, 518)
        time.sleep(.5)
        guest.screenshot("kernel-start")
        guest.wait(rb"AVM LINUX PASS", 60)
        time.sleep(.5)
        guest.screenshot("linux")
        click(834, 622)
        guest.wait(rb"avmmanager: Guest exited 0", 20)
    click(103, 132)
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
