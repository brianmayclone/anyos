#!/usr/bin/env python3
"""Exercise the native desktop on an isolated copy of the stock 1024x768 image.

Run from the repo root after building the UEFI image:
python3 tests/graphics/desktop_files.py --image build/anyos-uefi.img
"""
from pathlib import Path
import argparse
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import options, desktop


def double_click(mouse, x, y):
    with mouse.at(x, y) as (_, button):
        for _ in range(2):
            button("left", True)
            time.sleep(.055)
            button("left", False)
            time.sleep(.08)


def run(args, work):
    # The second guest verifies that positions persist through ConfD.
    # Explicitly copy the raw file first. Never disable snapshot protection
    # for the user's image.
    source = Path(args.image)
    if not source.is_file():
        raise ValueError("Expected a regular UEFI image")
    args.image = work / "desktop-test.img"
    subprocess.run(["cp", "--reflink=auto", "--sparse=always", source, args.image], check=True)
    output = args.output
    args.output = output / "initial"
    with desktop(args, snapshot=False) as (guest, mouse):
        # Close the initial LXE invitation and return focus to Terminal.
        mouse.drag(590, 58)
        mouse.drag(430, 430)
        guest.enter("mkdir /tmp/dropcheck")
        time.sleep(.6)
        guest.enter("cp /system/etc/network/interfaces /tmp/dropcheck/sample.txt")
        time.sleep(.7)
        guest.enter("finder /tmp/dropcheck")
        guest.wait(rb"first_present tid=\d+ win=\d+ size=750x480", 16)
        time.sleep(.8)
        guest.screenshot("source")
        # A file, then the same file again at a different location.
        for x, name in [(64, rb"sample.txt"), (920, rb"sample 2.txt")]:
            mouse.drag(372, 252, x - 372, 204)
            guest.wait(rb"path=/Desktop/" + name + rb" size=[1-9]\d*", 8)
            time.sleep(1.3)
        guest.screenshot("copied")
        mouse.drag(957, 66, -300, 15)
        time.sleep(1.4)
        guest.screenshot("moved")
    args.output = output / "restart"
    with desktop(args, reboot=True) as (guest, mouse):
        guest.key("alt-f4")
        time.sleep(.6)
        guest.screenshot("desktop")
        # Both tests depend on restoring the correct slots.
        double_click(mouse, 636, 67)
        guest.wait(rb"spawn path='/Applications/Finder.app' args='Finder /'", 8)
        time.sleep(.7)
        guest.screenshot("root")
        double_click(mouse, 95, 445)
        guest.wait(rb"spawn path='/Applications/Notepad.app' args='[^']*/Desktop/sample.txt'", 8)
        opened = guest.wait(rb"permdialog\] entering event loop|first_present tid=\d+ win=\d+ size=700x500", 8)
        if b"permdialog" in opened:
            # Permission applies only to stock Notepad in the disposable guest.
            time.sleep(.5)
            mouse.drag(582, 480)
            guest.wait(rb"first_present tid=\d+ win=\d+ size=700x500", 8)
        guest.screenshot("document")
    print("PASS: file drops, duplicate names, ConfD persistence and double-clicks")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/desktop-files")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        run(args, Path(tmp))
