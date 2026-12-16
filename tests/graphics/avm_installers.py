#!/usr/bin/env python3
"""Boot a verified installer downloaded by tests/storage/avm_media.py.

Use --linux or --windows with the corresponding exFAT data.img. Runs
offline on disposable snapshots. No installation or license acceptance.
The Ubuntu check changes only the running GRUB console to expose the
kernel log. Both checks use the GUI's default CPU, RAM and disk settings.
"""
import argparse
from pathlib import Path
import sys
import time

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options
from compat.run import check
from graphics.avm import open_app, write
from storage.avm_media import IMAGES, verify


def wait_frame(guest, name, matches, timeout):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"guest-{name}.png")) as frame:
            if matches(frame.convert("RGB")):
                return
        log = guest.log.read_bytes()
        check(not any(text in log for text in
                      (b"AVM ERROR", b"VM stopped", b"KERNEL PANIC", b"Guest exited")),
              f"AVM stopped before {name}")
        time.sleep(1)
    raise TimeoutError(f"{name} missing in {guest.log.parent}")


def pixels(frame, box, color):
    cropped = frame.crop(box)
    return sum(count for count, rgb in cropped.getcolors(cropped.width * cropped.height)
               if rgb == color)


def ubuntu(guest):
    # The first entry in Ubuntu Desktop 26.04.1 is selected by default.
    wait_frame(guest, "grub", lambda f: pixels(
        f, (170, 281, 856, 300), (170, 170, 170)) > 8000, 25)
    guest.key("e")
    time.sleep(3)
    for key in ("down", "down", "down", "end"):
        guest.key(key)
    for _ in "--- quiet splash":
        guest.key("backspace")
    keys = {"=": "equal", ",": "comma", "S": "shift-s", " ": "spc", "-": "minus"}
    for c in "console=ttyS0,115200 apic=debug ---":
        guest.key(keys.get(c, c))
    guest.screenshot("console")
    guest.key("ctrl-x")
    result = guest.wait(rb"systemd\[1\]: systemd |Kernel panic|AVM ERROR|VM stopped|"
                        rb"Unable to find a medium|lost interrupt|No irq handler for", 300)
    for marker in (b"2 processors activated", b"[sda]", b"[sr0]", b"loop0:",
                   b"casper-bottom", b"systemd[1]: systemd "):
        check(marker in result, f"Missing {marker!r}, see {guest.log}")
    for error in (b"Spurious ACK", b"Failed to enable keyboard", b"qc timeout"):
        check(error not in result, f"{error!r} in {guest.log}")
    guest.screenshot("live-boot")
    print("PASS Ubuntu Desktop mounted the live system from DVD and started systemd")


def windows(guest):
    # Require the language selectors in addition to the background to
    # distinguish the first interactive Setup page from the boot splash.
    def language_page(frame):
        box = (350, 420, 672, 477)
        return (pixels(frame, (215, 220, 810, 655), (0, 25, 64)) > 210000
                and pixels(frame, box, (255, 255, 255)) > 3000
                and pixels(frame, box, (0, 120, 215)) > 900)

    wait_frame(guest, "windows-language", language_page, 210)
    print("PASS Windows Server 2022 Evaluation reached the language page")


def run(args):
    kind, source = ("linux", args.linux) if args.linux else ("windows", args.windows)
    verify(source, kind)
    volume = str(source.resolve()).replace(",", ",,")
    drive = f"if=none,id=data,format=raw,snapshot=on,file={volume}"
    with desktop(args, network=False, memory_mib=4608, extra_drives=[drive],
                 extra_devices=["ide-hd,drive=data,bus=ahci0.1"]) as (guest, mouse):
        check(b"/Volumes/disk1 type exfat" in guest.command("mount"), "volume missing")
        open_app(guest)
        mouse.drag(230 if args.linux else 510, 515)
        mouse.drag(447, 369)
        write(guest, "/Volumes/disk1/" + IMAGES[kind][0])
        guest.screenshot("medium")
        mouse.drag(837, 626)
        mouse.drag(746, 356)
        mouse.drag(837, 622)
        mouse.drag(438, 517)
        guest.screenshot("hardware")
        mouse.drag(839, 622)
        guest.wait(rb"avmmanager: library saved, 1 machines", 15)
        time.sleep(.8)
        guest.screenshot("library")
        mouse.drag(310, 518)
        cpus = b"2" if args.linux else b"1"
        guest.wait(rb"AVM START  cpus=" + cpus + rb" memory=2048 MiB boot=iso", 35)
        guest.wait(rb"Booting from DVD/CD", 90)
        (ubuntu if args.linux else windows)(guest)
        mouse.drag(832, 178)
        guest.wait(rb"avmmanager: Guest exited 0", 25)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/avm-installers")
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--linux", type=Path)
    group.add_argument("--windows", type=Path)
    run(parser.parse_args())
