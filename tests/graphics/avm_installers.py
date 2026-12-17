#!/usr/bin/env python3
"""Boot a verified installer downloaded by tests/storage/avm_media.py.

Use --linux or --windows with the corresponding exFAT data.img. Runs
offline on disposable snapshots. No installation or license acceptance.
The short Ubuntu check switches to a serial console in GRUB. --desktop
leaves the boot options untouched and waits for the graphical installer.
All checks use the GUI's default CPU, RAM and disk settings.
"""
import argparse
from pathlib import Path
import sys
import time

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options
from compat.run import check
from graphics.avm import choose_preset, open_app, write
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


def ubuntu_language_page(frame):
    # Identify the installer panel and Ubuntu logo, then check for text on
    # multiple separated language rows. With area filtering there is no
    # single stable gray value for a fractional border or glyph edge.
    if (pixels(frame, (211, 206, 812, 657), (255, 255, 255)) <= 240000
            or pixels(frame, (270, 384, 420, 474), (233, 84, 32)) <= 500):
        return False

    def has_text(top):
        row = frame.crop((492, top, 620, top + 28))
        return sum(n for n, (r, g, b) in row.getcolors(row.width * row.height)
                   if r == g == b and r < 190) >= 24

    return sum(has_text(top) for top in range(321, 545, 28)) >= 5


def ubuntu_live_login(frame):
    # GDM sometimes shows a focused "Live session user" instead of
    # logging in automatically. Match the user tile and the Ubuntu logo.
    return (pixels(frame, (409, 378, 615, 426), (60, 56, 55)) > 7000
            and pixels(frame, (409, 378, 615, 426), (191, 125, 102)) > 350
            and pixels(frame, (450, 600, 565, 648), (233, 84, 32)) > 500)


def ubuntu(guest, graphical):
    # The first entry in Ubuntu Desktop 26.04.1 is selected by default.
    wait_frame(guest, "grub", lambda f: pixels(
        f, (170, 275, 856, 294), (170, 170, 170)) > 8000, 25)
    if graphical:
        guest.key("ret")
        selected_user = False

        def ready(frame):
            nonlocal selected_user
            if not selected_user and ubuntu_live_login(frame):
                selected_user = True
                guest.screenshot("ubuntu-login")
                guest.key("ret")
            return ubuntu_language_page(frame)

        wait_frame(guest, "ubuntu-language", ready, 600)
        print("PASS Ubuntu Desktop reached the graphical language selector")
        return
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
    result = guest.wait(rb"systemd\[1\]: systemd |Kernel panic|Oops:|BUG:|AVM ERROR|VM stopped|"
                        rb"Unable to find a medium|lost interrupt|No irq handler for", 300)
    for error in (b"Kernel panic", b"Oops:", b"BUG:"):
        check(error not in result, f"{error!r} in {guest.log}")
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
        # Sample each field separately, away from antialiased borders.
        return (pixels(frame, (215, 214, 810, 649), (0, 25, 64)) > 210000
                and pixels(frame, (462, 413, 655, 432), (0, 120, 215)) > 800
                and pixels(frame, (462, 435, 655, 451), (255, 255, 255)) > 1200
                and pixels(frame, (462, 454, 655, 472), (255, 255, 255)) > 1200)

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
        choose_preset(mouse.drag, kind)
        mouse.drag(447, 363)
        write(guest, "/Volumes/disk1/" + IMAGES[kind][0])
        guest.screenshot("medium")
        mouse.drag(783, 604)
        mouse.drag(705, 363)
        mouse.drag(772, 604)
        mouse.drag(438, 504)
        guest.screenshot("hardware")
        mouse.drag(783, 604)
        guest.wait(rb"avmmanager: library saved, 1 machines", 15)
        time.sleep(.8)
        guest.screenshot("library")
        mouse.drag(310, 414)
        cpus = b"2" if args.linux else b"1"
        guest.wait(rb"AVM START  cpus=" + cpus + rb" memory=2048 MiB boot=iso", 35)
        guest.wait(rb"Booting from DVD/CD", 90)
        if args.linux:
            ubuntu(guest, args.desktop)
        else:
            windows(guest)
        mouse.drag(864, 185)
        guest.wait(rb"avmmanager: Guest exited 0", 25)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/avm-installers")
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--linux", type=Path)
    group.add_argument("--windows", type=Path)
    parser.add_argument("--desktop", action="store_true",
                        help="boot Ubuntu with stock options through graphical setup")
    args = parser.parse_args()
    if args.desktop and not args.linux:
        parser.error("--desktop requires --linux")
    run(args)
