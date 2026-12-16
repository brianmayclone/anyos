#!/usr/bin/env python3
"""Exercise a live appearance change and menu launches on a fresh offline image."""
import argparse
from pathlib import Path
import sys
import time

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options
from compat.run import check


def verify(guest, mouse):
    def frame(name):
        guest.screenshot(name)
        path = guest.log.with_name(f"{guest.log.stem}-{name}.png")
        with Image.open(path) as image:
            return image.convert("L")

    def launch(name):
        guest.key("alt-r")
        guest.wait(rb"580x64|spawn: '/System/Runner.app'")
        time.sleep(.65)
        # Enter the complete query before confirming the selection.
        for key in name:
            guest.key("spc" if key == " " else key)
        time.sleep(.4)
        guest.key("ret")
        result = guest.wait(rb"\[permdialog\] entering event loop|spawn: '/Applications/"
                            + name.title().encode() + rb".app'", 15)
        if result.endswith(b"entering event loop"):
            guest.key("ret")

    guest.enter("exit")
    time.sleep(.7)
    title = (650, 98, 972, 130)
    initial = frame("invitation")
    check(initial.getpixel((598, 137)) < 80 and initial.crop(title).getextrema()[1] > 170,
          "expected the dark first-run LXE invitation on a clean development image")

    # Open System Settings from the logo. Use the first few pixels of the
    # command just below the separator, where hover used to disagree with hit.
    mouse.drag(13, 12)
    mouse.drag(70, 65)
    guest.wait(rb"first_present tid=\d+ win=\d+ size=960x626", 15)
    mouse.drag(100, 242)
    mouse.drag(914, 596)
    light = frame("settings-light")
    check(light.getpixel((41, 410)) > 210 and light.getpixel((250, 410)) > 210,
          "Settings sidebar and page did not both change to light appearance")
    guest.key("alt-f4")
    after = frame("invitation-light")
    check(after.getpixel((598, 137)) > 210 and after.crop(title).getextrema()[0] < 80,
          "the open invitation lost contrast when switching appearance")
    print("PASS System Settings menu and active and background window palettes", flush=True)

    launch("software update")
    guest.wait(rb"spawn: '/System/bin/sysupdate'", 20)
    frame("update")
    print("PASS Software Update opens the Settings release check", flush=True)
    guest.key("alt-f4")
    time.sleep(.5)

    launch("calculator")
    guest.wait(rb"spawn: '/Applications/Calculator.app'|first_present .*size=240x", 15)
    image = frame("calculator")
    check(image.crop((35, 3, 104, 21)).getextrema()[0] < 90, "missing app title")
    check(image.crop((118, 3, 206, 21)).getextrema()[0] > 130, "duplicated Calculator title")
    print("PASS one app title for a client with its own app menu", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/desktop-theme")
    with desktop(parser.parse_args()) as pair:
        verify(*pair)
