#!/usr/bin/env python3
"""Check pinned and transient Dock targets on a clean offline desktop."""
import argparse
from pathlib import Path
import sys
import time

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options
from compat.run import check, guest_diagnostics


def verify(guest, mouse):
    def frame(name):
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            return image.convert("RGB")

    def activate(item, x, cycle):
        mouse.drag(x, 725)
        # Clear the hover animation before comparing the running indicators.
        with mouse.at(70, 650):
            time.sleep(.28)
        image = frame(f"{item}-{cycle}")
        # The front window has a red close button in the default dark theme.
        for app, point in [("terminal", (206, 196)), ("calculator", (406, 226))]:
            r, g, b = image.getpixel(point)
            check((r > 180 and g < 140 and b < 140) == (item == app),
                  f"unexpected {app} title bar after activating {item}")

    start = guest.log.stat().st_size
    before = frame("terminal")
    guest.key("alt-r")
    guest.wait(rb"580x64|spawn: '/System/Runner.app'")
    time.sleep(.65)
    for key in "calculator":
        guest.key(key)
    time.sleep(.4)
    guest.key("ret")
    guest.wait(rb"first_present tid=\d+ win=\d+ size=240x", 15)
    time.sleep(.65)
    # The fresh image has five pins and the first-run LXE invitation.
    # Opening Calculator moves the Terminal pin and adds a transient icon.
    for cycle in range(2):
        activate("terminal", 452, cycle)
        activate("calculator", 692, cycle)

    guest.key("alt-f4")
    time.sleep(1.3)
    after = frame("closed")
    dock = (280, 690, 745, 765)
    check(before.crop(dock).tobytes() == after.crop(dock).tobytes(),
          "Dock did not return to its previous state after closing Calculator")
    log = guest.log.read_bytes()
    for app, expected in [("Terminal", 0), ("Calculator", 1)]:
        check(log[start:].count(f"spawn: '/Applications/{app}.app'".encode()) == expected,
              f"unexpected {app} launch count")
    check(not guest_diagnostics(log), "unexpected guest diagnostics")
    print("PASS Dock focus, running indicators and transient icon removal", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/dock-switch")
    with desktop(parser.parse_args()) as pair:
        verify(*pair)
