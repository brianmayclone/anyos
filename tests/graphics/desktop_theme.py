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

    def toggle_appearance():
        # Open Settings just below the separator, where hover and hit
        # testing used to disagree. Select General and toggle Dark Mode.
        mouse.drag(13, 12)
        mouse.drag(70, 65)
        guest.wait(rb"first_present tid=\d+ win=\d+ size=960x626", 15)
        mouse.drag(100, 242)
        mouse.drag(914, 596)

    guest.enter("exit")
    time.sleep(.7)
    title = (650, 98, 972, 130)
    initial = frame("invitation")
    check(initial.getpixel((598, 137)) < 80 and initial.crop(title).getextrema()[1] > 170,
          "expected the dark first-run LXE invitation on a clean development image")

    toggle_appearance()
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

    # Calculator's fixed 240x340 client starts at (392, 240). Check both
    # the display and a digit key for contrast, including a live switch
    # while an operation is pending.
    display = (560, 248, 625, 305)
    seven = (405, 381, 449, 414)
    for region in [display, seven]:
        check(image.crop(region).getextrema()[0] < 80 and image.getpixel(region[:2]) > 200,
              "Calculator did not open with a readable light palette")
    mouse.drag(425, 397)  # 7
    mouse.drag(598, 495)  # +
    pending = frame("pending-light")
    check(pending.getpixel((581, 482)) < 80, "missing selected operator in light mode")
    toggle_appearance()
    guest.key("alt-f4")
    dark = frame("pending-dark")
    for region in [display, seven]:
        check(dark.crop(region).getextrema()[1] > 180 and dark.getpixel(region[:2]) < 90,
              "Calculator did not repaint with a readable dark palette")
    check(dark.getpixel((581, 482)) > 200, "selected operator lost on theme switch")
    mouse.drag(483, 445)  # 5
    mouse.drag(598, 542)  # =
    result = frame("result-dark")
    # Compare against a literal 12 on the same display. This catches a
    # dropped pending operation that would otherwise leave 75 on screen.
    mouse.drag(425, 350)  # AC
    mouse.drag(425, 495)  # 1
    mouse.drag(483, 495)  # 2
    expected = frame("literal-dark")
    check(result.crop(display).tobytes() == expected.crop(display).tobytes(),
          "Calculator lost the pending calculation during the switch")
    print("PASS Calculator follows appearance changes during a calculation", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/desktop-theme")
    with desktop(parser.parse_args()) as pair:
        verify(*pair)
